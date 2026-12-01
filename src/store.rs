use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    concerts::{ArtistProfile, Concert, Listing},
    config::Schedule,
};

const PLAN: TableDefinition<&str, &[u8]> = TableDefinition::new("plan");
const PACING: TableDefinition<&str, i64> = TableDefinition::new("pacing");
const ARTISTS: TableDefinition<u64, &[u8]> = TableDefinition::new("artists");
const NOTIFICATIONS: TableDefinition<(u64, u64), &[u8]> = TableDefinition::new("notifications");
const PENDING: TableDefinition<(u64, u64), ()> = TableDefinition::new("pending_notifications");
const SETTINGS: TableDefinition<&str, &[u8]> = TableDefinition::new("settings");
const WATCHLIST: TableDefinition<u64, u64> = TableDefinition::new("watchlist");
const RUNTIME_KEY: &str = "runtime";
const PROFILES: TableDefinition<u64, &[u8]> = TableDefinition::new("artist_profiles");
const COVERS: TableDefinition<u64, Option<&str>> = TableDefinition::new("concert_covers");
const IMAGE_CHECKS: TableDefinition<(u8, u64), i64> = TableDefinition::new("image_source_checks");
const IMAGES: TableDefinition<(u8, u64), &[u8]> = TableDefinition::new("cached_images");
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
    pub artist_ids: Vec<u64>,
    pub cursor: usize,
    pub started: bool,
}

#[derive(Default, Debug, Deserialize, Serialize)]
pub struct Artist {
    pub name: Option<String>,
    pub last_attempt_ms: i64,
    pub last_success_ms: Option<i64>,
    pub error: Option<String>,
    pub concerts: Vec<Concert>,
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
    pub plan: Option<Plan>,
    pub artists: Vec<(u64, Option<Artist>)>,
    pub profiles: HashMap<u64, ArtistProfile>,
    pub avatars: HashMap<u64, String>,
    pub covers: HashMap<u64, String>,
    pub pending: usize,
    pub failed: usize,
    pub last_sent_ms: Option<i64>,
}

