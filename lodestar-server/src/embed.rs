//! The built frontend, embedded at compile time from `$LODESTAR_WEB_DIST` (see `build.rs`).
//! Unknown paths without a file extension get `index.html` (client-side routing).

use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "$LODESTAR_WEB_DIST"]
struct Assets;

/// Vite names the files under `assets/` by their content, so they never change; index.html,
/// which names them, must always be revalidated.
fn cache_control(path: &str) -> &'static str {
    if path == "index.html" {
        "no-cache"
    } else if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    }
}

fn serve(path: &str, file: rust_embed::EmbeddedFile) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = cache_control(path);
    (
        [
            (header::CONTENT_TYPE, mime.as_ref()),
            (header::CACHE_CONTROL, cache),
        ],
        file.data,
    )
        .into_response()
}

pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if let Some(file) = Assets::get(path) {
        return serve(path, file);
    }
    let is_file = path
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'));
    match Assets::get("index.html") {
        Some(index) if !is_file => serve("index.html", index),
        _ => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::cache_control;

    #[test]
    fn only_content_named_files_are_cached_for_good() {
        assert_eq!(cache_control("index.html"), "no-cache");
        assert_eq!(
            cache_control("assets/index-B1x2.js"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(cache_control("robots.txt"), "public, max-age=3600");
    }
}
