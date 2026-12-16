//! Serves the embedded SvelteKit build (or a directory on disk in development).

use std::path::Path;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../web/build"]
struct Assets;

fn content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("gzip"))
}

struct Found {
    path: String,
    data: std::borrow::Cow<'static, [u8]>,
    etag: String,
    gzip: bool,
}

fn lookup(dev_dir: Option<&Path>, path: &str, gzip_ok: bool) -> Option<Found> {
    if let Some(dir) = dev_dir {
        let p = dir.join(path);
        if p.starts_with(dir) && p.is_file() {
            let data = std::fs::read(&p).ok()?;
            return Some(Found { path: path.into(), etag: format!("\"{}\"", data.len()), data: data.into(), gzip: false });
        }
        return None;
    }
    if gzip_ok {
        if let Some(f) = Assets::get(&format!("{path}.gz")) {
            let etag = format!("\"{}-gz\"", crate::util::hex(&f.metadata.sha256_hash()[..8]));
            return Some(Found { path: path.into(), data: f.data, etag, gzip: true });
        }
    }
    let f = Assets::get(path)?;
    let etag = format!("\"{}\"", crate::util::hex(&f.metadata.sha256_hash()[..8]));
    Some(Found { path: path.into(), data: f.data, etag, gzip: false })
}

pub async fn serve(dev_dir: Option<std::path::PathBuf>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if path.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let gz = accepts_gzip(&headers);
    let found = lookup(dev_dir.as_deref(), path, gz).or_else(|| {
        // SPA fallback: unknown routes without a file extension get the app shell.
        if Path::new(path).extension().is_none() {
            lookup(dev_dir.as_deref(), "index.html", gz)
        } else {
            None
        }
    });
    let Some(f) = found else { return StatusCode::NOT_FOUND.into_response() };

    if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(f.etag.as_str()) {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let cache = if f.path.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut res = Response::new(Body::from(f.data));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&f.path)));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Ok(v) = HeaderValue::from_str(&f.etag) {
        h.insert(header::ETAG, v);
    }
    if f.gzip {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    if f.path == "index.html" {
        h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
        h.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    }
    res
}
