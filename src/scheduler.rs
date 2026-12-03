use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};

use crate::{
    concerts::{Client, Listing},
    config::Schedule,
    images::ImageCache,
    store::{
        ArtistPreparation, CrawlAttempt, CrawlBatch, CrawlPlan, MetadataLookup, Plan, RequestKind,
        Store,
    },
};

pub fn run(store: Arc<Store>, images: &ImageCache) -> Result<()> {
    let client = Client::new();
    let mut next_request = Instant::now();
    // When the previous process stopped during a request, apply a full gap
    // from recovery since its exact completion time is unknown.
    if store.request_in_flight()? {
        finish_request(&store, &mut next_request)?;
    }
    loop {
        run_artist_crawls(&client, &store, images, &mut next_request)?;
        let schedule = store.settings()?.schedule;
        let mut plan = get_plan(&schedule, &store)?;
        if !plan.batch.started
            && let Some(batch) = store.manual_crawl()?.filter(CrawlBatch::pending)
        {
            run_batch(
                &client,
                &store,
                images,
                &mut next_request,
                CrawlPlan::Manual(batch),
            )?;
            continue;
        }
        let remaining = plan.run_at_ms.saturating_sub(now_ms());
        if remaining > 0 {
            let wait = store.next_request_ms()?.saturating_sub(now_ms()).max(
                next_request
                    .saturating_duration_since(Instant::now())
                    .as_millis() as i64,
            );
            let mut idle = remaining.min(60_000);
            // Keep the daily crawl ahead of opportunistic image source lookups.
            if remaining > 180_000 {
                if wait == 0
                    && let Some(lookup) = store.next_metadata_lookup(now_ms())?
                {
                    refresh_metadata(&client, &store, lookup, &mut next_request)?;
                    continue;
                }
                if wait > 0 {
                    idle = idle.min(wait);
                }
            }
            thread::park_timeout(Duration::from_millis(idle as u64));
            continue;
        }
        if !plan.batch.started {
            // Recompute the plan if the machine slept past an entire day.
            if today(&schedule).num_days_from_ce() > plan.day
                || store.settings()?.schedule != schedule
            {
                continue;
            }
            plan.batch.artist_ids = store.watchlist(now_ms())?;
            if plan.batch.artist_ids.is_empty() {
                thread::park_timeout(Duration::from_secs(60));
                continue;
            }
        }
        run_batch(
            &client,
            &store,
            images,
            &mut next_request,
            CrawlPlan::Daily(plan),
        )?;
    }
}

fn run_batch(
    client: &Client,
    store: &Store,
    images: &ImageCache,
    next_request: &mut Instant,
    mut plan: CrawlPlan,
) -> Result<()> {
    let batch = plan.batch_mut();
    if !batch.started {
        batch.started = true;
        store.save_crawl(&plan, Some(now_ms()))?;
    }
    loop {
        run_artist_crawls(client, store, images, next_request)?;
        let batch = plan.batch_mut();
        let Some(&artist_id) = batch.artist_ids.get(batch.cursor) else {
            return Ok(());
        };
        batch.cursor += 1;
        let result = crawl_artist(client, store, images, next_request, artist_id, false)?;
        store.record_attempt(artist_id, result, now_ms(), CrawlAttempt::Batch(&plan))?;
    }
}

fn run_artist_crawls(
    client: &Client,
    store: &Store,
    images: &ImageCache,
    next_request: &mut Instant,
) -> Result<()> {
    while let Some(id) = store.start_artist_crawl()? {
        let result = crawl_artist(client, store, images, next_request, id, true)?;
        store.record_attempt(id, result, now_ms(), CrawlAttempt::SingleArtist)?;
    }
    Ok(())
}

fn crawl_artist(
    client: &Client,
    store: &Store,
    images: &ImageCache,
    next_request: &mut Instant,
    artist_id: u64,
    refresh_profile: bool,
) -> Result<Option<Result<Vec<Listing>>>> {
    if !store.is_watched(artist_id)? {
        return Ok(None);
    }
    let preparation = if refresh_profile {
        ArtistPreparation::FetchProfile
    } else {
        store.first_crawl_preparation(artist_id, now_ms())?
    };
    if matches!(preparation, ArtistPreparation::FetchProfile) {
        refresh_artist_profile(client, store, artist_id, next_request, RequestKind::Crawl)?;
    }
    if !matches!(preparation, ArtistPreparation::Ready) {
        images.cache_artist(store, artist_id)?;
        if !store.is_watched(artist_id)? {
            return Ok(None);
        }
    }
    let result = client.fetch(artist_id, |request| {
        paced_request(store, artist_id, next_request, request)
    })?;
    if !store.is_watched(artist_id)? {
        return Ok(None);
    }
    match &result {
        Ok(concerts) => eprintln!(
            "歌手 {artist_id} 的演出列表已更新，共 {} 条",
            concerts.len()
        ),
        Err(error) => eprintln!("歌手 {artist_id} 抓取失败：{error:#}"),
    }
    Ok(Some(result))
}

