mod dashboard;
mod frontend;

use std::{fs, num::NonZeroU64, path::PathBuf, sync::Arc, thread::Thread, time::Duration};

use axum::{
    Form, Router,
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, Uri, header, uri::Authority},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    concerts::Client,
    config::{RequestPacing, Schedule, parse_daily_start},
    images::content_type,
    scheduler::now_ms,
    store::{ArtistCrawlRequest, DashboardRevision, ImageKind, ManualCrawlRequest, Store},
};

#[derive(Clone)]
struct App {
    store: Arc<Store>,
    search_client: Arc<Client>,
    image_directory: Arc<PathBuf>,
    scheduler: Thread,
    notifier: Option<Thread>,
    gateway_error: Option<String>,
    map_key: Option<Arc<str>>,
    csrf: Arc<str>,
}

pub fn router(
    store: Arc<Store>,
    image_directory: Arc<PathBuf>,
    scheduler: Thread,
    notifier: Option<Thread>,
    gateway_error: Option<String>,
    map_key: Option<String>,
) -> Router {
    Router::new()
        .route("/", get(frontend::index))
        .route("/assets/{file}", get(frontend::asset))
        .route("/api/dashboard", get(dashboard_state))
        .route("/media-status", get(media_status))
        .route("/images/{kind}/{id}/{file}", get(image))
        .route("/artists", post(add_artist))
        .route("/artists/batch", post(add_artists))
        .route("/artists/search", post(search_artists))
        .route("/artists/{id}/crawl", post(run_artist_crawl))
        .route("/artists/{id}/remove", post(remove_artist))
        .route("/settings/schedule", post(update_schedule))
        .route("/settings/schedule/run", post(run_manual_crawl))
        .route("/settings/wechat", post(update_wechat))
        .with_state(App {
            store,
            search_client: Arc::new(Client::new()),
            image_directory,
            scheduler,
            notifier,
            gateway_error,
            map_key: map_key.map(Into::into),
            csrf: format!("{:032x}", rand::random::<u128>()).into(),
        })
}

fn request_host(headers: &HeaderMap) -> Option<&str> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    host.parse::<Authority>().ok()?;
    host.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b".-_:[]".contains(&byte))
        .then_some(host)
}

async fn media_status(
    State(app): State<App>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Uri>().ok());
    let same_origin = request_host(&headers)
        .zip(origin.as_ref())
        .is_some_and(|(host, origin)| {
            matches!(origin.scheme_str(), Some("http" | "https"))
                && origin
                    .authority()
                    .is_some_and(|authority| authority.as_str().eq_ignore_ascii_case(host))
                && origin.path() == "/"
                && origin.query().is_none()
        });
    if !same_origin {
        return StatusCode::FORBIDDEN.into_response();
    }
    upgrade
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| async move {
            let _ = stream_media_status(app, socket).await;
        })
}

async fn stream_media_status(app: App, mut socket: WebSocket) -> anyhow::Result<()> {
    let mut updates = app.store.dashboard_updates();
    let mut revision = *updates.borrow_and_update();
    let (mut state, content) = read_media_status(&app, revision, true).await?;
    let mut content = content.expect("initial media status includes content");
    let mut initial = state.clone();
    initial["content"] = content.clone();
    let mut sent_revision = revision.state;
    let frame = snapshot_frame(&app, revision, initial);
    send_socket_message(&mut socket, Message::Text(frame.to_string().into())).await?;
    let interval = Duration::from_secs(25);
    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    let mut waiting_for_pong = false;
    loop {
        tokio::select! {
            changed = updates.changed() => {
                changed?;
                let latest = *updates.borrow_and_update();
                let (next, next_content) = read_media_status(&app, latest, revision.content != latest.content).await?;
                let mut changes = media_changes(&state, &next);
                if let Some(next_content) = next_content {
                    let content_changes = media_changes(&content, &next_content);
                    if !content_changes.is_empty() {
                        changes.insert("content".into(), Value::Object(content_changes));
                    }
                    content = next_content;
                }
                if !changes.is_empty() {
                    let frame = json!({ "type": "delta", "base": sent_revision, "revision": latest.state, "changes": changes });
                    send_socket_message(&mut socket, Message::Text(frame.to_string().into())).await?;
                    sent_revision = latest.state;
                }
                state = next;
                revision = latest;
            }
            _ = heartbeat.tick() => {
                if waiting_for_pong { return Ok(()); }
                send_socket_message(&mut socket, Message::Ping(Default::default())).await?;
                waiting_for_pong = true;
            }
            received = socket.recv() => match received {
                Some(Ok(Message::Pong(_))) => waiting_for_pong = false,
                Some(Ok(Message::Ping(_))) => {},
                _ => return Ok(()),
            },
        }
    }
}

