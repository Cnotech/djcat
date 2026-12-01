use std::{
    env, fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::{NaiveTime, Timelike};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub artist_ids: Vec<u64>,
    #[serde(default)]
    pub schedule: Schedule,
    pub web: Web,
    pub storage: Storage,
    #[serde(default)]
    pub wechat: Wechat,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub timezone: Tz,
    #[serde(deserialize_with = "parse_time")]
    pub daily_start: NaiveTime,
    pub start_jitter_minutes: u32,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            timezone: chrono_tz::Asia::Shanghai,
            daily_start: NaiveTime::from_hms_opt(9, 0, 0).expect("09:00 is valid"),
            start_jitter_minutes: 15,
        }
    }
}

impl Schedule {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            u64::from(self.daily_start.num_seconds_from_midnight())
                + u64::from(self.start_jitter_minutes) * 60
                < 86_400,
            "每日启动时间和随机窗口须在当天午夜前结束"
        );
        Ok(())
    }

    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.timezone, self.daily_start, self.start_jitter_minutes
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RequestPacing {
    pub min_seconds: u32,
    pub jitter_seconds: u32,
}

impl Default for RequestPacing {
    fn default() -> Self {
        Self {
            min_seconds: 61,
            jitter_seconds: 60,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Web {
    pub bind: SocketAddr,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    pub path: PathBuf,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wechat {
    pub enabled: bool,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let input = fs::read_to_string(path)
            .with_context(|| format!("读取配置文件 {} 失败", path.display()))?;
        let mut config: Self = toml::from_str(&input)
            .with_context(|| format!("解析配置文件 {} 失败", path.display()))?;
        ensure!(!config.artist_ids.contains(&0), "歌手 ID 必须是正整数");
        config.schedule.validate()?;
        ensure!(
            !config.storage.path.as_os_str().is_empty(),
            "storage.path 不能为空"
        );
        if config.storage.path.is_relative() {
            config.storage.path = path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(&config.storage.path);
        }
        if let Some(bind) = env::var_os("DJCAT_WEB_BIND") {
            config.web.bind = bind
                .to_str()
                .context("DJCAT_WEB_BIND 必须是字符串")?
                .parse()
                .context("DJCAT_WEB_BIND 必须是有效的监听地址")?;
        }
        Ok(config)
    }
}

fn parse_time<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<NaiveTime, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_daily_start(&value).map_err(serde::de::Error::custom)
}

pub fn parse_daily_start(value: &str) -> chrono::ParseResult<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(value, "%H:%M:%S"))
}