fn refresh_metadata(
    client: &Client,
    store: &Store,
    lookup: MetadataLookup,
    next: &mut Instant,
) -> Result<()> {
    match lookup {
        MetadataLookup::Artist(id) => {
            refresh_artist_profile(client, store, id, next, RequestKind::Metadata)
        }
        MetadataLookup::Concerts(id) => {
            let result = client.fetch(id, |request| {
                paced_once(store, id, next, RequestKind::Metadata, request)
            })?;
            if let Err(error) = &result {
                eprintln!("艺人 {id} 的演出附加信息查询失败：{error:#}");
            }
            store.record_concert_lookup(id, result.as_deref().unwrap_or_default(), now_ms())
        }
    }
}

fn refresh_artist_profile(
    client: &Client,
    store: &Store,
    id: u64,
    next: &mut Instant,
    kind: RequestKind,
) -> Result<()> {
    let result = paced_once(store, id, next, kind, &mut || client.profile(id))?;
    if let Err(error) = &result {
        eprintln!("艺人 {id} 的资料查询失败：{error:#}");
    }
    store.record_profile(id, result.as_ref().ok(), now_ms())
}

fn get_plan(schedule: &Schedule, store: &Store) -> Result<Plan> {
    let today = today(schedule);
    let today_key = today.num_days_from_ce();
    let schedule_key = schedule.key();
    let day = match store.plan()? {
        Some(plan) if plan.batch.started && !plan.batch.pending() => {
            today_key.max(plan.day.checked_add(1).context("调度日期溢出")?)
        }
        Some(plan) if plan.batch.started => return Ok(plan),
        Some(plan) if plan.day >= today_key => {
            if plan.schedule_key == schedule_key {
                return Ok(plan);
            }
            plan.day
        }
        _ => today_key,
    };
    let date = NaiveDate::from_num_days_from_ce_opt(day).context("无效的调度日期")?;
    let jitter = rand::random_range(0..=i64::from(schedule.start_jitter_minutes) * 60);
    let planned = date.and_time(schedule.daily_start) + chrono::Duration::seconds(jitter);
    let timezone = schedule.timezone;
    // The chosen local time may be skipped by a daylight-saving transition.
    let run_at = (0..=180)
        .find_map(|minute| {
            timezone
                .from_local_datetime(&(planned + chrono::Duration::minutes(minute)))
                .earliest()
        })
        .context("无法确定当天的本地启动时间")?;
    let plan = Plan {
        day,
        schedule_key,
        run_at_ms: run_at.timestamp_millis(),
        batch: CrawlBatch::default(),
    };
    store.save_plan(&plan)?;
    Ok(plan)
}

fn today(schedule: &Schedule) -> NaiveDate {
    Utc::now().with_timezone(&schedule.timezone).date_naive()
}

fn paced_request<T>(
    store: &Store,
    artist_id: u64,
    next_request: &mut Instant,
    request: &mut dyn FnMut() -> Result<T>,
) -> Result<Result<T>> {
    for attempt in 0..2 {
        let result = paced_once(store, artist_id, next_request, RequestKind::Crawl, request)?;
        if result.is_ok() || attempt == 1 || !store.is_watched(artist_id)? {
            return Ok(result);
        }
    }
    unreachable!()
}

fn paced_once<T>(
    store: &Store,
    artist_id: u64,
    next_request: &mut Instant,
    kind: RequestKind,
    request: &mut dyn FnMut() -> Result<T>,
) -> Result<Result<T>> {
    thread::sleep(next_request.saturating_duration_since(Instant::now()));
    wait_until(store.next_request_ms()?);
    if !store.begin_request(artist_id, kind)? {
        return Ok(Err(anyhow::anyhow!("艺人已从监控列表移除")));
    }
    let result = request();
    finish_request(store, next_request)?;
    Ok(result)
}

fn finish_request(store: &Store, next_request: &mut Instant) -> Result<()> {
    let pacing = store.request_pacing()?;
    let min_ms = u64::from(pacing.min_seconds) * 1000;
    let jitter_ms = u64::from(pacing.jitter_seconds) * 1000;
    let delay_ms = min_ms + rand::random_range(0..=jitter_ms);
    *next_request = Instant::now() + Duration::from_millis(delay_ms);
    store.finish_request(now_ms() + delay_ms as i64)
}

