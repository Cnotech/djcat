use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{HashMap, HashSet, VecDeque},
    fs,
    num::NonZeroU64,
    path::Path,
};

use anyhow::{Context, Result};
use redb::{Database, DatabaseError, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::watch;

use crate::{
    concerts::{ArtistProfile, Concert, Listing, VenueLocation},
    config::{RequestPacing, Schedule},
};

const PLAN: TableDefinition<&str, &[u8]> = TableDefinition::new("plan");
const ARTIST_CRAWLS_KEY: &str = "artists";
const PACING: TableDefinition<&str, i64> = TableDefinition::new("pacing");
const CRAWL_REQUEST_ARTIST: &str = "crawl_request_artist";
const ARTISTS: TableDefinition<u64, &[u8]> = TableDefinition::new("artists");
const NOTIFICATIONS: TableDefinition<(u64, u64), &[u8]> = TableDefinition::new("notifications");
const PENDING: TableDefinition<(u64, u64), ()> = TableDefinition::new("pending_notifications");
const SETTINGS: TableDefinition<&str, &[u8]> = TableDefinition::new("settings");
const WATCHLIST: TableDefinition<u64, u64> = TableDefinition::new("watchlist");
const RUNTIME_KEY: &str = "runtime";
const REQUEST_PACING_KEY: &str = "request_pacing";
const PROFILES: TableDefinition<u64, &[u8]> = TableDefinition::new("artist_profiles");
const COVERS: TableDefinition<u64, Option<&str>> = TableDefinition::new("concert_covers");
const IMAGE_CHECKS: TableDefinition<(u8, u64), i64> = TableDefinition::new("image_source_checks");
const IMAGES: TableDefinition<(u8, u64), &[u8]> = TableDefinition::new("cached_images");
const VENUES: TableDefinition<u64, &[u8]> = TableDefinition::new("concert_locations");
const VENUE_CHECKS: TableDefinition<u64, i64> = TableDefinition::new("location_source_checks");
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub enum ImageKind {
    Artist,
    Cover,
}

impl ImageKind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "artist" => Some(Self::Artist),
            "cover" => Some(Self::Cover),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Cover => "cover",
        }
    }

    fn key(self, id: u64) -> (u8, u64) {
        (self as u8, id)
    }
}

#[derive(Deserialize, Serialize)]
pub struct CachedImage {
    pub file: String,
    pub source: String,
    pub cached_ms: i64,
}

pub struct ImageTask {
    pub kind: ImageKind,
    pub id: u64,
    pub source: String,
    pub cached: Option<CachedImage>,
}

pub enum MetadataLookup {
    Artist(u64),
    Concerts(u64),
}

pub enum ArtistPreparation {
    FetchProfile,
    CacheAvatar,
    Ready,
}

