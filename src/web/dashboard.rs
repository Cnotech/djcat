//! Builds dashboard state for the API and WebSocket.

use std::{cmp::Ordering, collections::HashMap, fmt::Write as _};

use chrono_tz::Tz;
use serde::Serialize;

use crate::{
    concerts::{Concert, format_time},
    store::{Artist, CrawlBatch, Status, WatchlistEntry},
};

#[derive(Serialize)]
pub(super) struct DashboardContent {
    event_count: usize,
    failed_artists: usize,
    fetched_artists: usize,
    concert_order: Vec<String>,
    concerts: HashMap<u64, ConcertCard>,
    artist_tiles: HashMap<u64, ArtistTile>,
}

#[derive(Serialize)]
struct ConcertCard {
    artist_id: String,
    artist_ids: Vec<String>,
    title: String,
    address: String,
    url: String,
    time: String,
    start_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_ms: Option<i64>,
}

#[derive(Serialize)]
struct ArtistTile {
    concert_count: usize,
    description: String,
}

pub(super) fn dashboard_content(
    status: &Status,
    watchlist: &[WatchlistEntry<'_>],
    now: i64,
) -> DashboardContent {
    let mut events = HashMap::new();
    let mut failed_artists = 0;
    let mut fetched_artists = 0;
    for (id, artist) in &status.artists {
        let Some(artist) = artist else { continue };
        failed_artists += usize::from(artist.error.is_some());
        fetched_artists += usize::from(artist.last_success_ms.is_some());
        for event in artist.concerts.iter().filter(|event| event.is_active(now)) {
            let (_, artists) = events
                .entry(event.id)
                .or_insert_with(|| (event, Vec::new()));
            artists.push(id.to_string());
        }
    }
    let mut events: Vec<_> = events.into_values().collect();
    let event_count = events.len();
    events.sort_by_key(|(event, _)| (event.start_ms, event.id));
    let concert_order = events
        .iter()
        .map(|(event, _)| event.id.to_string())
        .collect();
    let timezone = status.settings.schedule.timezone;
    let concerts = events
        .into_iter()
        .map(|(event, artist_ids)| {
            (
                event.id,
                ConcertCard {
                    artist_id: artist_ids[0].clone(),
                    artist_ids,
                    title: event.title.clone(),
                    address: event.address.clone().unwrap_or_else(|| "场馆待公布".into()),
                    url: event.detail_url(),
                    time: show_time(event, timezone),
                    start_ms: event.start_ms,
                    end_ms: event.end_ms.filter(|&end| end >= event.start_ms),
                },
            )
        })
        .collect();
    let artist_tiles = watchlist
        .iter()
        .map(|entry| {
            let concert_count = entry.concert_count;
            (
                entry.id,
                ArtistTile {
                    concert_count,
                    description: artist_state(entry.artist, concert_count, timezone),
                },
            )
        })
        .collect();
    DashboardContent {
        event_count,
        failed_artists,
        fetched_artists,
        concert_order,
        concerts,
        artist_tiles,
    }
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
            format!("已处理 {} / {} 位", batch.cursor, batch.artist_ids.len()),
        ),
        Some(batch) if batch.pending() => (true, "已排队".into()),
        _ if status.artists.is_empty() => (false, "添加监控艺人后即可临时抓取。".into()),
        Some(_) => (false, "上次临时抓取已完成。".into()),
        None => (false, "对当前监控的艺人抓取一次。".into()),
    }
}

#[derive(serde::Serialize)]
pub(super) struct WechatState {
    enabled: bool,
    disabled: bool,
    summary: String,
    details: String,
    pending: usize,
    failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_sent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    configuration_error: Option<String>,
}