async fn read_media_status(
    app: &App,
    revision: DashboardRevision,
    include_content: bool,
) -> anyhow::Result<(Value, Option<Value>)> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let now = now_ms();
        let snapshot = app.store.status(now)?;
        let (manual_active, manual_label) = dashboard::manual_crawl_status(&snapshot);
        let watchlist = dashboard::ordered_watchlist(&snapshot, now);
        let (artist_names, watchlist_order) = dashboard::artist_names_and_order(&watchlist);
        // False marks a known missing location. Null is reserved for deleting a key in a delta.
        let locations: Map<_, _> = snapshot
            .locations
            .iter()
            .map(|(id, point)| {
                (
                    id.to_string(),
                    point.map_or(Value::Bool(false), |point| json!(point)),
                )
            })
            .collect();
        let content =
            include_content.then(|| json!(dashboard::dashboard_content(&snapshot, &watchlist, now)));
        let state = json!({
            "content_revision": revision.content,
            "artists": snapshot.avatars,
            "artist_names": artist_names,
            "watchlist_order": watchlist_order,
            "crawl_indicators": dashboard::crawl_indicators(&snapshot),
            "covers": snapshot.covers,
            "locations": locations,
            "plan": dashboard::next_run_label(&snapshot, now),
            "map_key": app.map_key.as_deref().unwrap_or_default(),
            "schedule": {
                "daily_start": snapshot.settings.schedule.daily_start.format("%H:%M:%S").to_string(),
                "timezone": snapshot.settings.schedule.timezone,
                "start_jitter_minutes": snapshot.settings.schedule.start_jitter_minutes,
                "request_min_seconds": snapshot.request_pacing.min_seconds,
                "request_jitter_seconds": snapshot.request_pacing.jitter_seconds,
            },
            "manual": { "active": manual_active, "label": manual_label },
            "wechat": dashboard::wechat_state(&snapshot, app.gateway_error.as_deref()),
        });
        Ok((state, content))
    })
    .await?
}

fn media_changes(previous: &Value, next: &Value) -> Map<String, Value> {
    let previous = previous.as_object().expect("dashboard state is an object");
    let next = next.as_object().expect("dashboard state is an object");
    let mut changes = Map::new();
    for (key, value) in next {
        let before = previous.get(key);
        if before == Some(value) {
            continue;
        }
        let change = match before {
            Some(before) if before.is_object() && value.is_object() => {
                Value::Object(media_changes(before, value))
            }
            _ => value.clone(),
        };
        changes.insert(key.clone(), change);
    }
    for key in previous.keys().filter(|key| !next.contains_key(*key)) {
        changes.insert(key.clone(), Value::Null);
    }
    changes
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn media_delta_only_contains_changed_and_removed_entries() {
        let before = json!({
            "artist_names": { "1": "Alpha", "2": "Beta" },
            "locations": { "10": { "lat": 30.0, "lon": 110.0 } },
            "content": { "artist_tiles": {
                "1": { "concert_count": 0 },
                "2": { "concert_count": 1, "description": "等待首次抓取" },
                "3": { "concert_count": 2 },
            } },
        });
        let after = json!({
            "artist_names": { "1": "Alpha", "2": "Beta" },
            "locations": { "10": false },
            "content": { "artist_tiles": {
                "1": { "concert_count": 0 },
                "2": { "concert_count": 2, "description": "等待首次抓取" },
            } },
        });
        assert_eq!(
            Value::Object(media_changes(&before, &after)),
            json!({
                "locations": { "10": false },
                "content": { "artist_tiles": { "2": { "concert_count": 2 }, "3": null } },
            })
        );
        assert!(media_changes(&after, &after).is_empty());
    }
}

async fn send_socket_message(socket: &mut WebSocket, message: Message) -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(10), socket.send(message)).await??;
    Ok(())
}

fn snapshot_frame(app: &App, revision: DashboardRevision, state: Value) -> Value {
    json!({ "type": "snapshot", "csrf": &*app.csrf, "revision": revision.state, "state": state })
}

fn json_response(value: Value) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        value.to_string(),
    )
        .into_response()
}