fn wait_until(timestamp_ms: i64) {
    loop {
        let remaining = timestamp_ms.saturating_sub(now_ms());
        if remaining <= 0 {
            return;
        }
        thread::sleep(Duration::from_millis(remaining.min(60_000) as u64));
    }
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ureq::{Body, SendBody, http::Request, http::Response, middleware::MiddlewareNext};

    use super::*;
    use crate::{
        concerts::ArtistProfile,
        config::RequestPacing,
        store::{ArtistCrawlRequest, ImageKind, Settings},
    };

    #[test]
    fn first_crawl_fetches_profile_and_avatar_before_concerts() -> Result<()> {
        const PROFILE: &str = "/api/artist/3";
        const AVATAR: &str = "/avatar.png";
        const CONCERTS: &str = "/api/concert/list/artconcerts";
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

        for (manual, avatar_available) in [(false, true), (true, true), (true, false)] {
            let folder = tempfile::tempdir()?;
            let settings = Settings::default();
            let store = Arc::new(Store::open(
                &folder.path().join("djcat.redb"),
                &[],
                settings,
            )?);
            store.update_schedule(
                settings.schedule,
                Some(RequestPacing {
                    min_seconds: 0,
                    jitter_seconds: 0,
                }),
            )?;
            assert!(store.add_artist(3)?);

            let directory = Arc::new(folder.path().join("images"));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let observed = Arc::clone(&requests);
            let requested_store = Arc::clone(&store);
            let requested_directory = Arc::clone(&directory);
            let agent = ureq::Agent::config_builder()
                .middleware(move |request: Request<SendBody>, _: MiddlewareNext| {
                    observed.lock().unwrap().push(request.uri().path().to_owned());
                    let (status, data): (u16, &[u8]) = match request.uri().path() {
                        PROFILE => (200, br#"{"code":200,"artist":{"name":"Artist Three","img1v1Url":"https://p1.music.126.net/avatar.png"}}"#),
                        AVATAR if avatar_available => (200, PNG),
                        AVATAR => (503, b""),
                        CONCERTS => {
                            assert_eq!(requested_store.status(now_ms()).unwrap().profiles[&3].name, "Artist Three");
                            let image = requested_store.image(ImageKind::Artist, 3).unwrap();
                            if avatar_available {
                                let file = requested_directory.join(image.unwrap().file);
                                assert_eq!(std::fs::read(file).unwrap(), PNG);
                            } else {
                                assert!(image.is_none());
                            }
                            (200, br#"{"code":200,"hasMore":false,"data":[]}"#)
                        }
                        path => panic!("unexpected request to {path}"),
                    };
                    Ok(Response::builder().status(status).body(Body::builder().data(data))?)
                })
                .build()
                .new_agent();
            let client = Client::with_agent(agent.clone());
            let images = ImageCache::with_agent(directory, agent);
            let mut next_request = Instant::now();
            for _ in 0..2 {
                let plan = if manual {
                    store.queue_manual_crawl(now_ms())?;
                    CrawlPlan::Manual(store.manual_crawl()?.unwrap())
                } else {
                    let mut plan = get_plan(&settings.schedule, &store)?;
                    plan.batch.artist_ids = store.watchlist(now_ms())?;
                    CrawlPlan::Daily(plan)
                };
                run_batch(&client, &store, &images, &mut next_request, plan)?;
            }
            assert_eq!(
                *requests.lock().unwrap(),
                [PROFILE, AVATAR, CONCERTS, CONCERTS]
            );
        }
        Ok(())
    }

    #[test]
    fn queued_artist_refreshes_cached_profile_and_concerts_before_resuming_batch() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("djcat.redb");
        let settings = Settings::default();
        let store = Store::open(&path, &[3, 4, 5], settings)?;
        store.update_schedule(
            settings.schedule,
            Some(RequestPacing {
                min_seconds: 0,
                jitter_seconds: 0,
            }),
        )?;
        store.record_profile(
            3,
            Some(&ArtistProfile {
                name: "Old name".into(),
                avatar: None,
            }),
            1,
        )?;
        let mut daily = get_plan(&settings.schedule, &store)?;
        daily.batch = CrawlBatch {
            artist_ids: vec![3, 4],
            cursor: 1,
            started: true,
        };
        store.record_attempt(
            3,
            Some(Ok(Vec::new())),
            1,
            CrawlAttempt::Batch(&CrawlPlan::Daily(daily)),
        )?;
        assert!(matches!(
            store.queue_artist_crawl(3)?,
            ArtistCrawlRequest::Queued
        ));
        assert!(matches!(
            store.queue_artist_crawl(5)?,
            ArtistCrawlRequest::Queued
        ));
        assert!(store.remove_artist(5)?);
        assert!(matches!(
            store.queue_artist_crawl(5)?,
            ArtistCrawlRequest::NotWatched
        ));
        assert_eq!(store.start_artist_crawl()?, Some(3));
        drop(store);

        let store = Store::open(&path, &[], settings)?;
        assert!(matches!(
            store.queue_artist_crawl(3)?,
            ArtistCrawlRequest::AlreadyQueued
        ));
        assert!(store.add_artist(5)?);
        let daily = store.plan()?.context("missing daily plan")?;
        assert_eq!(daily.batch.cursor, 1);

        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&requests);
        let agent = ureq::Agent::config_builder()
            .middleware(move |request: Request<SendBody>, _: MiddlewareNext| {
                let path = request.uri().path();
                let (kind, id, data): (_, _, &[u8]) = match path {
                    "/api/artist/3" => (
                        "profile",
                        "3",
                        br#"{"code":200,"artist":{"name":"Fresh name"}}"#,
                    ),
                    "/api/artist/4" => (
                        "profile",
                        "4",
                        br#"{"code":200,"artist":{"name":"Artist Four"}}"#,
                    ),
                    "/api/concert/list/artconcerts" => (
                        "concerts",
                        request.headers()["referer"]
                            .to_str()
                            .expect("artist page referer is ASCII")
                            .rsplit_once("id=")
                            .unwrap()
                            .1,
                        br#"{"code":200,"hasMore":false,"data":[]}"#,
                    ),
                    _ => panic!("unexpected request to {path}"),
                };
                observed.lock().unwrap().push((kind, id.to_owned()));
                Ok(Response::new(Body::builder().data(data)))
            })
            .build()
            .new_agent();
        let client = Client::with_agent(agent.clone());
        let images = ImageCache::with_agent(Arc::new(folder.path().join("images")), agent);
        run_batch(
            &client,
            &store,
            &images,
            &mut Instant::now(),
            CrawlPlan::Daily(daily),
        )?;
        assert_eq!(
            *requests.lock().unwrap(),
            [
                ("profile", "3".into()),
                ("concerts", "3".into()),
                ("profile", "4".into()),
                ("concerts", "4".into())
            ],
        );
        let status = store.status(now_ms())?;
        assert_eq!(status.profiles[&3].name, "Fresh name");
        assert!(status.artists.iter().any(|(id, artist)| {
            *id == 3
                && artist
                    .as_ref()
                    .is_some_and(|artist| artist.last_attempt_ms > 1 && artist.error.is_none())
        }));
        assert_eq!(status.plan.unwrap().batch.cursor, 2);
        assert!(store.start_artist_crawl()?.is_none());
        Ok(())
    }

    #[test]
    fn request_cooldown_uses_the_saved_minimum_and_jitter() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("djcat.redb");
        let settings = Settings::default();
        let store = Store::open(&path, &[], settings)?;
        assert_eq!(store.request_pacing()?, RequestPacing::default());

        for (min_seconds, jitter_seconds) in [(0, 0), (15, 0), (75, 15)] {
            let pacing = RequestPacing {
                min_seconds,
                jitter_seconds,
            };
            store.update_schedule(settings.schedule, Some(pacing))?;
            let before = Instant::now();
            let mut deadline = before;
            let before_ms = now_ms();
            finish_request(&store, &mut deadline)?;
            let after = Instant::now();
            let after_ms = now_ms();
            let earliest = before + Duration::from_secs(u64::from(min_seconds));
            let latest =
                after + Duration::from_secs(u64::from(min_seconds) + u64::from(jitter_seconds));
            assert!((earliest..=latest).contains(&deadline));
            let earliest_ms = before_ms + i64::from(min_seconds) * 1000;
            let latest_ms = after_ms + (i64::from(min_seconds) + i64::from(jitter_seconds)) * 1000;
            assert!((earliest_ms..=latest_ms).contains(&store.next_request_ms()?));
        }

        drop(store);
        let store = Store::open(&path, &[], settings)?;
        assert_eq!(
            store.request_pacing()?,
            RequestPacing {
                min_seconds: 75,
                jitter_seconds: 15
            }
        );
        Ok(())
    }
}
