use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const BUILTIN_BRB_IMAGE_ID: &str = "builtin:brb";

/// Uploaded images the model keeps; the built-in one does not count.
pub const MAX_IMAGES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VideoReason {
    OutputWindow,
    Preview,
}

/// The window that shows the output and can be shared as a screen (ADR-0011).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OutputWindow {
    pub open: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Permission {
    Granted,
    Denied,
    #[default]
    NotDetermined,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Permissions {
    pub camera: Permission,
    pub screen: Permission,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Fraction of the source cut from each side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Fit {
    Cover,
    Contain,
    Stretch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Layer {
    pub id: String,
    pub source_id: String,
    pub rect: Rect,
    pub crop: Crop,
    pub fit: Fit,
    pub opacity: f32,
    pub visible: bool,
}

/// `layers[0]` is drawn first (bottom).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct CameraSettings {
    /// Null: the first real camera.
    pub device_uid: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct DisplaySettings {
    /// Null: the main display.
    pub display_id: Option<u32>,
}

/// A window is found again by app and title: window ids change on every launch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct WindowSettings {
    /// Null when the app has no bundle id; then the app name identifies it.
    pub bundle_id: Option<String>,
    pub app_name: String,
    /// Null: the app's largest window.
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ImageSettings {
    pub image_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ColorSettings {
    /// `#rrggbb`.
    pub color: String,
}

/// Kind of a source with its settings: `{ "kind": "camera", "settings": { ... } }`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "settings", rename_all = "camelCase")]
#[ts(export)]
pub enum SourceKind {
    Camera(CameraSettings),
    Display(DisplaySettings),
    Window(WindowSettings),
    Image(ImageSettings),
    Color(ColorSettings),
}

/// Settings of any kind, for `updateSource`. The kind of the source decides which one is valid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum SourceSettings {
    Camera(CameraSettings),
    Display(DisplaySettings),
    Window(WindowSettings),
    Image(ImageSettings),
    Color(ColorSettings),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SourceStatus {
    /// Not used by the active scene.
    #[default]
    Idle,
    Starting,
    Running,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Source {
    pub id: String,
    pub name: String,
    /// Runtime only: never stored.
    pub status: SourceStatus,
    /// Runtime only: never stored.
    pub message: Option<String>,
    /// Native size once known. Runtime only: never stored.
    pub width: Option<u32>,
    /// Runtime only: never stored.
    pub height: Option<u32>,
    #[serde(flatten)]
    pub kind: SourceKind,
}

/// A source to add: the same as `Source` without the id and the runtime fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewSource {
    pub name: String,
    #[serde(flatten)]
    pub kind: SourceKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VideoDevice {
    pub uid: String,
    pub name: String,
    pub is_virtual: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DisplayInfo {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_main: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WindowInfo {
    pub window_id: u32,
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImageInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VideoState {
    /// The manual switch of the pipeline. Stored.
    pub enabled: bool,
    /// True while the captures and the compositor run. Runtime only.
    pub active: bool,
    /// What wants the pipeline now. Empty while idle, and while it is held after the last need ended. Runtime only.
    pub reasons: Vec<VideoReason>,
    pub canvas: Canvas,
    pub output_window: OutputWindow,
    pub active_scene_id: String,
    pub scenes: Vec<Scene>,
    pub sources: Vec<Source>,
    /// Capture devices. Runtime only.
    pub cameras: Vec<VideoDevice>,
    /// Runtime only.
    pub displays: Vec<DisplayInfo>,
    /// Windows that can be captured. Runtime only.
    pub windows: Vec<WindowInfo>,
    pub images: Vec<ImageInfo>,
    /// Runtime only.
    pub permissions: Permissions,
}

/// Id for a newly uploaded image; also its file name stem.
pub fn new_image_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn builtin_brb_image() -> ImageInfo {
    ImageInfo { id: BUILTIN_BRB_IMAGE_ID.to_string(), name: "Be right back".to_string(), width: 1920, height: 1080 }
}

pub(crate) fn new_source(id: &str, name: &str, kind: SourceKind) -> Source {
    Source {
        id: id.to_string(),
        name: name.to_string(),
        status: SourceStatus::Idle,
        message: None,
        width: None,
        height: None,
        kind,
    }
}

const FULL: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
const NO_CROP: Crop = Crop { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

pub(crate) fn new_layer(id: &str, source_id: &str, rect: Rect, fit: Fit) -> Layer {
    Layer { id: id.to_string(), source_id: source_id.to_string(), rect, crop: NO_CROP, fit, opacity: 1.0, visible: true }
}

pub(crate) fn full_canvas_layer(id: String, source_id: &str) -> Layer {
    Layer { id, source_id: source_id.to_string(), rect: FULL, crop: NO_CROP, fit: Fit::Cover, opacity: 1.0, visible: true }
}

impl Default for VideoState {
    /// First start (docs/protocol.md): sources Camera, Screen and Be right back; scenes Cam,
    /// Screen + Cam and Be right back; Cam active.
    fn default() -> VideoState {
        let sources = vec![
            new_source("camera", "Camera", SourceKind::Camera(CameraSettings { device_uid: None })),
            new_source("screen", "Screen", SourceKind::Display(DisplaySettings { display_id: None })),
            new_source(
                "brb",
                "Be right back",
                SourceKind::Image(ImageSettings { image_id: Some(BUILTIN_BRB_IMAGE_ID.to_string()) }),
            ),
        ];
        let corner = Rect { x: 0.72, y: 0.70, w: 0.26, h: 0.26 };
        let scenes = vec![
            Scene { id: "cam".to_string(), name: "Cam".to_string(), layers: vec![new_layer("cam-camera", "camera", FULL, Fit::Cover)] },
            Scene {
                id: "screen-cam".to_string(),
                name: "Screen + Cam".to_string(),
                layers: vec![
                    new_layer("screen-cam-screen", "screen", FULL, Fit::Contain),
                    new_layer("screen-cam-camera", "camera", corner, Fit::Cover),
                ],
            },
            Scene { id: "brb".to_string(), name: "Be right back".to_string(), layers: vec![new_layer("brb-image", "brb", FULL, Fit::Contain)] },
        ];
        VideoState {
            enabled: true,
            active: false,
            reasons: Vec::new(),
            canvas: Canvas { width: 1920, height: 1080, fps: 30 },
            output_window: OutputWindow::default(),
            active_scene_id: "cam".to_string(),
            scenes,
            sources,
            cameras: Vec::new(),
            displays: Vec::new(),
            windows: Vec::new(),
            images: vec![builtin_brb_image()],
            permissions: Permissions::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceRuntime {
    pub status: SourceStatus,
    pub message: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Everything in `VideoState` that the app discovers and the model never stores.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoRuntime {
    pub active: bool,
    pub reasons: Vec<VideoReason>,
    pub cameras: Vec<VideoDevice>,
    pub displays: Vec<DisplayInfo>,
    pub windows: Vec<WindowInfo>,
    pub permissions: Permissions,
    /// By source id. Sources missing here are idle.
    pub sources: HashMap<String, SourceRuntime>,
}

impl VideoState {
    pub fn scene(&self, id: &str) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn image(&self, id: &str) -> Option<&ImageInfo> {
        self.images.iter().find(|i| i.id == id)
    }

    pub(crate) fn set_runtime(&mut self, runtime: VideoRuntime) {
        self.active = runtime.active;
        self.reasons = runtime.reasons;
        self.cameras = runtime.cameras;
        self.displays = runtime.displays;
        self.windows = runtime.windows;
        self.permissions = runtime.permissions;
        for source in &mut self.sources {
            let live = runtime.sources.get(&source.id).cloned().unwrap_or_default();
            source.status = live.status;
            source.message = live.message;
            source.width = live.width;
            source.height = live.height;
        }
    }
}

fn in_unit(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

pub(crate) fn rect_is_valid(rect: &Rect) -> bool {
    in_unit(rect.x) && in_unit(rect.y) && in_unit(rect.w) && in_unit(rect.h) && rect.w > 0.0 && rect.h > 0.0
}

pub(crate) fn crop_is_valid(crop: &Crop) -> bool {
    [crop.left, crop.top, crop.right, crop.bottom].into_iter().all(in_unit)
        && crop.left + crop.right < 1.0
        && crop.top + crop.bottom < 1.0
}

pub(crate) fn opacity_is_valid(opacity: f32) -> bool {
    in_unit(opacity)
}

/// The color in lowercase, if it is `#rrggbb`.
pub(crate) fn normalized_color(color: &str) -> Option<String> {
    let digits = color.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| color.to_ascii_lowercase())
}

pub(crate) fn image_dimensions_are_valid(image: &ImageInfo) -> bool {
    image.width > 0 && image.height > 0
}