pub(super) fn wechat_state(status: &Status, gateway_error: Option<&str>) -> WechatState {
    let enabled = status.settings.wechat_enabled;
    let state = match (enabled, gateway_error) {
        (true, None) => "已开启",
        (true, Some(_)) => "需要配置",
        (false, _) => "已暂停",
    };
    let configuration_error =
        gateway_error.map(|error| format!("{error}。请在部署环境中补齐配置。"));
    let last_sent = status
        .last_sent_ms
        .map(|sent| format_time(sent, status.settings.schedule.timezone));
    let details = configuration_error.clone().unwrap_or_else(|| {
        let mut details = format!("{} 条等待重试", status.failed);
        if let Some(sent) = &last_sent {
            let _ = write!(details, " · 最近发送 {sent}");
        }
        details
    });
    WechatState {
        enabled,
        disabled: !enabled && gateway_error.is_some(),
        summary: format!("{state} · {} 条待发送", status.pending),
        details,
        pending: status.pending,
        failed: status.failed,
        last_sent,
        configuration_error,
    }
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

#[derive(serde::Serialize)]
pub(super) struct CrawlIndicator {
    state: &'static str,
    label: String,
}

fn active_crawl(status: &Status) -> Option<(&'static str, &CrawlBatch)> {
    let active_batch = |batch: &&CrawlBatch| batch.started && batch.pending();
    let daily = status
        .plan
        .as_ref()
        .map(|plan| &plan.batch)
        .filter(active_batch);
    let manual = status.manual_crawl.as_ref().filter(active_batch);
    daily
        .map(|batch| ("每日抓取", batch))
        .or_else(|| manual.map(|batch| ("临时抓取", batch)))
}

pub(super) fn crawl_indicators(status: &Status) -> HashMap<u64, CrawlIndicator> {
    let mut indicators = batch_crawl_indicators(status);
    for &id in &status.artist_crawls.pending {
        indicators.insert(
            id,
            CrawlIndicator {
                state: "queued",
                label: "单艺人抓取 · 已排队".into(),
            },
        );
    }
    if let Some(id) = status.artist_crawls.active {
        let (state, label) = if status.request_artist == Some(id) {
            ("fetching", "单艺人抓取 · 抓取中")
        } else {
            ("waiting", "单艺人抓取 · 等待间隔")
        };
        indicators.insert(
            id,
            CrawlIndicator {
                state,
                label: label.into(),
            },
        );
    }
    indicators
}

fn batch_crawl_indicators(status: &Status) -> HashMap<u64, CrawlIndicator> {
    let Some((kind, batch)) = active_crawl(status) else {
        return HashMap::new();
    };
    let artists: HashMap<_, _> = status
        .artists
        .iter()
        .map(|(id, artist)| (*id, artist.as_ref()))
        .collect();
    let mut indicators = HashMap::new();
    let mut queue_position = 0;
    for (index, &id) in batch.artist_ids.iter().enumerate() {
        let Some(&artist) = artists.get(&id) else {
            continue;
        };
        let (state, label) = match index.cmp(&batch.cursor) {
            Ordering::Greater => {
                queue_position += 1;
                ("queued", format!("{kind} · 排队第 {queue_position} 位"))
            }
            Ordering::Equal if status.request_artist == Some(id) => {
                ("fetching", format!("{kind} · 抓取中"))
            }
            Ordering::Equal => ("waiting", format!("{kind} · 等待间隔")),
            Ordering::Less => {
                let Some(artist) = artist else { continue };
                if status
                    .crawl_started_ms
                    .is_some_and(|start| artist.last_attempt_ms < start)
                {
                    continue;
                }
                if artist.error.is_some() {
                    ("failed", format!("{kind} · 失败"))
                } else {
                    ("completed", format!("{kind} · 已完成"))
                }
            }
        };
        indicators.insert(id, CrawlIndicator { state, label });
    }
    indicators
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

pub(super) fn artist_names_and_order<'a>(
    watchlist: &'a [WatchlistEntry<'_>],
) -> (HashMap<String, &'a str>, Vec<String>) {
    let mut order = Vec::new();
    let mut names = HashMap::new();
    for entry in watchlist {
        let id = entry.id.to_string();
        names.insert(id.clone(), entry.display_name.as_ref());
        order.push(id);
    }
    (names, order)
}