pub struct Store {
    db: Database,
    _instance_lock: fs::File,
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
        txn.open_table(PACING)?;
        txn.open_table(ARTISTS)?;
        txn.open_table(NOTIFICATIONS)?;
        txn.open_table(PENDING)?;
        txn.open_table(PROFILES)?;
        txn.open_table(COVERS)?;
        txn.open_table(IMAGE_CHECKS)?;
        txn.open_table(IMAGES)?;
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
        })
    }

    pub fn settings(&self) -> Result<Settings> {
        let txn = self.db.begin_read()?;
        read_settings(&txn.open_table(SETTINGS)?)
    }

    pub fn update_schedule(&self, schedule: Schedule) -> Result<()> {
        schedule.validate()?;
        self.update_settings(|settings| settings.schedule = schedule)
    }

    pub fn set_wechat_enabled(&self, enabled: bool) -> Result<()> {
        self.update_settings(|settings| settings.wechat_enabled = enabled)
    }

    fn update_settings(&self, update: impl FnOnce(&mut Settings)) -> Result<()> {
        let txn = self.db.begin_write()?;
        {
            let mut table = txn.open_table(SETTINGS)?;
            let mut settings = read_settings(&table)?;
            update(&mut settings);
            table.insert(RUNTIME_KEY, encode(&settings)?.as_slice())?;
        }
        txn.commit()?;
        Ok(())
    }

    pub fn watchlist(&self) -> Result<Vec<u64>> {
        let txn = self.db.begin_read()?;
        watched_ids(&txn.open_table(WATCHLIST)?)
    }

    pub fn is_watched(&self, id: u64) -> Result<bool> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(WATCHLIST)?;
        Ok(table.get(id)?.is_some())
    }

    pub fn add_artist(&self, id: u64) -> Result<bool> {
        ensure!(id > 0, "艺人 ID 必须是正整数");
        let txn = self.db.begin_write()?;
        {
            let mut table = txn.open_table(WATCHLIST)?;
            if table.get(id)?.is_some() {
                return Ok(false);
            }
            let mut next = 0;
            for entry in table.iter()? {
                let (_, order) = entry?;
                next = next.max(order.value().checked_add(1).context("监控列表排序溢出")?);
            }
            table.insert(id, next)?;
        }
        txn.commit()?;
        Ok(true)
    }

    pub fn remove_artist(&self, id: u64) -> Result<bool> {
        let txn = self.db.begin_write()?;
        let removed = txn.open_table(WATCHLIST)?.remove(id)?.is_some();
        txn.commit()?;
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

    pub fn begin_request(&self, artist_id: u64) -> Result<bool> {
        let txn = self.db.begin_write()?;
        if txn.open_table(WATCHLIST)?.get(artist_id)?.is_none() {
            return Ok(false);
        }
        txn.open_table(PACING)?.insert("in_flight", 1)?;
        txn.commit()?;
        Ok(true)
    }

    pub fn finish_request(&self, next_request_ms: i64) -> Result<()> {
        let txn = self.db.begin_write()?;
        {
            let mut pacing = txn.open_table(PACING)?;
            pacing.remove("in_flight")?;
            pacing.insert("next_request_ms", next_request_ms)?;
        }
        txn.commit()?;
        Ok(())
    }

    pub fn record_attempt(
        &self,
        artist_id: u64,
        result: Result<Vec<Listing>>,
        now_ms: i64,
        plan: &Plan,
    ) -> Result<()> {
        let txn = self.db.begin_write()?;
        if txn.open_table(WATCHLIST)?.get(artist_id)?.is_some() {
            let mut artists = txn.open_table(ARTISTS)?;
            let mut artist: Artist = artists
                .get(artist_id)?
                .map(|value| decode(value.value()))
                .transpose()?
                .unwrap_or_default();
            artist.last_attempt_ms = now_ms;
            match result {
                Ok(listings) => {
                    save_covers(&mut txn.open_table(COVERS)?, &listings)?;
                    txn.open_table(IMAGE_CHECKS)?
                        .insert(ImageKind::Cover.key(artist_id), now_ms)?;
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
        txn.open_table(PLAN)?
            .insert("daily", encode(plan)?.as_slice())?;
        txn.commit()?;
        Ok(())
    }

    pub fn next_image_source_lookup(&self, now: i64) -> Result<Option<(ImageKind, u64)>> {
        let txn = self.db.begin_read()?;
        let ids = watched_ids(&txn.open_table(WATCHLIST)?)?;
        let profiles = txn.open_table(PROFILES)?;
        let artists = txn.open_table(ARTISTS)?;
        let covers = txn.open_table(COVERS)?;
        let checks = txn.open_table(IMAGE_CHECKS)?;
        for id in ids {
            // Older snapshots contain the show ID but did not persist the cover URL.
            let cover_checked = checks
                .get(ImageKind::Cover.key(id))?
                .map(|value| value.value());
            if cover_checked.is_none_or(|last| now.saturating_sub(last) >= DAY_MS)
                && let Some(value) = artists.get(id)?
            {
                let artist: Artist = decode(value.value())?;
                for concert in artist
                    .concerts
                    .iter()
                    .filter(|concert| concert.is_active(now))
                {
                    if covers.get(concert.id)?.is_none() {
                        return Ok(Some((ImageKind::Cover, id)));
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
                return Ok(Some((ImageKind::Artist, id)));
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
        Ok(())
    }

    pub fn record_cover_lookup(&self, id: u64, listings: &[Listing], now: i64) -> Result<()> {
        let txn = self.db.begin_write()?;
        save_covers(&mut txn.open_table(COVERS)?, listings)?;
        txn.open_table(IMAGE_CHECKS)?
            .insert(ImageKind::Cover.key(id), now)?;
        txn.commit()?;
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
            if let Some(value) = profiles.get(id)? {
                let profile: ArtistProfile = decode(value.value())?;
                if let Some(source) = profile.avatar.filter(|url| !url.is_empty()) {
                    jobs.push(image_task(&images, ImageKind::Artist, id, source)?);
                }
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
        let watchlist = txn.open_table(WATCHLIST)?;
        let ids = watched_ids(&watchlist)?;
        let plans = txn.open_table(PLAN)?;
        let artists = txn.open_table(ARTISTS)?;
        let notifications = txn.open_table(NOTIFICATIONS)?;
        let pending_table = txn.open_table(PENDING)?;
        let timing = txn.open_table(PACING)?;
        let profile_table = txn.open_table(PROFILES)?;
        let images = txn.open_table(IMAGES)?;
        let mut profiles = HashMap::new();
        let mut avatars = HashMap::new();
        let mut covers = HashMap::new();
        let mut snapshots = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(value) = profile_table.get(id)? {
                profiles.insert(id, decode(value.value())?);
            }
            if let Some(value) = images.get(ImageKind::Artist.key(id))? {
                let image: CachedImage = decode(value.value())?;
                avatars.insert(id, image.file);
            }
            let artist: Option<Artist> = artists
                .get(id)?
                .map(|value| decode(value.value()))
                .transpose()?;
            if let Some(artist) = &artist {
                for concert in artist
                    .concerts
                    .iter()
                    .filter(|concert| concert.is_active(now_ms))
                {
                    if let Some(value) = images.get(ImageKind::Cover.key(concert.id))? {
                        let image: CachedImage = decode(value.value())?;
                        covers.insert(concert.id, image.file);
                    }
                }
            }
            snapshots.push((id, artist));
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
            settings: read_settings(&txn.open_table(SETTINGS)?)?,
            plan: plans
                .get("daily")?
                .map(|value| decode(value.value()))
                .transpose()?,
            artists: snapshots,
            profiles,
            avatars,
            covers,
            pending,
            failed,
            last_sent_ms: timing.get("last_sent_ms")?.map(|value| value.value()),
        })
    }
}

fn save_covers(
    table: &mut redb::Table<'_, u64, Option<&'static str>>,
    listings: &[Listing],
) -> Result<()> {
    for listing in listings {
        if let Some(source) = listing.cover.as_deref().filter(|url| !url.is_empty()) {
            table.insert(listing.concert.id, Some(source))?;
        } else if table.get(listing.concert.id)?.is_none() {
            table.insert(listing.concert.id, None::<&str>)?;
        }
    }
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

fn read_settings(table: &impl ReadableTable<&'static str, &'static [u8]>) -> Result<Settings> {
    decode(
        table
            .get(RUNTIME_KEY)?
            .context("数据库缺少运行设置")?
            .value(),
    )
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
        let plan = Plan {
            day: 1,
            schedule_key: "test".into(),
            run_at_ms: 1_000,
            artist_ids: vec![id],
            cursor: 1,
            started: true,
        };
        {
            let store = Store::open(&file, &[id], Settings::default())?;
            assert!(Store::open(&file, &[], Settings::default()).is_err());
            store.finish_request(62_000)?;
            store.record_attempt(
                id,
                Ok(vec![Listing {
                    concert: concert.clone(),
                    cover: None,
                }]),
                1_000,
                &plan,
            )?;
            let mut notice = store.next_notification(1_000)?.context("missing notice")?;
            notice.sent_ms = Some(1_001);
            store.update_notification(&notice)?;
            assert!(store.begin_request(id)?);
        }
        let store = Store::open(&file, &[], Settings::default())?;
        assert_eq!(store.plan()?.context("missing plan")?.cursor, 1);
        assert_eq!(store.next_request_ms()?, 62_000);
        assert!(store.request_in_flight()?);
        store.record_attempt(id, Err(anyhow::anyhow!("timeout")), 1_100, &plan)?;
        let mut snapshot = store.status(1_100)?;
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
            Ok(vec![Listing {
                concert,
                cover: None,
            }]),
            1_200,
            &plan,
        )?;
        assert!(store.next_notification(1_200)?.is_none());
        store.record_attempt(id, Ok(Vec::new()), 1_300, &plan)?;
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
            assert_eq!(store.watchlist()?, [747030, 6452]);
            assert_eq!(store.settings()?, seed);
            assert!(!store.add_artist(6452)?);
            assert!(store.add_artist(19)?);
            assert_eq!(store.watchlist()?, [747030, 6452, 19]);
            for id in [747030, 6452, 19] {
                assert!(store.remove_artist(id)?);
                assert!(!store.begin_request(id)?);
            }
            store.update_schedule(changed)?;
            store.set_wechat_enabled(false)?;
        }
        let store = Store::open(&file, &[747030, 6452], seed)?;
        assert!(store.watchlist()?.is_empty());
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
