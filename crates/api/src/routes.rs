use std::io;
use std::sync::Arc;

use std::path::Path as FsPath;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Request as HttpRequest, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use model::{
    BUILTIN_BRB_IMAGE_ID, Command, CommandResponse, ImageInfo, ImageUploadResponse, Sound, SoundMode, SoundUploadResponse,
    State as ModelState, new_image_id, new_sound_id,
};
use tokio::net::TcpListener;

use crate::artwork;
use crate::assets;
use crate::core::CoreHandle;
use crate::guard::{Guard, Rejection};
use crate::icons;
use crate::images::{self, BUILTIN_BRB_PNG, ImageFormat, MAX_IMAGE_BYTES};
use crate::sounds::{MAX_SOUND_BYTES, SoundFormat};
use crate::ws;

#[derive(Clone)]
struct AppState {
    core: CoreHandle,
    guard: Arc<Guard>,
}

fn rejection_response(rejection: Rejection) -> Response {
    match rejection {
        Rejection::BadHost | Rejection::BadOrigin => (StatusCode::FORBIDDEN, "forbidden").into_response(),
        Rejection::Unauthorized => (
            StatusCode::UNAUTHORIZED,
            Json(CommandResponse { ok: false, error: Some("unauthorized".to_string()) }),
        )
            .into_response(),
    }
}

/// Applies the access rules to every request and hands the web UI its cookie.
async fn guard(State(app): State<AppState>, request: HttpRequest, next: Next) -> Response {
    let (headers, uri, method) = (request.headers(), request.uri(), request.method());
    if let Err(rejection) = app.guard.check_origin(headers) {
        return rejection_response(rejection);
    }
    let path = uri.path();
    if path.starts_with("/api/") || path.starts_with("/icons/") || path.starts_with("/artwork/") {
        if let Err(rejection) = app.guard.check_token(headers, uri.query()) {
            return rejection_response(rejection);
        }
    }
    let sets_cookie = method == Method::GET && (path == "/" || path == "/index.html");
    let mut response = next.run(request).await;
    if sets_cookie {
        if let Ok(cookie) = HeaderValue::from_str(&app.guard.cookie()) {
            response.headers_mut().append(header::SET_COOKIE, cookie);
        }
    }
    response
}

async fn get_state(State(app): State<AppState>) -> Json<ModelState> {
    Json((*app.core.state()).clone())
}

async fn post_command(State(app): State<AppState>, body: Bytes) -> Response {
    let outcome = match serde_json::from_slice::<Command>(&body) {
        Ok(command) => app.core.execute(command).await,
        Err(error) => Err(format!("invalid command: {error}")),
    };
    match outcome {
        Ok(()) => Json(CommandResponse { ok: true, error: None }).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(CommandResponse { ok: false, error: Some(error) })).into_response(),
    }
}

fn failure(status: StatusCode, error: &str) -> Response {
    (status, Json(CommandResponse { ok: false, error: Some(error.to_string()) })).into_response()
}

async fn post_image(State(app): State<AppState>, headers: HeaderMap, uri: Uri, body: Body) -> Response {
    let Some(video) = app.core.video() else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "video is not available");
    };
    let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(format) = ImageFormat::from_content_type(content_type) else {
        return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Content-Type must be image/png or image/jpeg");
    };
    let declared = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|length| length > MAX_IMAGE_BYTES) {
        return failure(StatusCode::PAYLOAD_TOO_LARGE, "image is larger than 20 MB");
    }
    let Some(name) = images::query_param(uri.query(), "name") else {
        return failure(StatusCode::BAD_REQUEST, "name is required");
    };
    let Ok(bytes) = axum::body::to_bytes(body, MAX_IMAGE_BYTES).await else {
        return failure(StatusCode::PAYLOAD_TOO_LARGE, "image is larger than 20 MB or could not be read");
    };
    if !format.matches_magic(&bytes) {
        return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "the data is not the declared image type");
    }
    let Some((width, height)) = format.dimensions(&bytes) else {
        return failure(StatusCode::BAD_REQUEST, "could not read the image size");
    };

    let id = new_image_id();
    let path = video.images_dir.join(format!("{id}.{}", format.extension()));
    let dir = video.images_dir.clone();
    let write_path = path.clone();
    let written = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&write_path, &bytes)
    })
    .await;
    if !matches!(written, Ok(Ok(()))) {
        let _ = std::fs::remove_file(&path);
        return failure(StatusCode::INTERNAL_SERVER_ERROR, "could not store the image");
    }

    match app.core.register_image(ImageInfo { id, name, width, height }).await {
        Ok(image) => Json(ImageUploadResponse { ok: true, image }).into_response(),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            failure(StatusCode::BAD_REQUEST, &error)
        }
    }
}