async fn dashboard_state(State(app): State<App>) -> Response {
    let revision = app.store.dashboard_revision();
    match read_media_status(&app, revision, true).await {
        Ok((mut state, content)) => {
            state["content"] = content.expect("dashboard snapshot includes content");
            json_response(snapshot_frame(&app, revision, state))
        }
        Err(error) => {
            eprintln!("读取状态页失败：{error:#}");
            (StatusCode::INTERNAL_SERVER_ERROR, "暂时无法读取抓取状态").into_response()
        }
    }
}

async fn image(
    State(app): State<App>,
    Path((kind, id, file)): Path<(String, u64, String)>,
) -> Response {
    let (Some(kind), Some(content_type)) = (ImageKind::parse(&kind), content_type(&file)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cached = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let Some(cached) = app.store.image(kind, id)? else {
            return Ok(None);
        };
        if cached.file != file {
            return Ok(None);
        }
        match fs::read(app.image_directory.join(cached.file)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    })
    .await;
    match cached {
        Ok(Ok(Some(bytes))) => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct ArtistForm {
    csrf: String,
    id: String,
}

#[derive(Deserialize)]
struct ArtistBatchForm {
    csrf: String,
    ids: String,
}

#[derive(Deserialize)]
struct ArtistSearchForm {
    csrf: String,
    keyword: String,
}

#[derive(Deserialize)]
struct CsrfForm {
    csrf: String,
}

#[derive(Deserialize)]
struct ScheduleForm {
    csrf: String,
    daily_start: String,
    timezone: String,
    start_jitter_minutes: String,
    request_min_seconds: Option<String>,
    request_jitter_seconds: Option<String>,
}

#[derive(Deserialize)]
struct WechatForm {
    csrf: String,
    enabled: bool,
}

async fn search_artists(State(app): State<App>, Form(form): Form<ArtistSearchForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let keyword = form.keyword.trim();
    if keyword.is_empty() || keyword.chars().count() > 80 {
        return (StatusCode::BAD_REQUEST, "请输入 1 至 80 字的艺人名称").into_response();
    }
    let error = match tokio::task::spawn_blocking(move || {
        app.search_client.search_artists(form.keyword.trim())
    })
    .await
    {
        Ok(Ok(artists)) => {
            let results: Vec<_> = artists
                .into_iter()
                .map(|artist| {
                    json!({
                        "id": artist.id.to_string(),
                        "name": artist.name,
                        "translated_name": artist.translated_name,
                    })
                })
                .collect();
            return json_response(json!(results));
        }
        Ok(Err(error)) => error,
        Err(error) => error.into(),
    };
    eprintln!("搜索艺人失败：{error:#}");
    (StatusCode::BAD_GATEWAY, "暂时无法搜索网易云艺人").into_response()
}

async fn add_artist(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<ArtistForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let Ok(id) = form.id.trim().parse::<NonZeroU64>() else {
        return form_outcome(&headers, "/?notice=artist-invalid#watchlist");
    };
    let worker = app.scheduler.clone();
    save(&app, &headers, move |store| {
        Ok(if store.add_artist(id.get())? {
            worker.unpark();
            "/?notice=artist-added#watchlist"
        } else {
            "/?notice=artist-exists#watchlist"
        })
    })
    .await
}

async fn add_artists(State(app): State<App>, Form(form): Form<ArtistBatchForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let Ok(ids) = serde_json::from_str::<Vec<NonZeroU64>>(&form.ids) else {
        return json_response(json!({ "notice": "artists-invalid" }));
    };
    if ids.is_empty() {
        return json_response(json!({ "notice": "artists-invalid" }));
    }
    let worker = app.scheduler.clone();
    match save_result(&app, move |store| {
        let added = store.add_artists(&ids)?;
        if added > 0 {
            worker.unpark();
        }
        Ok((added, ids.len() - added))
    })
    .await
    {
        Ok((added, skipped)) => json_response(json!({
            "notice": if added > 0 { "artists-added" } else { "artists-exist" },
            "added": added,
            "skipped": skipped,
        })),
        Err(response) => response,
    }
}

async fn remove_artist(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(form): Form<CsrfForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    save(&app, &headers, move |store| {
        Ok(if store.remove_artist(id)? {
            "/?notice=artist-removed#watchlist"
        } else {
            "/?notice=artist-missing#watchlist"
        })
    })
    .await
}

async fn run_artist_crawl(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Form(form): Form<CsrfForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let worker = app.scheduler.clone();
    save(&app, &headers, move |store| {
        Ok(match store.queue_artist_crawl(id)? {
            ArtistCrawlRequest::Queued => {
                worker.unpark();
                "/?notice=artist-crawl-queued#watchlist"
            }
            ArtistCrawlRequest::AlreadyQueued => "/?notice=artist-crawl-busy#watchlist",
            ArtistCrawlRequest::NotWatched => "/?notice=artist-missing#watchlist",
        })
    })
    .await
}

async fn update_schedule(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<ScheduleForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let Ok(daily_start) = parse_daily_start(form.daily_start.trim()) else {
        return form_outcome(&headers, "/?notice=schedule-time-invalid#settings");
    };
    let Ok(timezone) = form.timezone.trim().parse() else {
        return form_outcome(&headers, "/?notice=schedule-timezone-invalid#settings");
    };
    let Ok(start_jitter_minutes) = form.start_jitter_minutes.trim().parse() else {
        return form_outcome(&headers, "/?notice=schedule-window-invalid#settings");
    };
    let schedule = Schedule {
        daily_start,
        timezone,
        start_jitter_minutes,
    };
    if schedule.validate().is_err() {
        return form_outcome(&headers, "/?notice=schedule-window-invalid#settings");
    }
    let pacing = match (form.request_min_seconds, form.request_jitter_seconds) {
        (None, None) => None,
        (min, jitter) => {
            let parse_seconds = |input: Option<String>| -> Option<u32> {
                let seconds: i64 = input?.trim().parse().ok()?;
                seconds.max(0).try_into().ok()
            };
            let Some(min_seconds) = parse_seconds(min) else {
                return form_outcome(&headers, "/?notice=schedule-pacing-min-invalid#settings");
            };
            let Some(jitter_seconds) = parse_seconds(jitter) else {
                return form_outcome(&headers, "/?notice=schedule-pacing-jitter-invalid#settings");
            };
            Some(RequestPacing {
                min_seconds,
                jitter_seconds,
            })
        }
    };
    let worker = app.scheduler.clone();
    save(&app, &headers, move |store| {
        store.update_schedule(schedule, pacing)?;
        worker.unpark();
        Ok("/?notice=schedule-saved#settings")
    })
    .await
}

async fn run_manual_crawl(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<CsrfForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let worker = app.scheduler.clone();
    save(&app, &headers, move |store| {
        Ok(match store.queue_manual_crawl(now_ms())? {
            ManualCrawlRequest::Queued => {
                worker.unpark();
                "/?notice=schedule-run-queued#settings"
            }
            ManualCrawlRequest::AlreadyQueued => "/?notice=schedule-run-busy#settings",
            ManualCrawlRequest::EmptyWatchlist => "/?notice=schedule-run-empty#settings",
        })
    })
    .await
}

async fn update_wechat(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<WechatForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    if form.enabled && app.notifier.is_none() {
        return form_outcome(&headers, "/?notice=wechat-unavailable#settings");
    }
    let worker = app.notifier.clone();
    save(&app, &headers, move |store| {
        store.set_wechat_enabled(form.enabled)?;
        if let Some(worker) = worker {
            worker.unpark();
        }
        Ok(if form.enabled {
            "/?notice=wechat-enabled#settings"
        } else {
            "/?notice=wechat-paused#settings"
        })
    })
    .await
}

fn invalid_form() -> Response {
    (StatusCode::FORBIDDEN, "表单已失效，请刷新管理页后重试").into_response()
}

async fn save(
    app: &App,
    headers: &HeaderMap,
    change: impl FnOnce(&Store) -> anyhow::Result<&'static str> + Send + 'static,
) -> Response {
    match save_result(app, change).await {
        Ok(location) => form_outcome(headers, location),
        Err(response) => response,
    }
}

async fn save_result<T: Send + 'static>(
    app: &App,
    change: impl FnOnce(&Store) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Response> {
    let store = Arc::clone(&app.store);
    let error = match tokio::task::spawn_blocking(move || change(&store)).await {
        Ok(Ok(result)) => return Ok(result),
        Ok(Err(error)) => error,
        Err(error) => error.into(),
    };
    eprintln!("保存管理设置失败：{error:#}");
    Err((
        StatusCode::INTERNAL_SERVER_ERROR,
        "暂时无法保存，请稍后重试",
    )
        .into_response())
}

fn form_outcome(headers: &HeaderMap, location: &'static str) -> Response {
    if headers
        .get(header::ACCEPT)
        .is_some_and(|accept| accept == "application/json")
    {
        let notice = location
            .trim_start_matches("/?notice=")
            .split('#')
            .next()
            .unwrap();
        json_response(json!({ "notice": notice }))
    } else {
        Redirect::to(location).into_response()
    }
}
