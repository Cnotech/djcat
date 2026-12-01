mod view;

use std::{fs, num::NonZeroU64, path::PathBuf, sync::Arc, thread::Thread};

use axum::{
    Form, Router,
    extract::{Path, RawQuery, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use crate::{
    config::{Schedule, parse_daily_start},
    images::content_type,
    scheduler::now_ms,
    store::{ImageKind, ManualCrawlRequest, Store},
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

async fn media_status(State(app): State<App>) -> Response {
    let now = now_ms();
    let snapshot = tokio::task::spawn_blocking(move || app.store.status(now)).await;
    let Ok(Ok(snapshot)) = snapshot else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (manual_active, manual_label) = view::manual_crawl_status(&snapshot);
    let body = serde_json::json!({
        "artists": snapshot.avatars,
        "covers": snapshot.covers,
        "locations": snapshot.locations,
        "plan": view::next_run_label(&snapshot, now),
        "manual": { "active": manual_active, "label": manual_label },
    });
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body.to_string(),
    )
        .into_response()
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

async fn dashboard(State(app): State<App>, RawQuery(query): RawQuery) -> Response {
    let now = now_ms();
    let store = Arc::clone(&app.store);
    let notice = query
        .as_deref()
        .and_then(|query| query.strip_prefix("notice="));
    let snapshot = tokio::task::spawn_blocking(move || store.status(now)).await;
    match snapshot {
        Ok(Ok(status)) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self' https://t0.tianditu.gov.cn; connect-src 'self' https://api.tianditu.gov.cn; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
                (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
            ],
            Html(view::render(
                status,
                &app.csrf,
                app.gateway_error.as_deref(),
                app.map_key.as_deref(),
                notice,
                now,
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
    let worker = app.scheduler.clone();
    save(&app, move |store| {
        store.update_schedule(schedule)?;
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