pub enum RequestKind {
    Crawl,
    Metadata,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub schedule: Schedule,
    pub wechat_enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Plan {
    pub day: i32,
    pub schedule_key: String,
    pub run_at_ms: i64,
    // Postcard encodes these fields in the same order as the original flat plan.
    pub batch: CrawlBatch,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CrawlBatch {
    pub artist_ids: Vec<u64>,
    pub cursor: usize,
    pub started: bool,
}

impl CrawlBatch {
    pub fn pending(&self) -> bool {
        self.cursor < self.artist_ids.len()
    }
}

pub enum CrawlPlan {
    Daily(Plan),
    Manual(CrawlBatch),
}

impl CrawlPlan {
    pub fn batch_mut(&mut self) -> &mut CrawlBatch {
        match self {
            Self::Daily(plan) => &mut plan.batch,
            Self::Manual(batch) => batch,
        }
    }
}

pub enum ManualCrawlRequest {
    Queued,
    AlreadyQueued,
    EmptyWatchlist,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct ArtistCrawls {
    pub active: Option<u64>,
    pub pending: VecDeque<u64>,
}

pub enum ArtistCrawlRequest {
    Queued,
    AlreadyQueued,
    NotWatched,
}

pub enum CrawlAttempt<'a> {
    Batch(&'a CrawlPlan),
    SingleArtist,
}

#[derive(Default, Debug, Deserialize, Serialize)]
pub struct Artist {
    pub name: Option<String>,
    pub last_attempt_ms: i64,
    pub last_success_ms: Option<i64>,
    pub error: Option<String>,
    pub concerts: Vec<Concert>,
}

pub struct WatchlistEntry<'a> {
    pub id: u64,
    pub artist: Option<&'a Artist>,
    pub display_name: Cow<'a, str>,
    pub concert_count: usize,
}

struct WatchedArtists {
    artists: Vec<(u64, Option<Artist>)>,
    profiles: HashMap<u64, ArtistProfile>,
}

impl WatchedArtists {
    fn ordered_ids(&self, now_ms: i64) -> Vec<u64> {
        order_artists(&self.artists, &self.profiles, now_ms)
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Notification {
    pub artist_id: u64,
    pub concert: Concert,
    pub attempts: u32,
    pub next_attempt_ms: i64,
    pub sent_ms: Option<i64>,
    pub last_error: Option<String>,
}

pub struct Status {
    pub settings: Settings,
    pub request_pacing: RequestPacing,
    pub plan: Option<Plan>,
    pub manual_crawl: Option<CrawlBatch>,
    pub artist_crawls: ArtistCrawls,
    pub crawl_started_ms: Option<i64>,
    pub request_artist: Option<u64>,
    pub artists: Vec<(u64, Option<Artist>)>,
    pub profiles: HashMap<u64, ArtistProfile>,
    pub avatars: HashMap<u64, String>,
    pub covers: HashMap<u64, String>,
    pub locations: HashMap<u64, Option<VenueLocation>>,
    pub pending: usize,
    pub failed: usize,
    pub last_sent_ms: Option<i64>,
}

impl Status {
    pub fn ordered_artists(&self, now_ms: i64) -> Vec<WatchlistEntry<'_>> {
        order_artists(&self.artists, &self.profiles, now_ms)
    }
}

#[derive(Clone, Copy, Default)]
pub struct DashboardRevision {
    pub state: u64,
    pub content: u64,
}

pub struct Store {
    db: Database,
    _instance_lock: fs::File,
    dashboard_updates: watch::Sender<DashboardRevision>,
}

impl Store {
    pub fn open(path: &Path, initial_ids: &[u64], initial_settings: Settings) -> Result<Self> {
        let path = std::path::absolute(path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let instance_lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("redb.lock"))?;
        instance_lock
            .try_lock()
            .map_err(anyhow::Error::from)
            .context("无法锁定数据库，检查是否已有 djcat 实例正在运行")?;
        let db = Database::create(&path)
            .with_context(|| format!("打开数据库 {} 失败", path.display()))?;
        let txn = db.begin_write()?;
        txn.open_table(PLAN)?;
        // A previous process's open request is still paced on recovery, but is no longer active.
        txn.open_table(PACING)?.remove(CRAWL_REQUEST_ARTIST)?;
        txn.open_table(ARTISTS)?;
        txn.open_table(NOTIFICATIONS)?;
        txn.open_table(PENDING)?;
        txn.open_table(PROFILES)?;
        txn.open_table(COVERS)?;
        txn.open_table(IMAGE_CHECKS)?;
        txn.open_table(IMAGES)?;
        txn.open_table(VENUES)?;
        txn.open_table(VENUE_CHECKS)?;
        {
            let mut settings = txn.open_table(SETTINGS)?;
            let mut watchlist = txn.open_table(WATCHLIST)?;
            if settings.get(RUNTIME_KEY)?.is_none() {
                for (order, &id) in initial_ids.iter().enumerate() {
                    if watchlist.get(id)?.is_none() {
                        watchlist.insert(id, order as u64)?;
                    }
                }
                settings.insert(RUNTIME_KEY, encode(&initial_settings)?.as_slice())?;
            }
        }
        txn.commit()?;
        Ok(Self {
            db,
            _instance_lock: instance_lock,
            dashboard_updates: watch::Sender::new(DashboardRevision::default()),
        })
    }

    pub fn dashboard_revision(&self) -> DashboardRevision {
        *self.dashboard_updates.borrow()
    }

    pub fn dashboard_updates(&self) -> watch::Receiver<DashboardRevision> {
        self.dashboard_updates.subscribe()
    }

    fn publish_dashboard_change(&self, content_changed: bool) {
        self.dashboard_updates.send_modify(|revision| {
            revision.state += 1;
            if content_changed {
                revision.content = revision.state;
            }
        });
    }

    pub fn settings(&self) -> Result<Settings> {
        let txn = self.db.begin_read()?;
        read_settings(&txn.open_table(SETTINGS)?)
    }

    pub fn request_pacing(&self) -> Result<RequestPacing> {
        let txn = self.db.begin_read()?;
        read_request_pacing(&txn.open_table(SETTINGS)?)
    }

    pub fn update_schedule(&self, schedule: Schedule, pacing: Option<RequestPacing>) -> Result<()> {
        schedule.validate()?;
        self.update_settings(|settings| settings.schedule = schedule, pacing)
    }

    pub fn set_wechat_enabled(&self, enabled: bool) -> Result<()> {
        self.update_settings(|settings| settings.wechat_enabled = enabled, None)
    }

    fn update_settings(
        &self,
        update: impl FnOnce(&mut Settings),
        pacing: Option<RequestPacing>,
    ) -> Result<()> {
        let txn = self.db.begin_write()?;
        let content_changed;
        {
            let mut table = txn.open_table(SETTINGS)?;
            let mut settings = read_settings(&table)?;
            let timezone = settings.schedule.timezone;
            update(&mut settings);
            content_changed = timezone != settings.schedule.timezone;
            table.insert(RUNTIME_KEY, encode(&settings)?.as_slice())?;
            if let Some(pacing) = pacing {
                table.insert(REQUEST_PACING_KEY, encode(&pacing)?.as_slice())?;
            }
        }
        txn.commit()?;
        self.publish_dashboard_change(content_changed);
        Ok(())
    }

    pub fn watchlist(&self, now_ms: i64) -> Result<Vec<u64>> {
        watchlist_ids(&self.db, now_ms)
    }

    pub fn read_watchlist(path: &Path, now_ms: i64) -> Result<Vec<u64>> {
        let db = Database::open(path)
            .map_err(|error| match error {
                DatabaseError::DatabaseAlreadyOpen => {
                    anyhow::Error::new(error).context("请先停止正在使用该数据库的 DJCat 服务")
                }
                _ => error.into(),
            })
            .with_context(|| format!("读取数据库 {} 失败", path.display()))?;
        watchlist_ids(&db, now_ms)
    }

    pub fn is_watched(&self, id: u64) -> Result<bool> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(WATCHLIST)?;
        Ok(table.get(id)?.is_some())
    }

    pub fn add_artist(&self, id: u64) -> Result<bool> {
        let id = NonZeroU64::new(id).context("艺人 ID 必须是正整数")?;
        Ok(self.add_artists(&[id])? == 1)
    }

    pub fn add_artists(&self, ids: &[NonZeroU64]) -> Result<usize> {
        let txn = self.db.begin_write()?;
        let mut added = 0;
        {
            let mut table = txn.open_table(WATCHLIST)?;
            let mut last_order: Option<u64> = None;
            for id in ids {
                let id = id.get();
                if table.get(id)?.is_some() {
                    continue;
                }
                if added == 0 {
                    for entry in table.iter()? {
                        let (_, order) = entry?;
                        last_order = last_order.max(Some(order.value()));
                    }
                }
                let order = last_order.map_or(Ok(0), |order| {
                    order.checked_add(1).context("监控列表排序溢出")
                })?;
                table.insert(id, order)?;
                last_order = Some(order);
                added += 1;
            }
        }
        if added > 0 {
            txn.commit()?;
            self.publish_dashboard_change(true);
        }
        Ok(added)
    }

    pub fn remove_artist(&self, id: u64) -> Result<bool> {
        let txn = self.db.begin_write()?;
        let removed = txn.open_table(WATCHLIST)?.remove(id)?.is_some();
        if removed {
            let mut plans = txn.open_table(PLAN)?;
            let mut crawls = read_artist_crawls(&plans)?;
            if let Some(index) = crawls.pending.iter().position(|&queued| queued == id) {
                crawls.pending.remove(index);
                plans.insert(ARTIST_CRAWLS_KEY, encode(&crawls)?.as_slice())?;
            }
        }
        txn.commit()?;
        if removed {
            self.publish_dashboard_change(true);
        }
        Ok(removed)
    }

    pub fn plan(&self) -> Result<Option<Plan>> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(PLAN)?;
        table
            .get("daily")?
            .map(|value| decode(value.value()))
            .transpose()
    }

    pub fn save_plan(&self, plan: &Plan) -> Result<()> {
        let txn = self.db.begin_write()?;
        txn.open_table(PLAN)?
            .insert("daily", encode(plan)?.as_slice())?;
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(())
    }

    pub fn manual_crawl(&self) -> Result<Option<CrawlBatch>> {
        let txn = self.db.begin_read()?;
        let plans = txn.open_table(PLAN)?;
        plans
            .get("manual")?
            .map(|value| decode(value.value()))
            .transpose()
    }

    pub fn queue_manual_crawl(&self, now_ms: i64) -> Result<ManualCrawlRequest> {
        let txn = self.db.begin_write()?;
        {
            let mut plans = txn.open_table(PLAN)?;
            if let Some(entry) = plans.get("manual")?
                && decode::<CrawlBatch>(entry.value())?.pending()
            {
                return Ok(ManualCrawlRequest::AlreadyQueued);
            }
            let watched = read_watched_artists(
                &txn.open_table(WATCHLIST)?,
                &txn.open_table(ARTISTS)?,
                &txn.open_table(PROFILES)?,
            )?;
            let artist_ids = watched.ordered_ids(now_ms);
            if artist_ids.is_empty() {
                return Ok(ManualCrawlRequest::EmptyWatchlist);
            }
            let batch = CrawlBatch {
                artist_ids,
                ..CrawlBatch::default()
            };
            plans.insert("manual", encode(&batch)?.as_slice())?;
        }
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(ManualCrawlRequest::Queued)
    }

    pub fn queue_artist_crawl(&self, id: u64) -> Result<ArtistCrawlRequest> {
        let txn = self.db.begin_write()?;
        if txn.open_table(WATCHLIST)?.get(id)?.is_none() {
            return Ok(ArtistCrawlRequest::NotWatched);
        }
        {
            let mut plans = txn.open_table(PLAN)?;
            let mut crawls = read_artist_crawls(&plans)?;
            if crawls.active == Some(id) || crawls.pending.contains(&id) {
                return Ok(ArtistCrawlRequest::AlreadyQueued);
            }
            crawls.pending.push_back(id);
            plans.insert(ARTIST_CRAWLS_KEY, encode(&crawls)?.as_slice())?;
        }
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(ArtistCrawlRequest::Queued)
    }

    pub fn start_artist_crawl(&self) -> Result<Option<u64>> {
        let txn = self.db.begin_write()?;
        let id = {
            let mut plans = txn.open_table(PLAN)?;
            let mut crawls = read_artist_crawls(&plans)?;
            if crawls.active.is_some() {
                return Ok(crawls.active);
            }
            let Some(id) = crawls.pending.pop_front() else {
                return Ok(None);
            };
            crawls.active = Some(id);
            plans.insert(ARTIST_CRAWLS_KEY, encode(&crawls)?.as_slice())?;
            id
        };
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(Some(id))
    }

    pub fn save_crawl(&self, plan: &CrawlPlan, started_at_ms: Option<i64>) -> Result<()> {
        let txn = self.db.begin_write()?;
        write_crawl(&txn, plan)?;
        if let Some(started_at_ms) = started_at_ms {
            txn.open_table(PACING)?
                .insert("crawl_started_ms", started_at_ms)?;
        }
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(())
    }

    pub fn next_request_ms(&self) -> Result<i64> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(PACING)?;
        Ok(table
            .get("next_request_ms")?
            .map_or(0, |value| value.value()))
    }