async fn post_sound(State(app): State<AppState>, headers: HeaderMap, uri: Uri, body: Body) -> Response {
    let Some(hooks) = app.core.sounds() else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "sounds are not available");
    };
    let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(declared_format) = SoundFormat::from_content_type(content_type) else {
        return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Content-Type must be an audio type: wav, aiff, mp3, m4a, aac or caf");
    };
    let declared = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|length| length > MAX_SOUND_BYTES) {
        return failure(StatusCode::PAYLOAD_TOO_LARGE, "sound is larger than 20 MB");
    }
    let Some(name) = images::query_param(uri.query(), "name") else {
        return failure(StatusCode::BAD_REQUEST, "name is required");
    };
    let Ok(bytes) = axum::body::to_bytes(body, MAX_SOUND_BYTES).await else {
        return failure(StatusCode::PAYLOAD_TOO_LARGE, "sound is larger than 20 MB or could not be read");
    };
    if SoundFormat::sniff(&bytes) != Some(declared_format) {
        return failure(StatusCode::UNSUPPORTED_MEDIA_TYPE, "the data is not the declared audio type");
    }

    let id = new_sound_id();
    let file = format!("{id}.{}", declared_format.extension());
    let path = hooks.sounds_dir.join(&file);
    let dir = hooks.sounds_dir.clone();
    let write_path = path.clone();
    let written = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&write_path, &bytes)
    })
    .await;
    if !matches!(written, Ok(Ok(()))) {
        let _ = std::fs::remove_file(&path);
        return failure(StatusCode::INTERNAL_SERVER_ERROR, "could not store the sound");
    }
    let decode = Arc::clone(&hooks.decode);
    let decode_path = path.clone();
    let decoded = match tokio::task::spawn_blocking(move || decode(&decode_path)).await {
        Ok(Ok(decoded)) => decoded,
        Ok(Err(error)) => {
            let _ = std::fs::remove_file(&path);
            return failure(StatusCode::BAD_REQUEST, &error);
        }
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return failure(StatusCode::INTERNAL_SERVER_ERROR, "could not read the sound");
        }
    };

    let sound = Sound { id, name, emoji: None, category: None, volume: 1.0, mode: SoundMode::Play, duration_ms: decoded.duration_ms, file };
    match app.core.register_sound(sound, decoded.samples).await {
        Ok(sound) => Json(SoundUploadResponse { ok: true, sound }).into_response(),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            failure(StatusCode::BAD_REQUEST, &error)
        }
    }
}

async fn get_image(State(app): State<AppState>, Path(id): Path<String>) -> Response {
    let image_headers = [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")];
    if id == BUILTIN_BRB_IMAGE_ID {
        return (image_headers, [(header::CONTENT_TYPE, ImageFormat::Png.mime())], BUILTIN_BRB_PNG).into_response();
    }
    let Some(video) = app.core.video() else { return StatusCode::NOT_FOUND.into_response() };
    if !images::is_stored_image_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let dir = video.images_dir.clone();
    let found = tokio::task::spawn_blocking(move || read_stored_image(&dir, &id)).await;
    match found {
        Ok(Some((format, bytes))) => (image_headers, [(header::CONTENT_TYPE, format.mime())], bytes).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn read_stored_image(dir: &FsPath, id: &str) -> Option<(ImageFormat, Vec<u8>)> {
    [ImageFormat::Png, ImageFormat::Jpeg]
        .into_iter()
        .find_map(|format| Some((format, std::fs::read(dir.join(format!("{id}.{}", format.extension()))).ok()?)))
}

async fn get_icon(State(app): State<AppState>, Path(file): Path<String>, uri: Uri) -> Response {
    let Some(hooks) = app.core.icons() else { return StatusCode::NOT_FOUND.into_response() };
    let Some(bundle_id) = icons::bundle_id_of(&file) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(size) = icons::requested_size(uri.query()) else {
        return failure(StatusCode::BAD_REQUEST, "size must be 32 or 64");
    };
    let source = Arc::clone(&hooks.icons);
    let dir = hooks.cache_dir.clone();
    let bundle_id = bundle_id.to_string();
    let found = tokio::task::spawn_blocking(move || icons::load(source.as_ref(), &dir, &bundle_id, size)).await;
    match found {
        Ok(Some(png)) => (
            [
                (header::CONTENT_TYPE, ImageFormat::Png.mime()),
                (header::CACHE_CONTROL, icons::CACHE_CONTROL),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            png,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn get_artwork(State(app): State<AppState>, Path(file): Path<String>) -> Response {
    let Some(hooks) = app.core.artwork() else { return StatusCode::NOT_FOUND.into_response() };
    let Some(id) = artwork::id_of(&file) else { return StatusCode::NOT_FOUND.into_response() };
    let dir = hooks.dir.clone();
    let id = id.to_string();
    let found = tokio::task::spawn_blocking(move || artwork::load(&dir, &id)).await;
    match found {
        Ok(Some((mime, bytes))) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, icons::CACHE_CONTROL),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn get_preview(State(app): State<AppState>) -> Response {
    app.core.note_preview_request();
    let frame = app.core.video().and_then(|video| video.preview.latest_jpeg());
    match frame {
        Some(jpeg) => ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], jpeg).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

async fn websocket(State(app): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| ws::session(socket, app.core))
}

pub fn router(core: CoreHandle, token: String, port: u16) -> Router {
    let app = AppState { core, guard: Arc::new(Guard::new(port, token)) };
    Router::new()
        .route("/api/v1/state", get(get_state))
        .route("/api/v1/command", post(post_command))
        .route("/api/v1/ws", get(websocket))
        .route("/api/v1/images", post(post_image))
        .route("/api/v1/images/{id}", get(get_image))
        .route("/api/v1/sounds", post(post_sound))
        .route("/api/v1/preview.jpg", get(get_preview))
        .route("/icons/{file}", get(get_icon))
        .route("/artwork/{file}", get(get_artwork))
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

pub async fn serve(listener: TcpListener, core: CoreHandle, token: String) -> io::Result<()> {
    let port = listener.local_addr()?.port();
    if !assets::has_ui() {
        tracing::warn!("web UI is not embedded; serving a placeholder page");
    }
    axum::serve(listener, router(core, token, port)).await
}
