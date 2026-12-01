use std::{
    env,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use chrono_tz::Tz;
use serde::Deserialize;
use url::Url;

use crate::{
    concerts::{REQUEST_TIMEOUT, format_time},
    scheduler::now_ms,
    store::{Notification, Store},
};

pub struct Gateway {
    base: String,
    corp_id: String,
    agent_id: u32,
    secret: String,
    recipient: String,
    agent: ureq::Agent,
    token: Option<(String, Instant)>,
}

#[derive(Deserialize)]
struct TokenResponse {
    errcode: i64,
    access_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct SendResponse {
    errcode: i64,
    invaliduser: Option<String>,
    unlicenseduser: Option<String>,
}

impl Gateway {
    pub fn from_env() -> Result<Self> {
        let base = required_env("WECOM_API_BASE")?;
        let url = Url::parse(&base).map_err(|_| anyhow!("WECOM_API_BASE 不是有效的网关 URL"))?;
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.host().is_some()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.username().is_empty()
                && url.password().is_none(),
            "WECOM_API_BASE 必须是无查询参数、片段或内嵌凭据的 HTTP(S) 网关 URL"
        );
        let agent_id: u32 = required_env("WECOM_AGENT_ID")?
            .parse()
            .context("WECOM_AGENT_ID 必须是正整数")?;
        ensure!(agent_id > 0, "WECOM_AGENT_ID 必须是正整数");
        let recipient = required_env("WECOM_TO_USER")?;
        ensure!(
            !recipient.starts_with('@') && !recipient.contains('|'),
            "WECOM_TO_USER 必须指定单个企业微信成员 UserID"
        );
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .max_redirects(0)
            .build()
            .new_agent();
        Ok(Self {
            base: url.as_str().trim_end_matches('/').to_owned(),
            corp_id: required_env("WECOM_CORP_ID")?,
            agent_id,
            secret: required_env("WECOM_AGENT_SECRET")?,
            recipient,
            agent,
            token: None,
        })
    }

    fn access_token(&mut self) -> Result<&str> {
        if self
            .token
            .as_ref()
            .is_none_or(|(_, expires)| Instant::now() >= *expires)
        {
            let mut response = self
                .agent
                .get(format!("{}/cgi-bin/gettoken", self.base))
                .query("corpid", &self.corp_id)
                .query("corpsecret", &self.secret)
                .call()
                .map_err(|_| anyhow!("企业微信网关取 token 请求失败"))?;
            ensure!(
                response.status().is_success(),
                "企业微信网关取 token 返回 HTTP {}",
                response.status()
            );
            let data: TokenResponse = response
                .body_mut()
                .read_json()
                .map_err(|_| anyhow!("企业微信网关取 token 返回无效 JSON"))?;
            ensure!(
                data.errcode == 0,
                "企业微信网关取 token 返回错误码 {}",
                data.errcode
            );
            let token = data
                .access_token
                .filter(|token| !token.is_empty())
                .context("企业微信网关未返回 access_token")?;
            let ttl = data.expires_in.unwrap_or(7200).clamp(1, 86_400);
            let refresh_after = ttl - (ttl / 2).min(300);
            self.token = Some((token, Instant::now() + Duration::from_secs(refresh_after)));
        }
        Ok(&self.token.as_ref().context("企业微信 access_token 缺失")?.0)
    }

    fn send(&mut self, notification: &Notification, timezone: Tz) -> Result<()> {
        let concert = &notification.concert;
        let artist = concert
            .art_name
            .clone()
            .unwrap_or_else(|| format!("歌手 {}", notification.artist_id));
        let description = format!(
            "{}\n{}\n{}",
            card_text(&concert.title, 230),
            format_time(concert.start_ms, timezone),
            card_text(concert.address.as_deref().unwrap_or("场馆待公布"), 200),
        );
        let title = format!("新演出 · {}", card_text(&artist, 100));
        let body = serde_json::json!({
            "touser": self.recipient,
            "msgtype": "textcard",
            "agentid": self.agent_id,
            "enable_duplicate_check": 1,
            "duplicate_check_interval": 1800,
            "textcard": {
                "title": title,
                "description": description,
                "url": concert.detail_url(),
                "btntxt": "查看演出",
            }
        });

        for attempt in 0..2 {
            let token = self.access_token()?.to_owned();
            let mut response = self
                .agent
                .post(format!("{}/cgi-bin/message/send", self.base))
                .query("access_token", token)
                .send_json(&body)
                .map_err(|_| anyhow!("企业微信网关发送请求失败"))?;
            ensure!(
                response.status().is_success(),
                "企业微信网关发送返回 HTTP {}",
                response.status()
            );
            let data: SendResponse = response
                .body_mut()
                .read_json()
                .map_err(|_| anyhow!("企业微信网关发送返回无效 JSON"))?;
            if matches!(data.errcode, 40014 | 42001) {
                self.token = None;
                if attempt == 0 {
                    continue;
                }
            }
            ensure!(
                data.errcode == 0,
                "企业微信网关发送返回错误码 {}",
                data.errcode
            );
            ensure!(
                [data.invaliduser, data.unlicenseduser]
                    .iter()
                    .all(|entry| entry.as_deref().is_none_or(str::is_empty)),
                "企业微信应用无法向配置的成员发送消息"
            );
            return Ok(());
        }
        unreachable!()
    }
}

pub fn run(mut gateway: Gateway, store: Arc<Store>) -> Result<()> {
    loop {
        let settings = store.settings()?;
        if !settings.wechat_enabled {
            thread::park_timeout(Duration::from_secs(5));
            continue;
        }
        let Some(mut notification) = store.next_notification(now_ms())? else {
            thread::park_timeout(Duration::from_secs(5));
            continue;
        };
        // Commit the retry deadline before sending so a restart also respects it.
        notification.attempts = notification.attempts.saturating_add(1);
        let delay = (30_000 * 2_i64.pow((notification.attempts - 1).min(7))).min(3_600_000);
        notification.next_attempt_ms = now_ms() + delay;
        if !store.begin_notification(&notification)? {
            continue;
        }
        match gateway.send(&notification, settings.schedule.timezone) {
            Ok(()) => {
                notification.sent_ms = Some(now_ms());
                notification.last_error = None;
                eprintln!(
                    "歌手 {} 的演出 {} 已发送通知",
                    notification.artist_id, notification.concert.id
                );
            }
            Err(error) => {
                eprintln!("演出 {} 的通知发送失败：{error}", notification.concert.id);
                notification.last_error = Some(error.to_string());
                notification.next_attempt_ms = now_ms() + delay;
            }
        }
        store.update_notification(&notification)?;
    }
}

fn required_env(key: &str) -> Result<String> {
    let value = env::var(key).with_context(|| format!("缺少环境变量 {key}"))?;
    let value = value.trim();
    ensure!(!value.is_empty(), "环境变量 {key} 不能为空");
    Ok(value.to_owned())
}

fn card_text(value: &str, byte_limit: usize) -> String {
    // Reserve room for HTML entities before escaping the text card field.
    let mut output = String::new();
    for character in value.chars() {
        let escaped = match character {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '\r' | '\n' => " ",
            other => {
                if output.len() + other.len_utf8() > byte_limit {
                    break;
                }
                output.push(other);
                continue;
            }
        };
        if output.len() + escaped.len() > byte_limit {
            break;
        }
        output.push_str(escaped);
    }
    output
}
