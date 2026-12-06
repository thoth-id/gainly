use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

/// The built web UI (`apps/web/dist`), copied into `OUT_DIR/web` by `build.rs`.
#[derive(RustEmbed)]
#[folder = "$OUT_DIR/web"]
struct Assets;

fn not_built() -> String {
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{}</title>\
<p>The web UI is not built. Build it with <code>pnpm --filter @app/web build</code> and rebuild the core.</p>",
        branding::PRODUCT_NAME
    )
}

fn file(path: &str) -> Option<Response> {
    let asset = Assets::get(path)?;
    Some(([(header::CONTENT_TYPE, asset.metadata.mimetype().to_string())], asset.data.into_owned()).into_response())
}

pub fn has_ui() -> bool {
    Assets::get("index.html").is_some()
}

/// Static files, with `index.html` for the root and for client-side routes (paths without an
/// extension).
pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.is_empty() || !path.contains('.') {
        return match file("index.html") {
            Some(index) => index,
            None if path.is_empty() => Html(not_built()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    file(path).unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
}
