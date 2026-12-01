use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use chrono_tz::Tz;

use crate::{
    concerts::{Concert, format_time},
    store::{Artist, ImageKind, Status},
};

#[derive(Default)]
struct ArtistActivity {
    count: usize,
    next_start: Option<i64>,
}

pub(super) fn render(
    status: Status,
    csrf: &str,
    gateway_error: Option<&str>,
    notice: Option<&str>,
    now: i64,
) -> String {
    let mut html = String::from(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>DJCat · 网易云演出追踪</title>
<link rel="stylesheet" href="/status.css">
<script src="/app.js" defer></script>
</head>
<body>
<header class="site-header">
<div class="shell header-content">
<a class="brand" href="/" aria-label="DJCat 首页"><span class="brand-mark" aria-hidden="true">♪</span>DJCat</a>
<button class="button outline" type="button" data-open-dialog="settings" aria-haspopup="dialog"><span class="gear" aria-hidden="true">⚙</span>设置</button>
</div>
</header>
<main class="shell">
<section class="events" aria-labelledby="events-title">"#,
    );

    let mut activity = HashMap::new();
    let mut events = Vec::new();
    let mut shown = HashSet::new();
    let mut failures = 0;
    let mut fetched = 0;
    for (id, artist) in &status.artists {
        let mut artist_activity = ArtistActivity::default();
        if let Some(artist) = artist {
            failures += usize::from(artist.error.is_some());
            fetched += usize::from(artist.last_success_ms.is_some());
            for event in artist.concerts.iter().filter(|event| event.is_active(now)) {
                artist_activity.count += 1;
                artist_activity.next_start = Some(
                    artist_activity
                        .next_start
                        .map_or(event.start_ms, |start| start.min(event.start_ms)),
                );
                if shown.insert(event.id) {
                    events.push((*id, event));
                }
            }
        }
        activity.insert(*id, artist_activity);
    }
    events.sort_by_key(|(_, event)| (event.start_ms, event.id));
    let next_run = escape(&next_run_label(&status, now));
    let _ = write!(
        html,
        r#"<div class="page-heading"><div><h1 id="events-title">最近演出</h1><p class="subtitle">{} 场即将开始或正在进行</p></div>
<p class="schedule-status" data-plan-status>{next_run}</p></div>"#,
        events.len()
    );
    if failures > 0 {
        let _ = write!(
            html,
            r#"<p class="notice warning">{failures} 位艺人最近一次抓取失败，已有演出继续显示。</p>"#
        );
    }
    if events.is_empty() {
        let message = if status.artists.is_empty() {
            "添加你想关注的艺人，DJCat 会在下一轮查询演出。"
        } else if fetched == 0 {
            "等待首次抓取，找到的演出会显示在这里。"
        } else {
            "监控列表暂时没有即将开始或正在进行的演出。"
        };
        let _ = write!(
            html,
            r#"<div class="empty events-empty"><span class="empty-icon" aria-hidden="true">♪</span><p>{message}</p></div>"#
        );
    } else {
        html.push_str(r#"<div class="concert-grid">"#);
        for (artist_id, concert) in events {
            let artist = status
                .artists
                .iter()
                .find(|(id, _)| *id == artist_id)
                .and_then(|(_, artist)| artist.as_ref());
            let name = name(&status, artist_id, artist);
            render_concert(&mut html, &status, concert, &name, now);
        }
        html.push_str("</div>");
    }
    html.push_str("</section>");
    render_watchlist(&mut html, &status, &activity, notice);
    html.push_str("</main>");
    render_settings(&mut html, &status, csrf, gateway_error, notice, &next_run);
    render_artist_dialogs(&mut html, csrf, notice);
    html.push_str("</body></html>");
    html
}

pub(super) fn next_run_label(status: &Status, now: i64) -> String {
    let schedule = status.settings.schedule;
    match &status.plan {
        Some(plan) if plan.started && plan.cursor < plan.artist_ids.len() => {
            format!(
                "抓取中 · 已完成 {} / {} 位",
                plan.cursor,
                plan.artist_ids.len()
            )
        }
        Some(plan) if !plan.started && status.artists.is_empty() && plan.run_at_ms <= now => {
            "等待添加艺人".into()
        }
        Some(plan) if !plan.started && plan.schedule_key == schedule.key() => {
            format!(
                "下次抓取 · {}",
                format_time(plan.run_at_ms, schedule.timezone)
            )
        }
        _ => "正在计算下次抓取时间".into(),
    }
}

fn render_concert(html: &mut String, status: &Status, concert: &Concert, artist: &str, now: i64) {
    let title = escape(&concert.title);
    let artist = escape(artist);
    let address = escape(concert.address.as_deref().unwrap_or("场馆待公布"));
    let timezone = status.settings.schedule.timezone;
    let time = show_time(concert, timezone);
    let url = escape(&concert.detail_url());
    html.push_str(
        r#"<article class="concert-card"><div class="poster" aria-hidden="true"><span>♪</span>"#,
    );
    image(
        html,
        ImageKind::Cover,
        concert.id,
        status.covers.get(&concert.id).map(String::as_str),
    );
    let _ = write!(
        html,
        r#"</div><div class="concert-info">
<p class="concert-artist">{artist}</p><h2>{title}</h2><div class="concert-meta"><p>{time}</p><p>{address}</p></div>"#
    );
    if concert.start_ms <= now {
        html.push_str(r#"<span class="live">进行中</span>"#);
    }
    let _ = write!(
        html,
        r#"<a class="concert-link" href="{url}">查看演出详情</a></div></article>"#
    );
}

fn show_time(concert: &Concert, timezone: Tz) -> String {
    let start = format_time(concert.start_ms, timezone);
    match concert.end_ms.filter(|&end| end > concert.start_ms) {
        Some(end) => {
            let end = format_time(end, timezone);
            if start.get(..10) == end.get(..10) {
                format!("{start}–{}", end.get(11..).unwrap_or(&end))
            } else {
                format!("{start} 至 {end}")
            }
        }
        None => start,
    }
}

fn render_watchlist(
    html: &mut String,
    status: &Status,
    activity: &HashMap<u64, ArtistActivity>,
    notice: Option<&str>,
) {
    let _ = write!(
        html,
        r#"<section class="watchlist" id="watchlist" aria-labelledby="watchlist-title">
<div class="section-heading"><div><h2 id="watchlist-title">监控艺人</h2><span class="artist-total">{} 位</span></div>
<button class="button primary" type="button" data-open-dialog="add-artist" aria-haspopup="dialog"><span aria-hidden="true">+</span> 添加艺人</button></div>"#,
        status.artists.len()
    );
    if let Some(notice @ ("artist-added" | "artist-removed" | "artist-missing")) = notice {
        render_notice(html, notice);
    }
    if status.artists.is_empty() {
        html.push_str(r#"<p class="empty">你的监控列表是空的。</p></section>"#);
        return;
    }
    let mut artists: Vec<_> = status.artists.iter().collect();
    artists.sort_by_key(|(id, _)| {
        let next = activity[id].next_start;
        (next.is_none(), next.unwrap_or_default())
    });
    html.push_str(r#"<ul class="artist-grid">"#);
    for (id, artist) in artists {
        let display_name = name(status, *id, artist.as_ref());
        let text = escape(&display_name);
        let initial = escape(&display_name.chars().next().unwrap_or('♪').to_string());
        let active_count = activity[id].count;
        let state = artist_state(
            artist.as_ref(),
            active_count,
            status.settings.schedule.timezone,
        );
        let _ = write!(
            html,
            r#"<li class="artist-tile" data-artist-id="{id}" data-artist-name="{text}" title="{}">
<div class="avatar-wrap"><span class="avatar" aria-hidden="true"><span>{initial}</span>"#,
            escape(&state)
        );
        image(
            html,
            ImageKind::Artist,
            *id,
            status.avatars.get(id).map(String::as_str),
        );
        html.push_str("</span>");
        if active_count > 0 {
            let _ = write!(
                html,
                r#"<span class="show-badge" aria-hidden="true">{active_count}</span>"#
            );
        }
        let _ = write!(
            html,
            r#"</div><span class="artist-name">{text}</span><span class="sr-only">{}</span>
<button class="artist-more" type="button" data-artist-menu aria-label="{text}的更多操作" aria-expanded="false" aria-controls="artist-actions-{id}">···</button>
<div class="artist-menu" id="artist-actions-{id}" hidden><button type="button" data-remove-artist>移除艺人</button></div></li>"#,
            escape(&state)
        );
    }
    html.push_str("</ul></section>");
}

fn artist_state(artist: Option<&Artist>, count: usize, timezone: Tz) -> String {
    let label = if count == 0 {
        "暂无演出".into()
    } else {
        format!("{count} 场演出")
    };
    match artist {
        Some(artist) if artist.error.is_some() => format!("{label} · 最近一次抓取失败"),
        Some(artist) => artist.last_success_ms.map_or(label.clone(), |last| {
            format!("{label} · 上次抓取 {}", format_time(last, timezone))
        }),
        None => "等待首次抓取".into(),
    }
}

fn image(html: &mut String, kind: ImageKind, id: u64, file: Option<&str>) {
    let kind = kind.name();
    let _ = write!(
        html,
        r#"<img data-image-kind="{kind}" data-image-id="{id}" alt="" decoding="async" loading="lazy""#
    );
    if let Some(file) = file {
        let _ = write!(html, r#" src="/images/{kind}/{id}/{}">"#, escape(file));
    } else {
        html.push_str(" hidden>");
    }
}

fn render_settings(
    html: &mut String,
    status: &Status,
    csrf: &str,
    gateway_error: Option<&str>,
    notice: Option<&str>,
    next_run: &str,
) {
    let schedule = status.settings.schedule;
    let start = schedule.daily_start.format("%H:%M:%S");
    let enabled = status.settings.wechat_enabled;
    let _ = write!(
        html,
        r#"<dialog class="dialog settings-dialog" id="settings" aria-labelledby="settings-title">
<div class="dialog-header"><h2 id="settings-title">运行设置</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭设置">×</button></div>
<div class="dialog-content">"#
    );
    if let Some(notice) =
        notice.filter(|notice| notice.starts_with("schedule-") || notice.starts_with("wechat-"))
    {
        render_notice(html, notice);
    }
    let _ = write!(
        html,
        r#"<section class="settings-section"><div class="settings-heading"><h3>抓取计划</h3><p data-modal-plan>{next_run}</p></div>
<form action="/settings/schedule" method="post">
<input type="hidden" name="csrf" value="{csrf}">
<div class="schedule-fields">
<label>每日启动时间<input name="daily_start" type="time" step="1" value="{start}" required></label>
<label>随机窗口（分钟）<input name="start_jitter_minutes" type="number" min="0" max="1439" value="{}" required></label>
<label>时区<input name="timezone" list="timezones" value="{}" required></label>
<datalist id="timezones"><option value="Asia/Shanghai"><option value="UTC"></datalist>
</div><div class="dialog-actions"><button class="button primary" type="submit">保存抓取计划</button></div></form></section>"#,
        schedule.start_jitter_minutes, schedule.timezone
    );
    let toggle = if enabled {
        "暂停通知"
    } else {
        "开启通知"
    };
    let state = if enabled && gateway_error.is_none() {
        "已开启"
    } else if enabled {
        "需要配置"
    } else {
        "已暂停"
    };
    let action = !enabled;
    let _ = write!(
        html,
        r#"<section class="settings-section wechat-section"><div class="settings-heading"><h3>企业微信通知</h3><p>{state} · {} 条待发送</p></div>
<form action="/settings/wechat" method="post">
<input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="enabled" value="{action}">"#,
        status.pending
    );
    if let Some(error) = gateway_error {
        let _ = write!(
            html,
            r#"<p class="settings-help">{}。请在部署环境中补齐配置。</p>"#,
            escape(error)
        );
    } else {
        let _ = write!(
            html,
            r#"<p class="settings-help">{} 条等待重试"#,
            status.failed
        );
        if let Some(sent) = status.last_sent_ms {
            let _ = write!(html, " · 最近发送 {}", format_time(sent, schedule.timezone));
        }
        html.push_str("</p>");
    }
    let disabled = if !enabled && gateway_error.is_some() {
        " disabled"
    } else {
        ""
    };
    let _ = write!(
        html,
        r#"<div class="dialog-actions"><button class="button outline" type="submit"{disabled}>{toggle}</button></div></form></section></div></dialog>"#
    );
}

fn render_artist_dialogs(html: &mut String, csrf: &str, notice: Option<&str>) {
    html.push_str(r#"<dialog class="dialog small-dialog" id="add-artist" aria-labelledby="add-title">
<div class="dialog-header"><h2 id="add-title">添加艺人</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭添加艺人">×</button></div><div class="dialog-content">"#);
    if let Some(notice @ ("artist-exists" | "artist-invalid")) = notice {
        render_notice(html, notice);
    }
    let _ = write!(
        html,
        r#"<form action="/artists" method="post"><input type="hidden" name="csrf" value="{csrf}">
<label class="field">网易云艺人 ID<input id="artist-id" name="id" inputmode="numeric" pattern="[0-9]+" maxlength="20" required autofocus></label>
<div class="dialog-actions"><button class="button outline" type="button" data-close-dialog>取消</button><button class="button primary" type="submit">添加艺人</button></div></form></div></dialog>
<dialog class="dialog small-dialog" id="remove-artist" aria-labelledby="remove-title">
<div class="dialog-header"><h2 id="remove-title">移除艺人</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭移除艺人">×</button></div>
<div class="dialog-content"><p class="remove-copy">将 <strong data-remove-name></strong> 移出监控列表？</p>
<form method="post" data-remove-form><input type="hidden" name="csrf" value="{csrf}">
<div class="dialog-actions"><button class="button outline" type="button" data-close-dialog autofocus>取消</button><button class="button primary" type="submit">确认移除</button></div>
</form></div></dialog>"#
    );
}

fn render_notice(html: &mut String, notice: &str) {
    let (message, error) = match notice {
        "artist-added" => ("已添加艺人，将在下一轮抓取。", false),
        "artist-exists" => ("这个艺人已在监控列表中。", false),
        "artist-removed" => ("已移除艺人。", false),
        "artist-missing" => ("这个艺人已不在监控列表中。", false),
        "artist-invalid" => ("请输入有效的正整数艺人 ID。", true),
        "schedule-saved" => ("抓取计划已保存。", false),
        "schedule-invalid" => ("请检查时间和时区，随机窗口须在当天午夜前结束。", true),
        "wechat-enabled" => ("企业微信通知已开启。", false),
        "wechat-paused" => ("企业微信通知已暂停。", false),
        "wechat-unavailable" => ("请先补齐企业微信运行环境配置。", true),
        _ => return,
    };
    let class = if error { "notice warning" } else { "notice" };
    let _ = write!(html, r#"<p class="{class}" role="status">{message}</p>"#);
}

fn name(status: &Status, id: u64, artist: Option<&Artist>) -> String {
    status
        .profiles
        .get(&id)
        .map(|profile| profile.name.as_str())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| artist.and_then(|artist| artist.name.as_deref()))
        .map_or_else(|| format!("艺人 {id}"), str::to_owned)
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_artists_come_first_and_badges_match_the_concert_list() {
        let event = |id, start_ms| Concert {
            id,
            title: format!("演出 {id}"),
            start_ms,
            end_ms: None,
            address: None,
            url: format!("https://music.163.com/show/m/detail/{id}"),
            art_name: None,
        };
        let status = Status {
            settings: Default::default(),
            plan: None,
            artists: vec![
                (1, None),
                (
                    2,
                    Some(Artist {
                        concerts: vec![event(21, 300), event(22, 400)],
                        ..Artist::default()
                    }),
                ),
                (
                    3,
                    Some(Artist {
                        concerts: vec![event(31, 200)],
                        ..Artist::default()
                    }),
                ),
                (
                    4,
                    Some(Artist {
                        concerts: vec![event(41, 50)],
                        ..Artist::default()
                    }),
                ),
            ],
            profiles: HashMap::new(),
            avatars: HashMap::new(),
            covers: HashMap::new(),
            pending: 0,
            failed: 0,
            last_sent_ms: None,
        };
        let html = render(status, "token", None, None, 100);
        let position = |id| html.find(&format!(r#"data-artist-id="{id}""#)).unwrap();
        assert!(
            position(3) < position(2) && position(2) < position(1) && position(1) < position(4)
        );
        assert_eq!(html.matches("class=\"show-badge\"").count(), 2);
        assert!(html.contains("aria-hidden=\"true\">2</span>"));
        assert_eq!(html.matches("class=\"concert-card\"").count(), 3);
        assert!(!html.contains("/detail/41"));
    }
}
