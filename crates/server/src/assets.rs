//! The web interface, compiled into the binary. Debug builds read it from disk instead.

use axum::extract::Path;
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
    REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web"]
struct Web;

// `ws:` and `wss:` are spelled out because older Safari and OBS builds do not count
// WebSockets as part of 'self'.
const DASHBOARD_CSP: &str = "default-src 'self'; connect-src 'self' ws: wss:; img-src * data:; \
     object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

// OBS applies its "Custom CSS" box by injecting a <style> element, hence 'unsafe-inline'.
// Any site may frame a widget: it holds nothing but a number the owner chose to show.
const WIDGET_CSP: &str = "default-src 'self'; connect-src 'self' ws: wss:; \
     style-src 'self' 'unsafe-inline'; img-src * data:; font-src * data:; object-src 'none'; base-uri 'none'";

// Hand-written widgets may do whatever they like, except act as the dashboard. The sandbox
// directive gives the page an origin of its own, so code pasted from a stranger cannot use the
// owner's session, even when the page is opened outside of our iframe.
const CODE_CSP: &str = "sandbox allow-scripts; default-src * data: blob: 'unsafe-inline' 'unsafe-eval'";

pub async fn dashboard_page(headers: HeaderMap) -> Response {
    with_csp(serve("index.html", &headers), DASHBOARD_CSP)
}

pub async fn widget_page(headers: HeaderMap) -> Response {
    with_csp(serve("widget.html", &headers), WIDGET_CSP)
}

/// Browsers and tools ask for this one without being told to.
pub async fn favicon(headers: HeaderMap) -> Response {
    serve("assets/favicon.ico", &headers)
}

/// The sandbox hand-written widgets run in.
pub async fn code_frame(headers: HeaderMap) -> Response {
    with_csp(serve("frame.html", &headers), CODE_CSP)
}

pub async fn asset(Path(path): Path<String>, headers: HeaderMap) -> Response {
    let mut response = serve(&format!("assets/{path}"), &headers);
    if path.ends_with(".woff2") {
        // The sandbox of hand-written widgets counts as another origin, and fonts care.
        response.headers_mut().insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    }
    response
}

fn with_csp(mut response: Response, policy: &'static str) -> Response {
    response.headers_mut().insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    response
}

fn serve(path: &str, headers: &HeaderMap) -> Response {
    let Some(file) = Web::get(path) else {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    };
    let hash = file.metadata.sha256_hash();
    let etag = format!("\"{}\"", hash[..12].iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    let caching = [(ETAG, etag.clone()), (CACHE_CONTROL, "no-cache".to_owned())];
    if headers.get(IF_NONE_MATCH).is_some_and(|known| known.as_bytes() == etag.as_bytes()) {
        return (StatusCode::NOT_MODIFIED, caching).into_response();
    }
    let content_type = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        _ => "text/plain; charset=utf-8",
    };
    (caching, [(CONTENT_TYPE, content_type)], file.data).into_response()
}

pub async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // Overlay links contain their token, so never leak them through the Referer header.
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}
