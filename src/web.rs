mod view;

use std::{fs, num::NonZeroU64, path::PathBuf, sync::Arc, thread::Thread, time::Duration};

use axum::{
    Form, Router,
    extract::{
        Path, RawQuery, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, Uri, header, uri::Authority},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use crate::{
    config::{RequestPacing, Schedule, parse_daily_start},
    images::content_type,
    scheduler::now_ms,
    store::{DashboardRevision, ImageKind, ManualCrawlRequest, Store},
};

#[derive(Clone)]
struct App {
    store: Arc<Store>,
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
        .route("/", get(dashboard))
        .route("/status.css", get(stylesheet))
        .route("/app.js", get(javascript))
        .route(
            "/map.js",
            get(|| async { text_asset("text/javascript; charset=utf-8", include_str!("map.js")) }),
        )
        .route(
            "/vendor/leaflet.js",
            get(|| async {
                text_asset(
                    "text/javascript; charset=utf-8",
                    include_str!("vendor/leaflet/leaflet.js"),
                )
            }),
        )
        .route(
            "/vendor/leaflet.css",
            get(|| async {
                text_asset(
                    "text/css; charset=utf-8",
                    include_str!("vendor/leaflet/leaflet.css"),
                )
            }),
        )
        .route("/media-status", get(media_status))
        .route("/images/{kind}/{id}/{file}", get(image))
        .route("/artists", post(add_artist))
        .route("/artists/{id}/remove", post(remove_artist))
        .route("/settings/schedule", post(update_schedule))
        .route("/settings/schedule/run", post(run_manual_crawl))
        .route("/settings/wechat", post(update_wechat))
        .with_state(App {
            store,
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
    send_media_status(&app, &mut socket, revision, true).await?;
    let interval = Duration::from_secs(25);
    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    let mut waiting_for_pong = false;
    loop {
        tokio::select! {
            changed = updates.changed() => {
                changed?;
                let latest = *updates.borrow_and_update();
                send_media_status(&app, &mut socket, latest, revision.content != latest.content).await?;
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

async fn send_media_status(
    app: &App,
    socket: &mut WebSocket,
    revision: DashboardRevision,
    include_content: bool,
) -> anyhow::Result<()> {
    let app = app.clone();
    let body = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let now = now_ms();
        let snapshot = app.store.status(now)?;
        let (manual_active, manual_label) = view::manual_crawl_status(&snapshot);
        Ok(serde_json::json!({
            "csrf": &*app.csrf,
            "revision": revision.state,
            "content_revision": revision.content,
            "content": include_content.then(|| view::render_live_content(&snapshot, now)),
            "artists": snapshot.avatars,
            "artist_names": view::ordered_artist_names(&snapshot),
            "covers": snapshot.covers,
            "locations": snapshot.locations,
            "plan": view::next_run_label(&snapshot, now),
            "manual": { "active": manual_active, "label": manual_label },
            "wechat": view::wechat_state(&snapshot, app.gateway_error.as_deref()),
        })
        .to_string())
    })
    .await??;
    send_socket_message(socket, Message::Text(body.into())).await
}

async fn send_socket_message(socket: &mut WebSocket, message: Message) -> anyhow::Result<()> {
    tokio::time::timeout(Duration::from_secs(10), socket.send(message)).await??;
    Ok(())
}

async fn javascript() -> impl IntoResponse {
    text_asset("text/javascript; charset=utf-8", include_str!("app.js"))
}

fn text_asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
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

async fn stylesheet() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("status.css"),
    )
}

async fn dashboard(
    State(app): State<App>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let now = now_ms();
    let store = Arc::clone(&app.store);
    let revision = store.dashboard_revision();
    let socket_sources = request_host(&headers)
        .map_or_else(String::new, |host| format!(" ws://{host} wss://{host}"));
    let csp = format!(
        "default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self' https://t0.tianditu.gov.cn; connect-src 'self' https://api.tianditu.gov.cn{socket_sources}; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
    );
    let notice = query
        .as_deref()
        .and_then(|query| query.strip_prefix("notice="));
    let snapshot = tokio::task::spawn_blocking(move || store.status(now)).await;
    match snapshot {
        Ok(Ok(status)) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
            ],
            [(header::CONTENT_SECURITY_POLICY, csp)],
            Html(view::render(
                status,
                &app.csrf,
                app.gateway_error.as_deref(),
                app.map_key.as_deref(),
                notice,
                now,
                revision,
            )),
        )
            .into_response(),
        result => {
            match result {
                Ok(Err(error)) => eprintln!("读取状态页失败：{error:#}"),
                Err(error) => eprintln!("状态页任务失败：{error}"),
                Ok(Ok(_)) => unreachable!(),
            }
            (StatusCode::INTERNAL_SERVER_ERROR, "暂时无法读取抓取状态").into_response()
        }
    }
}

#[derive(Deserialize)]
struct ArtistForm {
    csrf: String,
    id: String,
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

async fn add_artist(State(app): State<App>, Form(form): Form<ArtistForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let Ok(id) = form.id.trim().parse::<NonZeroU64>() else {
        return Redirect::to("/?notice=artist-invalid#watchlist").into_response();
    };
    let worker = app.scheduler.clone();
    save(&app, move |store| {
        Ok(if store.add_artist(id.get())? {
            worker.unpark();
            "/?notice=artist-added#watchlist"
        } else {
            "/?notice=artist-exists#watchlist"
        })
    })
    .await
}

async fn remove_artist(
    State(app): State<App>,
    Path(id): Path<u64>,
    Form(form): Form<CsrfForm>,
) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    save(&app, move |store| {
        Ok(if store.remove_artist(id)? {
            "/?notice=artist-removed#watchlist"
        } else {
            "/?notice=artist-missing#watchlist"
        })
    })
    .await
}

async fn update_schedule(State(app): State<App>, Form(form): Form<ScheduleForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let schedule = (|| -> Option<Schedule> {
        Some(Schedule {
            daily_start: parse_daily_start(form.daily_start.trim()).ok()?,
            timezone: form.timezone.trim().parse().ok()?,
            start_jitter_minutes: form.start_jitter_minutes.trim().parse().ok()?,
        })
    })();
    let Some(schedule) = schedule.filter(|schedule| schedule.validate().is_ok()) else {
        return Redirect::to("/?notice=schedule-invalid#settings").into_response();
    };
    let pacing = match (form.request_min_seconds, form.request_jitter_seconds) {
        (None, None) => None,
        (min, jitter) => {
            let parse_seconds = |input: Option<String>| -> Option<u32> {
                let seconds: i64 = input?.trim().parse().ok()?;
                seconds.max(0).try_into().ok()
            };
            let (Some(min_seconds), Some(jitter_seconds)) =
                (parse_seconds(min), parse_seconds(jitter))
            else {
                return Redirect::to("/?notice=schedule-pacing-invalid#settings").into_response();
            };
            Some(RequestPacing {
                min_seconds,
                jitter_seconds,
            })
        }
    };
    let worker = app.scheduler.clone();
    save(&app, move |store| {
        store.update_schedule(schedule, pacing)?;
        worker.unpark();
        Ok("/?notice=schedule-saved#settings")
    })
    .await
}

async fn run_manual_crawl(State(app): State<App>, Form(form): Form<CsrfForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    let worker = app.scheduler.clone();
    save(&app, move |store| {
        Ok(match store.queue_manual_crawl()? {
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

async fn update_wechat(State(app): State<App>, Form(form): Form<WechatForm>) -> Response {
    if form.csrf != *app.csrf {
        return invalid_form();
    }
    if form.enabled && app.notifier.is_none() {
        return Redirect::to("/?notice=wechat-unavailable#settings").into_response();
    }
    let worker = app.notifier.clone();
    save(&app, move |store| {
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
    change: impl FnOnce(&Store) -> anyhow::Result<&'static str> + Send + 'static,
) -> Response {
    let store = Arc::clone(&app.store);
    let error = match tokio::task::spawn_blocking(move || change(&store)).await {
        Ok(Ok(location)) => return Redirect::to(location).into_response(),
        Ok(Err(error)) => error,
        Err(error) => error.into(),
    };
    eprintln!("保存管理设置失败：{error:#}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "暂时无法保存，请稍后重试",
    )
        .into_response()
}