    pub fn request_in_flight(&self) -> Result<bool> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(PACING)?;
        Ok(table.get("in_flight")?.is_some())
    }

    pub fn begin_request(&self, artist_id: u64, kind: RequestKind) -> Result<bool> {
        let txn = self.db.begin_write()?;
        if txn.open_table(WATCHLIST)?.get(artist_id)?.is_none() {
            return Ok(false);
        }
        let crawl = matches!(kind, RequestKind::Crawl);
        {
            let mut pacing = txn.open_table(PACING)?;
            pacing.insert("in_flight", 1)?;
            if crawl {
                pacing.insert(CRAWL_REQUEST_ARTIST, artist_id.cast_signed())?;
            }
        }
        txn.commit()?;
        if crawl {
            self.publish_dashboard_change(false);
        }
        Ok(true)
    }

    pub fn finish_request(&self, next_request_ms: i64) -> Result<()> {
        let txn = self.db.begin_write()?;
        let crawl = {
            let mut pacing = txn.open_table(PACING)?;
            pacing.remove("in_flight")?;
            pacing.insert("next_request_ms", next_request_ms)?;
            pacing.remove(CRAWL_REQUEST_ARTIST)?.is_some()
        };
        txn.commit()?;
        if crawl {
            self.publish_dashboard_change(false);
        }
        Ok(())
    }

    pub fn record_attempt(
        &self,
        artist_id: u64,
        result: Option<Result<Vec<Listing>>>,
        now_ms: i64,
        attempt: CrawlAttempt<'_>,
    ) -> Result<()> {
        let txn = self.db.begin_write()?;
        let updated = result.is_some() && txn.open_table(WATCHLIST)?.get(artist_id)?.is_some();
        if let Some(result) = result.filter(|_| updated) {
            let mut artists = txn.open_table(ARTISTS)?;
            let mut artist: Artist = artists
                .get(artist_id)?
                .map(|value| decode(value.value()))
                .transpose()?
                .unwrap_or_default();
            artist.last_attempt_ms = now_ms;
            match result {
                Ok(listings) => {
                    save_concert_metadata(&txn, artist_id, &listings, now_ms)?;
                    let concerts: Vec<_> = listings
                        .into_iter()
                        .map(|listing| listing.concert)
                        .collect();
                    let mut notifications = txn.open_table(NOTIFICATIONS)?;
                    let mut pending = txn.open_table(PENDING)?;
                    for concert in concerts.iter().filter(|concert| concert.is_active(now_ms)) {
                        let key = (artist_id, concert.id);
                        if notifications.get(key)?.is_none() {
                            let notification = Notification {
                                artist_id,
                                concert: concert.clone(),
                                attempts: 0,
                                next_attempt_ms: now_ms,
                                sent_ms: None,
                                last_error: None,
                            };
                            notifications.insert(key, encode(&notification)?.as_slice())?;
                            pending.insert(key, ())?;
                        }
                    }

                    if let Some(name) = concerts.iter().find_map(|concert| concert.art_name.clone())
                    {
                        artist.name = Some(name);
                    }
                    artist.last_success_ms = Some(now_ms);
                    artist.error = None;
                    artist.concerts = concerts;
                }
                Err(error) => artist.error = Some(format!("{error:#}")),
            }
            artists.insert(artist_id, encode(&artist)?.as_slice())?;
        }
        match attempt {
            CrawlAttempt::Batch(plan) => write_crawl(&txn, plan)?,
            CrawlAttempt::SingleArtist => {
                let mut plans = txn.open_table(PLAN)?;
                let mut crawls = read_artist_crawls(&plans)?;
                crawls.active = None;
                plans.insert(ARTIST_CRAWLS_KEY, encode(&crawls)?.as_slice())?;
            }
        }
        txn.commit()?;
        self.publish_dashboard_change(updated);
        Ok(())
    }

    pub fn first_crawl_preparation(&self, id: u64, now: i64) -> Result<ArtistPreparation> {
        let txn = self.db.begin_read()?;
        if txn.open_table(ARTISTS)?.get(id)?.is_some() {
            return Ok(ArtistPreparation::Ready);
        }
        let profiles = txn.open_table(PROFILES)?;
        if let Some(profile) = read_artist_profile(&profiles, id)? {
            return Ok(if profile.avatar.is_some_and(|url| !url.is_empty()) {
                ArtistPreparation::CacheAvatar
            } else {
                ArtistPreparation::Ready
            });
        }
        let checks = txn.open_table(IMAGE_CHECKS)?;
        let due = checks
            .get(ImageKind::Artist.key(id))?
            .is_none_or(|last| now.saturating_sub(last.value()) >= DAY_MS);
        Ok(if due {
            ArtistPreparation::FetchProfile
        } else {
            ArtistPreparation::Ready
        })
    }

    pub fn next_metadata_lookup(&self, now: i64) -> Result<Option<MetadataLookup>> {
        let txn = self.db.begin_read()?;
        let ids = watched_ids(&txn.open_table(WATCHLIST)?)?;
        let profiles = txn.open_table(PROFILES)?;
        let artists = txn.open_table(ARTISTS)?;
        let covers = txn.open_table(COVERS)?;
        let checks = txn.open_table(IMAGE_CHECKS)?;
        let venue_checks = txn.open_table(VENUE_CHECKS)?;
        let venues = txn.open_table(VENUES)?;
        for id in ids {
            // Older snapshots may lack newly supported metadata for saved shows.
            let cover_due = checks
                .get(ImageKind::Cover.key(id))?
                .is_none_or(|last| now.saturating_sub(last.value()) >= DAY_MS);
            let venue_due = venue_checks
                .get(id)?
                .is_none_or(|last| now.saturating_sub(last.value()) >= DAY_MS);
            if (cover_due || venue_due)
                && let Some(value) = artists.get(id)?
            {
                let artist: Artist = decode(value.value())?;
                for concert in artist
                    .concerts
                    .iter()
                    .filter(|concert| concert.is_active(now))
                {
                    if (cover_due && covers.get(concert.id)?.is_none())
                        || (venue_due && venues.get(concert.id)?.is_none())
                    {
                        return Ok(Some(MetadataLookup::Concerts(id)));
                    }
                }
            }
            let last_profile = checks
                .get(ImageKind::Artist.key(id))?
                .map(|value| value.value());
            let interval = if profiles.get(id)?.is_some() {
                7 * DAY_MS
            } else {
                DAY_MS
            };
            if last_profile.is_none_or(|last| now.saturating_sub(last) >= interval) {
                return Ok(Some(MetadataLookup::Artist(id)));
            }
        }
        Ok(None)
    }

    pub fn record_profile(&self, id: u64, profile: Option<&ArtistProfile>, now: i64) -> Result<()> {
        let txn = self.db.begin_write()?;
        if let Some(profile) = profile {
            txn.open_table(PROFILES)?
                .insert(id, encode(profile)?.as_slice())?;
        }
        txn.open_table(IMAGE_CHECKS)?
            .insert(ImageKind::Artist.key(id), now)?;
        txn.commit()?;
        if profile.is_some() {
            self.publish_dashboard_change(false);
        }
        Ok(())
    }

    pub fn record_concert_lookup(&self, id: u64, listings: &[Listing], now: i64) -> Result<()> {
        let txn = self.db.begin_write()?;
        save_concert_metadata(&txn, id, listings, now)?;
        txn.commit()?;
        if !listings.is_empty() {
            self.publish_dashboard_change(false);
        }
        Ok(())
    }

    pub fn image_tasks(&self, now: i64) -> Result<Vec<ImageTask>> {
        let txn = self.db.begin_read()?;
        let ids = watched_ids(&txn.open_table(WATCHLIST)?)?;
        let profiles = txn.open_table(PROFILES)?;
        let artists = txn.open_table(ARTISTS)?;
        let covers = txn.open_table(COVERS)?;
        let images = txn.open_table(IMAGES)?;
        let mut jobs = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            if let Some(task) = artist_avatar_task(&profiles, &images, id)? {
                jobs.push(task);
            }
            if let Some(value) = artists.get(id)? {
                let artist: Artist = decode(value.value())?;
                for concert in artist
                    .concerts
                    .into_iter()
                    .filter(|concert| concert.is_active(now))
                {
                    if seen.insert(concert.id)
                        && let Some(value) = covers.get(concert.id)?
                        && let Some(source) = value.value()
                    {
                        jobs.push(image_task(
                            &images,
                            ImageKind::Cover,
                            concert.id,
                            source.to_owned(),
                        )?);
                    }
                }
            }
        }
        Ok(jobs)
    }

    pub fn artist_avatar_task(&self, id: u64) -> Result<Option<ImageTask>> {
        let txn = self.db.begin_read()?;
        if txn.open_table(WATCHLIST)?.get(id)?.is_none() {
            return Ok(None);
        }
        artist_avatar_task(&txn.open_table(PROFILES)?, &txn.open_table(IMAGES)?, id)
    }

    pub fn image(&self, kind: ImageKind, id: u64) -> Result<Option<CachedImage>> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(IMAGES)?;
        table
            .get(kind.key(id))?
            .map(|value| decode(value.value()))
            .transpose()
    }

    pub fn save_image(&self, kind: ImageKind, id: u64, image: &CachedImage) -> Result<()> {
        let txn = self.db.begin_write()?;
        txn.open_table(IMAGES)?
            .insert(kind.key(id), encode(image)?.as_slice())?;
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(())
    }

    pub fn next_notification(&self, now_ms: i64) -> Result<Option<Notification>> {
        let txn = self.db.begin_read()?;
        let watchlist = txn.open_table(WATCHLIST)?;
        let pending = txn.open_table(PENDING)?;
        let notifications = txn.open_table(NOTIFICATIONS)?;
        for entry in pending.iter()? {
            let (key, _) = entry?;
            if watchlist.get(key.value().0)?.is_none() {
                continue;
            }
            if let Some(value) = notifications.get(key.value())? {
                let notification: Notification = decode(value.value())?;
                if notification.next_attempt_ms <= now_ms && notification.concert.is_active(now_ms)
                {
                    return Ok(Some(notification));
                }
            }
        }
        Ok(None)
    }

    pub fn update_notification(&self, notification: &Notification) -> Result<()> {
        let txn = self.db.begin_write()?;
        let key = (notification.artist_id, notification.concert.id);
        txn.open_table(NOTIFICATIONS)?
            .insert(key, encode(notification)?.as_slice())?;
        if let Some(sent_ms) = notification.sent_ms {
            txn.open_table(PENDING)?.remove(key)?;
            txn.open_table(PACING)?.insert("last_sent_ms", sent_ms)?;
        }
        txn.commit()?;
        self.publish_dashboard_change(false);
        Ok(())
    }

    pub fn begin_notification(&self, notification: &Notification) -> Result<bool> {
        let txn = self.db.begin_write()?;
        if !read_settings(&txn.open_table(SETTINGS)?)?.wechat_enabled
            || txn
                .open_table(WATCHLIST)?
                .get(notification.artist_id)?
                .is_none()
        {
            return Ok(false);
        }
        let key = (notification.artist_id, notification.concert.id);
        txn.open_table(NOTIFICATIONS)?
            .insert(key, encode(notification)?.as_slice())?;
        txn.commit()?;
        Ok(true)
    }

    pub fn status(&self, now_ms: i64) -> Result<Status> {
        let txn = self.db.begin_read()?;
        let settings = txn.open_table(SETTINGS)?;
        let watchlist = txn.open_table(WATCHLIST)?;
        let watched = read_watched_artists(
            &watchlist,
            &txn.open_table(ARTISTS)?,
            &txn.open_table(PROFILES)?,
        )?;
        let plans = txn.open_table(PLAN)?;
        let notifications = txn.open_table(NOTIFICATIONS)?;
        let pending_table = txn.open_table(PENDING)?;
        let timing = txn.open_table(PACING)?;
        let images = txn.open_table(IMAGES)?;
        let mut avatars = HashMap::new();
        let mut covers = HashMap::new();
        let venues = txn.open_table(VENUES)?;
        let mut locations = HashMap::new();
        for &(id, ref artist) in &watched.artists {
            if let Some(value) = images.get(ImageKind::Artist.key(id))? {
                let image: CachedImage = decode(value.value())?;
                avatars.insert(id, image.file);
            }
            if let Some(artist) = artist {
                for concert in artist
                    .concerts
                    .iter()
                    .filter(|concert| concert.is_active(now_ms))
                {
                    if let Some(value) = images.get(ImageKind::Cover.key(concert.id))? {
                        let image: CachedImage = decode(value.value())?;
                        covers.insert(concert.id, image.file);
                    }
                    if let Some(value) = venues.get(concert.id)? {
                        locations.insert(concert.id, decode(value.value())?);
                    }
                }
            }
        }

        let mut pending = 0;
        let mut failed = 0;
        for entry in pending_table.iter()? {
            let (key, _) = entry?;
            if watchlist.get(key.value().0)?.is_some()
                && let Some(value) = notifications.get(key.value())?
            {
                let notification: Notification = decode(value.value())?;
                if notification.concert.is_active(now_ms) {
                    pending += 1;
                    failed += usize::from(notification.last_error.is_some());
                }
            }
        }
        Ok(Status {
            settings: read_settings(&settings)?,
            request_pacing: read_request_pacing(&settings)?,
            plan: plans
                .get("daily")?
                .map(|value| decode(value.value()))
                .transpose()?,
            manual_crawl: plans
                .get("manual")?
                .map(|value| decode(value.value()))
                .transpose()?,
            artist_crawls: read_artist_crawls(&plans)?,
            crawl_started_ms: timing.get("crawl_started_ms")?.map(|value| value.value()),
            request_artist: timing
                .get(CRAWL_REQUEST_ARTIST)?
                .map(|value| value.value().cast_unsigned()),
            artists: watched.artists,
            profiles: watched.profiles,
            avatars,
            covers,
            locations,
            pending,
            failed,
            last_sent_ms: timing.get("last_sent_ms")?.map(|value| value.value()),
        })
    }
}

