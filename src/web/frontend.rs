use axum::{
    extract::Path,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};

use super::request_host;

include!(concat!(env!("OUT_DIR"), "/frontend.rs"));

pub(super) async fn index(headers: HeaderMap) -> Response {
    let Some(index) = INDEX else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Frontend is not built. Start Vite for development, or build the frontend and rebuild DJCat.",
        )
            .into_response();
    };
    let socket_sources = request_host(&headers)
        .map_or_else(String::new, |host| format!(" ws://{host} wss://{host}"));
    // Radix adds a stylesheet while locking scroll behind a modal.
    let nonce = format!("{:032x}", rand::random::<u128>());
    let csp = format!(
        "default-src 'none'; style-src 'self' 'nonce-{nonce}'; script-src 'self'; img-src 'self' data: https://t0.tianditu.gov.cn; connect-src 'self' https://api.tianditu.gov.cn{socket_sources}; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
    );
    (
        [
            (header::CACHE_CONTROL, "no-cache"),
            (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        [(header::CONTENT_SECURITY_POLICY, csp)],
        Html(index.replace("__DJCAT_STYLE_NONCE__", &nonce)),
    )
        .into_response()
}

pub(super) async fn asset(Path(file): Path<String>) -> Response {
    let Some((_, bytes)) = ASSETS.iter().find(|(name, _)| *name == file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content_type = match file.rsplit_once('.').map(|(_, extension)| extension) {
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        *bytes,
    )
        .into_response()
}