pub(super) fn ordered_watchlist(status: &Status, now: i64) -> Vec<WatchlistEntry<'_>> {
    let mut entries = status.ordered_artists(now);
    if let Some((_, batch)) = active_crawl(status) {
        let ranks: HashMap<_, _> = batch
            .artist_ids
            .iter()
            .enumerate()
            .map(|(index, &id)| (id, index))
            .collect();
        entries.sort_by_key(|entry| ranks.get(&entry.id).copied().unwrap_or(usize::MAX));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawl_indicators_follow_the_active_batch_and_hide_after_completion() -> anyhow::Result<()> {
        use crate::store::{CrawlAttempt, CrawlPlan, Plan, RequestKind, Settings, Store};

        let folder = tempfile::tempdir()?;
        let ids = [3, 4, 5, 6];
        let settings = Settings::default();
        let store = Store::open(&folder.path().join("djcat.redb"), &ids, settings)?;
        let daily = Plan {
            day: 1,
            schedule_key: settings.schedule.key(),
            run_at_ms: 1_000,
            batch: CrawlBatch::default(),
        };
        store.save_plan(&daily)?;
        assert!(crawl_indicators(&store.status(1_000)?).is_empty());

        let mut plan = CrawlPlan::Daily(daily);
        plan.batch_mut().artist_ids = ids.to_vec();
        plan.batch_mut().started = true;
        store.save_crawl(&plan, Some(1_000))?;
        let indicators = crawl_indicators(&store.status(1_000)?);
        assert_eq!(indicators[&3].state, "waiting");
        assert_eq!(indicators[&5].label, "每日抓取 · 排队第 2 位");

        let mut updates = store.dashboard_updates();
        assert!(store.begin_request(3, RequestKind::Crawl)?);
        assert!(updates.has_changed()?);
        updates.borrow_and_update();
        assert_eq!(
            crawl_indicators(&store.status(1_010)?)[&3].state,
            "fetching"
        );
        store.finish_request(1_100)?;
        assert!(updates.has_changed()?);
        assert_eq!(crawl_indicators(&store.status(1_020)?)[&3].state, "waiting");

        plan.batch_mut().cursor = 1;
        store.record_attempt(3, Some(Ok(Vec::new())), 1_020, CrawlAttempt::Batch(&plan))?;
        plan.batch_mut().cursor = 2;
        store.record_attempt(
            4,
            Some(Err(anyhow::anyhow!("timeout"))),
            1_030,
            CrawlAttempt::Batch(&plan),
        )?;
        store.record_profile(
            6,
            Some(&crate::concerts::ArtistProfile {
                name: "Alpha".into(),
                avatar: None,
            }),
            1_030,
        )?;
        assert_eq!(store.watchlist(1_030)?, [6, 3, 4, 5]);
        store.queue_manual_crawl(1_030)?;
        assert_eq!(store.manual_crawl()?.unwrap().artist_ids, [6, 3, 4, 5]);
        let snapshot = store.status(1_030)?;
        let visible_order = |snapshot: &Status| {
            let watchlist = ordered_watchlist(snapshot, 1_030);
            artist_names_and_order(&watchlist).1
        };
        assert_eq!(visible_order(&snapshot), ["3", "4", "5", "6"]);
        let indicators = crawl_indicators(&snapshot);
        assert_eq!(indicators[&3].label, "每日抓取 · 已完成");
        assert_eq!(indicators[&4].state, "failed");
        assert_eq!(indicators[&5].state, "waiting");
        assert_eq!(indicators[&6].label, "每日抓取 · 排队第 1 位");

        for id in [5, 6] {
            plan.batch_mut().cursor += 1;
            store.record_attempt(id, Some(Ok(Vec::new())), 1_040, CrawlAttempt::Batch(&plan))?;
        }
        let status = store.status(1_040)?;
        assert!(crawl_indicators(&status).is_empty());
        assert_eq!(visible_order(&status), ["6", "3", "4", "5"]);
        let mut manual = CrawlPlan::Manual(store.manual_crawl()?.unwrap());
        manual.batch_mut().started = true;
        store.save_crawl(&manual, Some(2_000))?;
        let indicators = crawl_indicators(&store.status(2_000)?);
        assert_eq!(indicators[&6].label, "临时抓取 · 等待间隔");
        assert_eq!(indicators[&3].state, "queued");
        Ok(())
    }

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
            request_pacing: Default::default(),
            plan: None,
            manual_crawl: None,
            artist_crawls: Default::default(),
            crawl_started_ms: None,
            request_artist: None,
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
                        concerts: vec![event(51, 150), event(31, 200)],
                        ..Artist::default()
                    }),
                ),
                (
                    3,
                    Some(Artist {
                        name: Some("legacy".into()),
                        concerts: vec![event(31, 200), event(51, 150)],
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
            profiles: HashMap::from([(
                3,
                crate::concerts::ArtistProfile {
                    name: "Zeta".into(),
                    avatar: None,
                },
            )]),
            avatars: HashMap::new(),
            covers: HashMap::new(),
            locations: HashMap::new(),
            pending: 0,
            failed: 0,
            last_sent_ms: None,
        };
        let watchlist = ordered_watchlist(&status, 100);
        let (names, order) = artist_names_and_order(&watchlist);
        assert_eq!(order, ["3", "5", "2", "1", "4"]);
        assert_eq!(names["3"], "Zeta");
        assert_eq!(names["5"], "alpha");

        let content = dashboard_content(&status, &watchlist, 100);
        assert_eq!(content.concert_order, ["51", "31", "21", "22"]);
        assert_eq!(content.artist_tiles[&2].concert_count, 2);
        assert_eq!(content.artist_tiles[&4].concert_count, 0);
        assert_eq!(content.concerts[&31].artist_id, "5");
        assert_eq!(content.concerts[&31].artist_ids, ["5", "3"]);
        assert_eq!(
            content.concerts[&21].url,
            "https://music.163.com/show/m/detail/21"
        );
        assert_eq!(content.concerts[&21].start_ms, 300);
    }
}