fn watchlist_ids(db: &Database, now_ms: i64) -> Result<Vec<u64>> {
    let txn = db.begin_read()?;
    let watched = read_watched_artists(
        &txn.open_table(WATCHLIST)?,
        &txn.open_table(ARTISTS)?,
        &txn.open_table(PROFILES)?,
    )?;
    Ok(watched.ordered_ids(now_ms))
}

fn read_watched_artists(
    watchlist: &impl ReadableTable<u64, u64>,
    artists: &impl ReadableTable<u64, &'static [u8]>,
    profiles: &impl ReadableTable<u64, &'static [u8]>,
) -> Result<WatchedArtists> {
    let ids = watched_ids(watchlist)?;
    let mut watched = WatchedArtists {
        artists: Vec::with_capacity(ids.len()),
        profiles: HashMap::new(),
    };
    for id in ids {
        if let Some(value) = profiles.get(id)? {
            watched.profiles.insert(id, decode(value.value())?);
        }
        let artist = artists
            .get(id)?
            .map(|value| decode(value.value()))
            .transpose()?;
        watched.artists.push((id, artist));
    }
    Ok(watched)
}

fn order_artists<'a>(
    artists: &'a [(u64, Option<Artist>)],
    profiles: &'a HashMap<u64, ArtistProfile>,
    now_ms: i64,
) -> Vec<WatchlistEntry<'a>> {
    let mut ordered: Vec<_> = artists
        .iter()
        .map(|(id, artist)| {
            let artist = artist.as_ref();
            let name = artist_name(artist, profiles.get(id));
            let concert_count = artist.map_or(0, |artist| {
                artist
                    .concerts
                    .iter()
                    .filter(|concert| concert.is_active(now_ms))
                    .count()
            });
            WatchlistEntry {
                id: *id,
                artist,
                display_name: display_artist_name(*id, name),
                concert_count,
            }
        })
        .collect();
    ordered.sort_by(|a, b| {
        (Reverse(a.concert_count), &a.display_name)
            .cmp(&(Reverse(b.concert_count), &b.display_name))
    });
    ordered
}

