use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Page;

const INDEX: &str = "index.html";

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("webmanifest") => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

/// Serves the built page. Unknown paths get the page itself, which has its own routes.
pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let is_asset = path.starts_with("assets/");
    let (name, file) = match Page::get(path) {
        Some(file) if !path.is_empty() => (path, file),
        _ if is_asset => return StatusCode::NOT_FOUND.into_response(),
        _ => match Page::get(INDEX) {
            Some(file) => (INDEX, file),
            None => {
                let message = "The web page has not been built. Run: pnpm --dir web build";
                return (StatusCode::NOT_FOUND, message).into_response();
            }
        },
    };
    let cache = if is_asset { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(CONTENT_TYPE, content_type(name)), (CACHE_CONTROL, cache)], Body::from(file.data.into_owned())).into_response()
}
