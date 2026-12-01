use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use chrono_tz::Tz;

use crate::{
    concerts::{Concert, format_time},
    store::{Artist, ImageKind, Status},
};

pub(super) fn render(
    status: Status,
    csrf: &str,
    gateway_error: Option<&str>,
    map_key: Option<&str>,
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
<link rel="stylesheet" href="/vendor/leaflet.css">
<link rel="stylesheet" href="/status.css">
<script src="/vendor/leaflet.js" defer></script>
<script src="/app.js" defer></script>
<script src="/map.js" defer></script>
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

    let mut concert_counts = HashMap::new();
    let mut events = Vec::new();
    let mut shown = HashSet::new();
    let mut failures = 0;
    let mut fetched = 0;
    for (id, artist) in &status.artists {
        let mut count = 0;
        if let Some(artist) = artist {
            failures += usize::from(artist.error.is_some());
            fetched += usize::from(artist.last_success_ms.is_some());
            for event in artist.concerts.iter().filter(|event| event.is_active(now)) {
                count += 1;
                if shown.insert(event.id) {
                    events.push((*id, event));
                }
            }
        }
        concert_counts.insert(*id, count);
    }
    events.sort_by_key(|(_, event)| (event.start_ms, event.id));
    let next_run = escape(&next_run_label(&status, now));
    let _ = write!(
        html,
        r#"<div class="page-heading"><div><h1 id="events-title">最近演出</h1><p class="subtitle" data-event-count>{} 场即将开始或正在进行</p></div>
<p class="schedule-status" data-plan-status>{next_run}</p></div>"#,
        events.len()
    );
    html.push_str("<div data-crawl-status>");
    if failures > 0 {
        let _ = write!(
            html,
            r#"<p class="notice warning">{failures} 位艺人最近一次抓取失败，已有演出继续显示。</p>"#
        );
    }
    html.push_str(r#"</div><div class="event-overview">"#);
    render_home_map(&mut html, map_key);
    html.push_str(r#"<section class="event-feed" aria-labelledby="event-feed-title"><h2 id="event-feed-title">演出列表</h2>"#);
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
    html.push_str("</section></div></section>");
    render_watchlist(&mut html, &status, &concert_counts, notice);
    html.push_str("</main>");
    render_settings(
        &mut html,
        &status,
        csrf,
        gateway_error,
        notice,
        &next_run,
        map_key.is_some(),
    );
    render_artist_dialogs(&mut html, csrf, notice);
    html.push_str(r#"<p class="toast" role="status" data-toast"#);
    if notice == Some("artist-added") {
        html.push_str(r#" data-toast-message="已添加艺人，将在下一轮抓取。""#);
    }
    html.push_str("></p></body></html>");
    html
}

pub(super) fn next_run_label(status: &Status, now: i64) -> String {
    let schedule = status.settings.schedule;
    match &status.plan {
        Some(plan) if plan.batch.started && plan.batch.pending() => {
            format!(
                "抓取中 · 已完成 {} / {} 位",
                plan.batch.cursor,
                plan.batch.artist_ids.len()
            )
        }
        Some(plan) if !plan.batch.started && status.artists.is_empty() && plan.run_at_ms <= now => {
            "等待添加艺人".into()
        }
        Some(plan) if !plan.batch.started && plan.schedule_key == schedule.key() => {
            format!(
                "下次抓取 · {}",
                format_time(plan.run_at_ms, schedule.timezone)
            )
        }
        _ => "正在计算下次抓取时间".into(),
    }
}

pub(super) fn manual_crawl_status(status: &Status) -> (bool, String) {
    match &status.manual_crawl {
        Some(batch) if batch.pending() && batch.started => (
            true,
            format!(
                "临时抓取中 · 已处理 {} / {} 位",
                batch.cursor,
                batch.artist_ids.len()
            ),
        ),
        Some(batch) if batch.pending() => (true, "临时抓取已排队".into()),
        _ if status.artists.is_empty() => (false, "添加监控艺人后即可临时抓取。".into()),
        Some(_) => (false, "上次临时抓取已完成。".into()),
        None => (false, "对当前监控的艺人抓取一次。".into()),
    }
}

fn render_concert(html: &mut String, status: &Status, concert: &Concert, artist: &str, now: i64) {
    let title = escape(&concert.title);
    let artist = escape(artist);
    let address = escape(concert.address.as_deref().unwrap_or("场馆待公布"));
    let timezone = status.settings.schedule.timezone;
    let time = show_time(concert, timezone);
    let url = escape(&concert.detail_url());
    let _ = write!(
        html,
        r#"<article class="concert-card" data-concert-id="{}""#,
        concert.id
    );
    if let Some(location) = status.locations.get(&concert.id) {
        html.push_str(" data-location-known");
        if let Some(point) = location {
            let _ = write!(
                html,
                r#" data-lat="{}" data-lon="{}""#,
                point.lat, point.lon
            );
        }
    }
    html.push_str(r#"><div class="poster" aria-hidden="true"><span>♪</span>"#);
    image(
        html,
        ImageKind::Cover,
        concert.id,
        status.covers.get(&concert.id).map(String::as_str),
    );
    let _ = write!(
        html,
        r#"</div><div class="concert-info">
<p class="concert-artist">{artist}</p><h2>{title}</h2><div class="concert-meta"><p class="event-time" data-event-time>{time}</p><p data-event-venue>{address}</p></div><p class="concert-distance" data-concert-distance hidden></p>"#
    );
    if concert.start_ms <= now {
        html.push_str(r#"<span class="live">进行中</span>"#);
    }
    let _ = write!(
        html,
        r#"<a class="concert-link" href="{url}">查看演出详情</a></div></article>"#
    );
}

fn render_location_settings(html: &mut String, map_available: bool) {
    let disabled = if map_available { "" } else { " disabled" };
    let _ = write!(
        html,
        r#"<section class="settings-section" id="location-settings" data-settings-panel="location" role="tabpanel" aria-labelledby="location-tab" hidden>
<div class="location-summary"><div><h3>我的位置</h3><p class="settings-help" data-location-status role="status">添加位置后，演出卡片会显示估算直线距离。</p></div>
<button class="clear-location" type="button" data-clear-location hidden>清除位置</button></div>
<form method="dialog" class="place-search" data-place-search>
<label for="place-keyword">搜索地点</label><div class="search-field">
<input type="search" name="keyword" id="place-keyword" placeholder="城市、地址或地标" maxlength="80" required{disabled}>
<button class="button primary" type="submit"{disabled}>搜索</button></div></form>
<p class="settings-help place-feedback" data-place-feedback role="status" hidden></p><ul class="place-results" data-place-results hidden></ul>
<div class="location-picker-actions"><button class="button outline" type="button" aria-controls="picker-panel" aria-expanded="false" data-map-pick{disabled}>在地图上选点</button></div>
<div id="picker-panel" class="picker-panel" hidden><div id="location-picker" class="map-surface picker-surface" aria-label="选择我的位置" aria-describedby="picker-feedback"></div>
<div class="picker-caption"><p class="settings-help" id="picker-feedback" data-picker-feedback role="status">点击地图设定位置。</p>
<button class="button primary" type="button" data-confirm-location disabled>使用此位置</button></div>
<p class="settings-help" data-picker-error hidden>底图暂时无法加载，请检查网络或 Key 配置。</p></div>"#,
    );
    if !map_available {
        html.push_str(
            r#"<p class="settings-help map-warning">配置天地图 Key 后即可搜索地点和地图选点。</p>"#,
        );
    }
    html.push_str("</section>");
}

fn render_home_map(html: &mut String, map_key: Option<&str>) {
    let key = escape(map_key.unwrap_or_default());
    let _ = write!(
        html,
        r#"<section class="concert-map" id="concert-map" aria-labelledby="concert-map-title">
<div class="map-frame"><div class="map-title"><h2 id="concert-map-title">演出分布</h2></div>
<div class="map-surface" id="venue-map" data-tianditu-key="{key}" aria-label="演出场馆地图" aria-describedby="concert-map-status"></div></div>
<div class="map-caption"><p class="settings-help map-legend" id="concert-map-status" role="status"><span class="venue-dot" aria-hidden="true"></span><span data-map-status>正在加载场馆</span></p>
<p class="map-legend" data-location-legend hidden><span class="location-dot" aria-hidden="true"></span>我的位置</p></div>"#
    );
    if map_key.is_none() {
        html.push_str(r#"<p class="settings-help map-warning">配置天地图 Key 后可加载底图。</p>"#);
    }
    html.push_str(r#"<p class="settings-help map-warning" data-map-error hidden>天地图底图加载失败，请检查网络、Key 和域名白名单。</p></section>"#);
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
    concert_counts: &HashMap<u64, usize>,
    notice: Option<&str>,
) {
    let _ = write!(
        html,
        r#"<section class="watchlist" id="watchlist" aria-labelledby="watchlist-title">
<div class="section-heading"><div><h2 id="watchlist-title">监控艺人</h2><span class="artist-total">{} 位</span></div>
<button class="button primary" type="button" data-open-dialog="add-artist" aria-haspopup="dialog"><span aria-hidden="true">+</span> 添加艺人</button></div>
<div data-watchlist-artists>"#,
        status.artists.len()
    );
    if let Some(notice @ ("artist-removed" | "artist-missing")) = notice {
        render_notice(html, notice);
    }
    if status.artists.is_empty() {
        html.push_str(r#"<p class="empty">你的监控列表是空的。</p></div></section>"#);
        return;
    }
    let mut artists: Vec<_> = status
        .artists
        .iter()
        .map(|(id, artist)| (id, artist, name(status, *id, artist.as_ref())))
        .collect();
    artists.sort_by(|(id_a, _, name_a), (id_b, _, name_b)| {
        (Reverse(concert_counts[id_a]), name_a).cmp(&(Reverse(concert_counts[id_b]), name_b))
    });
    html.push_str(r#"<ul class="artist-grid">"#);
    for (id, artist, display_name) in artists {
        let text = escape(&display_name);
        let initial = escape(&display_name.chars().next().unwrap_or('♪').to_string());
        let active_count = concert_counts[id];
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
<button class="artist-more" type="button" data-artist-menu aria-label="{text}的更多操作" aria-expanded="false" aria-controls="artist-actions-{id}"></button>
<div class="artist-menu" id="artist-actions-{id}" hidden><button type="button" data-remove-artist>移除艺人</button></div></li>"#,
            escape(&state)
        );
    }
    html.push_str("</ul></div></section>");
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
    map_available: bool,
) {
    let schedule = status.settings.schedule;
    let start = schedule.daily_start.format("%H:%M:%S");
    let enabled = status.settings.wechat_enabled;
    let (manual_active, manual_status) = manual_crawl_status(status);
    let manual_disabled = if manual_active || status.artists.is_empty() {
        " disabled"
    } else {
        ""
    };
    let _ = write!(
        html,
        r#"<dialog class="dialog settings-dialog" id="settings" aria-labelledby="settings-title">
<div class="dialog-header"><h2 id="settings-title">运行设置</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭设置">×</button></div>
<div class="settings-tabs" role="tablist" aria-label="设置分类">
<button type="button" role="tab" id="schedule-tab" aria-selected="true" aria-controls="schedule-settings" data-settings-tab="schedule">抓取计划</button>
<button type="button" role="tab" id="location-tab" aria-selected="false" aria-controls="location-settings" data-settings-tab="location" tabindex="-1">我的位置</button>
<button type="button" role="tab" id="wechat-tab" aria-selected="false" aria-controls="wechat-settings" data-settings-tab="wechat" tabindex="-1">企业微信</button>
</div>
<div class="dialog-content"><div data-form-feedback aria-live="polite">"#
    );
    if let Some(notice) =
        notice.filter(|notice| notice.starts_with("schedule-") || notice.starts_with("wechat-"))
    {
        render_notice(html, notice);
    }
    let _ = write!(
        html,
        r#"</div><section class="settings-section" id="schedule-settings" data-settings-panel="schedule" role="tabpanel" aria-labelledby="schedule-tab"><div class="settings-heading"><h3>抓取计划</h3><p data-modal-plan>{next_run}</p></div>
<form action="/settings/schedule" method="post" data-dashboard-form="schedule">
<input type="hidden" name="csrf" value="{csrf}">
<div class="schedule-fields">
<label>每日启动时间<input name="daily_start" type="time" step="1" value="{start}" required></label>
<label>随机窗口（分钟）<input name="start_jitter_minutes" type="number" min="0" max="1439" value="{}" required></label>
<label>时区<input name="timezone" list="timezones" value="{}" required></label>
<datalist id="timezones"><option value="Asia/Shanghai"><option value="UTC"></datalist>
</div><div class="dialog-actions"><button class="button primary" type="submit">保存抓取计划</button></div></form>
<form action="/settings/schedule/run" method="post" class="manual-crawl" data-dashboard-form="manual-crawl" data-active="{manual_active}">
<input type="hidden" name="csrf" value="{csrf}">
<p class="settings-help" data-manual-status role="status">{manual_status}</p>
<button class="button outline" type="submit"{manual_disabled}>立即抓取</button>
</form></section>"#,
        schedule.start_jitter_minutes, schedule.timezone
    );
    render_location_settings(html, map_available);
    let state = if enabled && gateway_error.is_none() {
        "已开启"
    } else if enabled {
        "需要配置"
    } else {
        "已暂停"
    };
    let action = !enabled;
    let disabled = if !enabled && gateway_error.is_some() {
        " disabled"
    } else {
        ""
    };
    let _ = write!(
        html,
        r#"<section class="settings-section" id="wechat-settings" data-settings-panel="wechat" role="tabpanel" aria-labelledby="wechat-tab" hidden>
<div class="settings-heading wechat-heading">
<div><h3 id="wechat-notifications-label">企业微信通知</h3><p data-wechat-status>{state} · {} 条待发送</p></div>
<form action="/settings/wechat" method="post" data-dashboard-form="wechat">
<input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="enabled" value="{action}">
<button class="wechat-switch" type="submit" role="switch" aria-checked="{enabled}" aria-labelledby="wechat-notifications-label"{disabled}><span aria-hidden="true"></span></button>
</form></div>"#,
        status.pending
    );
    if let Some(error) = gateway_error {
        let _ = write!(
            html,
            r#"<p class="settings-help" data-wechat-details>{}。请在部署环境中补齐配置。</p>"#,
            escape(error)
        );
    } else {
        let _ = write!(
            html,
            r#"<p class="settings-help" data-wechat-details>{} 条等待重试"#,
            status.failed
        );
        if let Some(sent) = status.last_sent_ms {
            let _ = write!(html, " · 最近发送 {}", format_time(sent, schedule.timezone));
        }
        html.push_str("</p>");
    }
    html.push_str("</section></div></dialog>");
}

fn render_artist_dialogs(html: &mut String, csrf: &str, notice: Option<&str>) {
    html.push_str(r#"<dialog class="dialog small-dialog" id="add-artist" aria-labelledby="add-title">
<div class="dialog-header"><h2 id="add-title">添加艺人</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭添加艺人">×</button></div><div class="dialog-content"><div data-form-feedback aria-live="polite">"#);
    if let Some(notice @ ("artist-exists" | "artist-invalid")) = notice {
        render_notice(html, notice);
    }
    let _ = write!(
        html,
        r#"</div><form action="/artists" method="post" data-dashboard-form="add-artist"><input type="hidden" name="csrf" value="{csrf}">
<label class="field">网易云艺人 ID<input id="artist-id" name="id" inputmode="numeric" pattern="[0-9]+" maxlength="20" required autofocus></label>
<div class="dialog-actions"><button class="button outline" type="button" data-close-dialog>取消</button><button class="button primary" type="submit">添加艺人</button></div></form></div></dialog>
<dialog class="dialog small-dialog" id="remove-artist" aria-labelledby="remove-title">
<div class="dialog-header"><h2 id="remove-title">移除艺人</h2><button class="close-dialog" type="button" data-close-dialog aria-label="关闭移除艺人">×</button></div>
<div class="dialog-content"><p class="remove-copy">将 <strong data-remove-name></strong> 移出监控列表？</p>
<div data-form-feedback aria-live="polite"></div>
<form method="post" data-remove-form data-dashboard-form="remove-artist"><input type="hidden" name="csrf" value="{csrf}">
<div class="dialog-actions"><button class="button outline" type="button" data-close-dialog autofocus>取消</button><button class="button primary" type="submit">确认移除</button></div>
</form></div></dialog>"#
    );
}

fn render_notice(html: &mut String, notice: &str) {
    let (message, error) = match notice {
        "artist-exists" => ("这个艺人已在监控列表中。", false),
        "artist-removed" => ("已移除艺人。", false),
        "artist-missing" => ("这个艺人已不在监控列表中。", false),
        "artist-invalid" => ("请输入有效的正整数艺人 ID。", true),
        "schedule-saved" => ("抓取计划已保存。", false),
        "schedule-invalid" => ("请检查时间和时区，随机窗口须在当天午夜前结束。", true),
        "schedule-run-queued" => ("临时抓取已提交，将按请求间隔依次抓取。", false),
        "schedule-run-busy" => ("已有一轮临时抓取在等待或进行中。", false),
        "schedule-run-empty" => ("请先添加要监控的艺人。", true),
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
    fn artists_sort_by_active_concert_count_then_ascii_name() {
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
            manual_crawl: None,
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
                    5,
                    Some(Artist {
                        name: Some("alpha".into()),
                        concerts: vec![event(51, 150)],
                        ..Artist::default()
                    }),
                ),
                (
                    3,
                    Some(Artist {
                        name: Some("Zeta".into()),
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
            locations: HashMap::new(),
            pending: 0,
            failed: 0,
            last_sent_ms: None,
        };
        let html = render(status, "token", None, None, None, 100);
        let position = |id| html.find(&format!(r#"data-artist-id="{id}""#)).unwrap();
        assert!(
            position(2) < position(3)
                && position(3) < position(5)
                && position(5) < position(1)
                && position(1) < position(4)
        );
        assert_eq!(html.matches("class=\"show-badge\"").count(), 3);
        assert!(html.contains("aria-hidden=\"true\">2</span>"));
        assert_eq!(html.matches("class=\"concert-card\"").count(), 4);
        assert!(!html.contains("/detail/41"));
    }
}