fn artist_name<'a>(
    artist: Option<&'a Artist>,
    profile: Option<&'a ArtistProfile>,
) -> Option<&'a str> {
    profile
        .map(|profile| profile.name.as_str())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            artist
                .and_then(|artist| artist.name.as_deref())
                .filter(|name| !name.trim().is_empty())
        })
}

fn display_artist_name(id: u64, name: Option<&str>) -> Cow<'_, str> {
    name.map_or_else(|| Cow::Owned(format!("艺人 {id}")), Cow::Borrowed)
}

fn write_crawl(txn: &redb::WriteTransaction, plan: &CrawlPlan) -> Result<()> {
    let (key, data) = match plan {
        CrawlPlan::Daily(plan) => ("daily", encode(plan)?),
        CrawlPlan::Manual(batch) => ("manual", encode(batch)?),
    };
    txn.open_table(PLAN)?.insert(key, data.as_slice())?;
    Ok(())
}

fn read_artist_crawls(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
) -> Result<ArtistCrawls> {
    table
        .get(ARTIST_CRAWLS_KEY)?
        .map(|value| decode(value.value()))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn save_concert_metadata(
    txn: &redb::WriteTransaction,
    artist_id: u64,
    listings: &[Listing],
    now: i64,
) -> Result<()> {
    let mut covers = txn.open_table(COVERS)?;
    let mut venues = txn.open_table(VENUES)?;
    for listing in listings {
        let id = listing.concert.id;
        if let Some(source) = listing.cover.as_deref().filter(|url| !url.is_empty()) {
            covers.insert(id, Some(source))?;
        } else if covers.get(id)?.is_none() {
            covers.insert(id, None::<&str>)?;
        }
        if listing.location.is_some() || venues.get(id)?.is_none() {
            venues.insert(id, encode(&listing.location)?.as_slice())?;
        }
    }
    txn.open_table(IMAGE_CHECKS)?
        .insert(ImageKind::Cover.key(artist_id), now)?;
    txn.open_table(VENUE_CHECKS)?.insert(artist_id, now)?;
    Ok(())
}

fn image_task(
    table: &impl ReadableTable<(u8, u64), &'static [u8]>,
    kind: ImageKind,
    id: u64,
    source: String,
) -> Result<ImageTask> {
    let cached = table
        .get(kind.key(id))?
        .map(|value| decode(value.value()))
        .transpose()?;
    Ok(ImageTask {
        kind,
        id,
        source,
        cached,
    })
}

fn read_artist_profile(
    table: &impl ReadableTable<u64, &'static [u8]>,
    id: u64,
) -> Result<Option<ArtistProfile>> {
    table
        .get(id)?
        .map(|value| decode(value.value()))
        .transpose()
}

fn artist_avatar_task(
    profiles: &impl ReadableTable<u64, &'static [u8]>,
    images: &impl ReadableTable<(u8, u64), &'static [u8]>,
    id: u64,
) -> Result<Option<ImageTask>> {
    read_artist_profile(profiles, id)?
        .and_then(|profile| profile.avatar)
        .filter(|url| !url.is_empty())
        .map(|source| image_task(images, ImageKind::Artist, id, source))
        .transpose()
}

fn read_settings(table: &impl ReadableTable<&'static str, &'static [u8]>) -> Result<Settings> {
    decode(
        table
            .get(RUNTIME_KEY)?
            .context("数据库缺少运行设置")?
            .value(),
    )
}

fn read_request_pacing(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
) -> Result<RequestPacing> {
    Ok(table
        .get(REQUEST_PACING_KEY)?
        .map(|value| decode(value.value()))
        .transpose()?
        .unwrap_or_default())
}

fn watched_ids(table: &impl ReadableTable<u64, u64>) -> Result<Vec<u64>> {
    let mut entries = Vec::new();
    for entry in table.iter()? {
        let (id, order) = entry?;
        entries.push((order.value(), id.value()));
    }
    entries.sort_unstable();
    Ok(entries.into_iter().map(|(_, id)| id).collect())
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    postcard::to_allocvec(value).context("编码数据库记录失败")
}

fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    postcard::from_bytes(data).context("读取数据库记录失败")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_and_image_commits_publish_dashboard_changes() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let store = Store::open(&folder.path().join("djcat.redb"), &[], Settings::default())?;
        let mut updates = store.dashboard_updates();
        assert!(store.add_artist(3)?);
        assert!(updates.has_changed()?);
        let added = *updates.borrow_and_update();
        assert_eq!(added.state, added.content);

        store.record_profile(
            3,
            Some(&ArtistProfile {
                name: "Zeta".into(),
                avatar: None,
            }),
            1_000,
        )?;
        assert!(updates.has_changed()?);
        let named = *updates.borrow_and_update();
        assert!(named.state > added.state);
        assert_eq!(named.content, added.content);
        assert_eq!(store.status(1_000)?.profiles[&3].name, "Zeta");

        store.save_image(
            ImageKind::Artist,
            3,
            &CachedImage {
                file: "artist.png".into(),
                source: "test".into(),
                cached_ms: 1_000,
            },
        )?;
        assert!(updates.has_changed()?);
        let pictured = *updates.borrow_and_update();
        assert!(pictured.state > named.state);
        assert_eq!(pictured.content, added.content);
        assert_eq!(store.status(1_000)?.avatars[&3], "artist.png");

        store.finish_request(2_000)?;
        assert!(!updates.has_changed()?);
        Ok(())
    }

    #[test]
    fn keeps_last_success_and_deduplicates_outbox_after_reopen() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("djcat.redb");
        let id = 747030;
        let concert = Concert {
            id: 1234,
            title: "演出 A".into(),
            start_ms: 2_000,
            end_ms: Some(3_000),
            address: Some("场馆 A".into()),
            url: "https://music.163.com/show/m/detail/1234".into(),
            art_name: Some("艺人 A".into()),
        };
        let plan = CrawlPlan::Daily(Plan {
            day: 1,
            schedule_key: "test".into(),
            run_at_ms: 1_000,
            batch: CrawlBatch {
                artist_ids: vec![id],
                cursor: 1,
                started: true,
            },
        });
        {
            let store = Store::open(&file, &[id], Settings::default())?;
            assert!(Store::open(&file, &[], Settings::default()).is_err());
            store.finish_request(62_000)?;
            store.record_attempt(
                id,
                Some(Ok(vec![Listing {
                    concert: concert.clone(),
                    cover: None,
                    location: Some(VenueLocation {
                        lat: 32.04,
                        lon: 118.80,
                    }),
                }])),
                1_000,
                CrawlAttempt::Batch(&plan),
            )?;
            let mut notice = store.next_notification(1_000)?.context("missing notice")?;
            notice.sent_ms = Some(1_001);
            store.update_notification(&notice)?;
            assert!(store.begin_request(id, RequestKind::Crawl)?);
        }
        let store = Store::open(&file, &[], Settings::default())?;
        assert_eq!(store.plan()?.context("missing plan")?.batch.cursor, 1);
        assert_eq!(store.next_request_ms()?, 62_000);
        assert!(store.request_in_flight()?);
        assert!(store.status(1_000)?.request_artist.is_none());
        store.record_attempt(
            id,
            Some(Err(anyhow::anyhow!("timeout"))),
            1_100,
            CrawlAttempt::Batch(&plan),
        )?;
        let mut snapshot = store.status(1_100)?;
        assert_eq!(
            snapshot.locations[&concert.id],
            Some(VenueLocation {
                lat: 32.04,
                lon: 118.80
            })
        );
        let artist = snapshot
            .artists
            .pop()
            .and_then(|(_, artist)| artist)
            .context("missing artist")?;
        assert_eq!(artist.last_success_ms, Some(1_000));
        assert_eq!(artist.concerts[0].id, concert.id);
        assert_eq!(artist.error.as_deref(), Some("timeout"));
        assert_eq!(snapshot.last_sent_ms, Some(1_001));

        store.record_attempt(
            id,
            Some(Ok(vec![Listing {
                concert,
                cover: None,
                location: None,
            }])),
            1_200,
            CrawlAttempt::Batch(&plan),
        )?;
        assert!(store.next_notification(1_200)?.is_none());
        store.record_attempt(id, Some(Ok(Vec::new())), 1_300, CrawlAttempt::Batch(&plan))?;
        let mut snapshot = store.status(1_300)?;
        let artist = snapshot
            .artists
            .pop()
            .and_then(|(_, artist)| artist)
            .context("missing artist")?;
        assert!(artist.concerts.is_empty());
        assert!(artist.error.is_none());
        Ok(())
    }

    #[test]
    fn manual_crawl_resumes_without_changing_the_daily_plan() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("djcat.redb");
        let settings = Settings::default();
        let legacy_daily = encode(&(1_i32, "daily", 2_000_i64, vec![3_u64], 0_usize, false))?;
        let daily: Plan = decode(&legacy_daily)?;
        assert_eq!(encode(&daily)?, legacy_daily);

        {
            let store = Store::open(&file, &[], settings)?;
            store.save_plan(&daily)?;
            assert!(matches!(
                store.queue_manual_crawl(1_000)?,
                ManualCrawlRequest::EmptyWatchlist
            ));
            store.add_artist(3)?;
            store.add_artist(4)?;
            assert!(matches!(
                store.queue_manual_crawl(1_000)?,
                ManualCrawlRequest::Queued
            ));
            assert!(matches!(
                store.queue_manual_crawl(1_000)?,
                ManualCrawlRequest::AlreadyQueued
            ));
            let mut batch = store.manual_crawl()?.context("missing manual crawl")?;
            assert_eq!(batch.artist_ids, [3, 4]);
            batch.started = true;
            batch.cursor = 1;
            store.record_attempt(
                3,
                Some(Ok(Vec::new())),
                1_000,
                CrawlAttempt::Batch(&CrawlPlan::Manual(batch)),
            )?;
        }

        let store = Store::open(&file, &[], settings)?;
        let mut batch = store.manual_crawl()?.context("missing manual crawl")?;
        assert!(batch.started && batch.pending());
        assert_eq!(batch.cursor, 1);
        batch.cursor = 2;
        store.record_attempt(
            4,
            Some(Ok(Vec::new())),
            1_100,
            CrawlAttempt::Batch(&CrawlPlan::Manual(batch)),
        )?;
        assert!(
            !store
                .manual_crawl()?
                .context("missing manual crawl")?
                .pending()
        );
        assert_eq!(
            encode(&store.plan()?.context("missing daily plan")?)?,
            legacy_daily
        );
        assert_eq!(store.settings()?, settings);
        assert!(matches!(
            store.queue_manual_crawl(1_100)?,
            ManualCrawlRequest::Queued
        ));
        Ok(())
    }

    #[test]
    fn batch_add_skips_existing_ids_and_publishes_once() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let store = Store::open(&folder.path().join("djcat.redb"), &[1], Settings::default())?;
        let ids =
            [1, 9_007_199_254_740_993, u64::MAX, u64::MAX].map(|id| NonZeroU64::new(id).unwrap());
        let before = store.dashboard_revision();

        assert_eq!(store.add_artists(&ids)?, 2);
        let snapshot = store.db.begin_read()?;
        assert_eq!(
            watched_ids(&snapshot.open_table(WATCHLIST)?)?,
            [1, 9_007_199_254_740_993, u64::MAX],
        );
        assert_eq!(store.add_artists(&ids)?, 0);
        let after = store.dashboard_revision();
        assert_eq!(after.state, before.state + 1);
        assert_eq!(after.content, before.content + 1);
        Ok(())
    }

    #[test]
    fn imports_once_and_keeps_empty_watchlist_after_reopen() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("djcat.redb");
        let seed = Settings {
            wechat_enabled: true,
            ..Settings::default()
        };
        let changed = Schedule {
            timezone: chrono_tz::UTC,
            start_jitter_minutes: 4,
            ..seed.schedule
        };
        {
            let store = Store::open(&file, &[747030, 6452, 747030], seed)?;
            assert_eq!(store.watchlist(0)?, [6452, 747030]);
            assert_eq!(store.settings()?, seed);
            assert!(!store.add_artist(6452)?);
            assert!(store.add_artist(19)?);
            assert_eq!(store.watchlist(0)?, [19, 6452, 747030]);
            for id in [747030, 6452, 19] {
                assert!(store.remove_artist(id)?);
                assert!(!store.begin_request(id, RequestKind::Crawl)?);
            }
            store.update_schedule(changed, None)?;
            store.set_wechat_enabled(false)?;
        }
        let store = Store::open(&file, &[747030, 6452], seed)?;
        assert!(store.watchlist(0)?.is_empty());
        assert!(store.status(0)?.artists.is_empty());
        assert_eq!(
            store.settings()?,
            Settings {
                schedule: changed,
                wechat_enabled: false
            }
        );
        Ok(())
    }
}
