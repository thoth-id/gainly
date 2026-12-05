//! Video platform traits (ADR-0001, ADR-0010). Capture and image codecs sit behind these; the
//! compositor in `video` only sees opaque native frames.

use std::any::Any;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::Result;
use crate::sync::lock;

/// A GPU-resident video frame owned by the platform (an IOSurface-backed pixel buffer on macOS).
/// Cloning shares the frame; the platform buffer is released with the last clone.
#[derive(Clone)]
pub struct NativeFrame {
    inner: Arc<dyn Any + Send + Sync>,
    width: u32,
    height: u32,
}

impl NativeFrame {
    pub fn new<T: Any + Send + Sync>(inner: T, width: u32, height: u32) -> Self {
        Self { inner: Arc::new(inner), width, height }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn downcast_ref<T: Any>(&self) -> Option<&T> {
        self.inner.downcast_ref::<T>()
    }
}

impl std::fmt::Debug for NativeFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NativeFrame({}x{})", self.width, self.height)
    }
}

/// Newest frame of a source. A capture callback stores, the compositor takes; an unread frame
/// is replaced, so a slow reader never queues frames.
#[derive(Default)]
pub struct LatestFrame {
    state: Mutex<SlotState>,
}

#[derive(Default)]
struct SlotState {
    frame: Option<NativeFrame>,
    stored_at: Option<Instant>,
    unread: bool,
    delivered: u64,
}

impl LatestFrame {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn store(&self, frame: NativeFrame) {
        let mut state = lock(&self.state);
        state.frame = Some(frame);
        state.stored_at = Some(Instant::now());
        state.unread = true;
        state.delivered += 1;
    }

    pub fn take_new(&self) -> Option<(NativeFrame, Instant)> {
        let mut state = lock(&self.state);
        if !state.unread {
            return None;
        }
        state.unread = false;
        Some((state.frame.clone()?, state.stored_at?))
    }

    pub fn latest_size(&self) -> Option<(u32, u32)> {
        lock(&self.state).frame.as_ref().map(|f| (f.width(), f.height()))
    }

    pub fn delivered(&self) -> u64 {
        lock(&self.state).delivered
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoDevice {
    pub uid: String,
    pub name: String,
    pub is_virtual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_main: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u32,
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

/// What to capture as a window: the app and the title it had when the source was set up.
/// Window ids change on every launch, so the target is matched against the current list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTarget {
    /// `None` when the app has no bundle id; then `app_name` identifies it.
    pub bundle_id: Option<String>,
    pub app_name: String,
    /// `None`: the app's largest window.
    pub title: Option<String>,
}

impl WindowTarget {
    pub fn label(&self) -> String {
        match &self.title {
            Some(title) => format!("{} - {}", self.app_name, title),
            None => self.app_name.clone(),
        }
    }
}

/// The window to capture: the app's window with exactly the saved title, else one whose title
/// contains it, else the app's largest window.
pub fn find_window<'a>(windows: &'a [WindowInfo], target: &WindowTarget) -> Option<&'a WindowInfo> {
    let of_app = |w: &&WindowInfo| match &target.bundle_id {
        Some(bundle_id) => w.bundle_id.as_deref() == Some(bundle_id.as_str()),
        None => w.bundle_id.is_none() && w.app_name == target.app_name,
    };
    let largest = |candidates: Vec<&'a WindowInfo>| {
        candidates.into_iter().max_by_key(|w| (u64::from(w.width) * u64::from(w.height), std::cmp::Reverse(w.id)))
    };
    let app_windows: Vec<&WindowInfo> = windows.iter().filter(of_app).collect();
    if let Some(title) = &target.title {
        if let Some(exact) = app_windows.iter().find(|w| &w.title == title) {
            return Some(exact);
        }
        let containing: Vec<&WindowInfo> = app_windows.iter().copied().filter(|w| w.title.contains(title.as_str())).collect();
        if !containing.is_empty() {
            return largest(containing);
        }
    }
    largest(app_windows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Denied,
    NotDetermined,
}

/// Receives each captured frame on a capture thread. Must return quickly.
pub type FrameCallback = Arc<dyn Fn(NativeFrame) + Send + Sync>;

pub trait VideoSourceHandle: Send {
    /// Why the capture stopped by itself, such as a closed window. `None` while it runs.
    fn failure(&self) -> Option<String> {
        None
    }
}

pub trait VideoCapture: Send + Sync {
    fn cameras(&self) -> Vec<VideoDevice>;

    fn displays(&self) -> Result<Vec<DisplayInfo>>;

    fn windows(&self) -> Result<Vec<WindowInfo>>;

    fn camera_permission(&self) -> Permission;

    /// Never prompts.
    fn screen_permission(&self) -> Permission;

    /// Shows the system prompt when the status is `NotDetermined`; returns the new status.
    fn request_camera_permission(&self) -> Permission;

    /// Shows the system prompt; returns whether access is granted now.
    fn request_screen_permission(&self) -> bool;

    /// `None` opens the first real camera. Fails fast when permission is missing.
    fn open_camera(&self, uid: Option<&str>, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>>;

    /// `None` opens the main display. Excludes this app's own windows. Fails fast when
    /// permission is missing.
    fn open_display(&self, id: Option<u32>, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>>;

    /// Captures the window that `find_window` picks for the target. Fails with "window not found"
    /// when the app has no window, so the caller can try again later. Fails fast when permission is
    /// missing.
    fn open_window(&self, target: &WindowTarget, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>>;
}

/// Decoded pixels, 8 bits per channel, straight (not premultiplied) alpha, row-major, no padding.
#[derive(Clone, Debug)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub trait ImageDecoder: Send + Sync {
    fn decode(&self, bytes: &[u8]) -> Result<DecodedImage>;
}

pub trait JpegEncoder: Send + Sync {
    /// Scales the frame down to `max_width` (never up) and encodes it. `quality` is 0.0..1.0.
    fn encode_jpeg(&self, frame: &NativeFrame, max_width: u32, quality: f32) -> Result<Vec<u8>>;
}

/// A window that shows the output and can be shared as a screen (ADR-0011).
pub trait OutputWindow: Send + Sync {
    fn set_open(&self, open: bool);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u32, bundle: Option<&str>, app: &str, title: &str, width: u32, height: u32) -> WindowInfo {
        WindowInfo { id, bundle_id: bundle.map(str::to_string), app_name: app.to_string(), title: title.to_string(), width, height }
    }

    fn target(bundle: Option<&str>, app: &str, title: Option<&str>) -> WindowTarget {
        WindowTarget { bundle_id: bundle.map(str::to_string), app_name: app.to_string(), title: title.map(str::to_string) }
    }

    fn windows() -> Vec<WindowInfo> {
        vec![
            window(1, Some("com.apple.Terminal"), "Terminal", "build", 800, 600),
            window(2, Some("com.apple.Terminal"), "Terminal", "server - zsh", 1200, 700),
            window(3, Some("com.apple.finder"), "Finder", "Downloads", 900, 500),
            window(4, None, "Tool", "Main", 400, 300),
        ]
    }

    #[test]
    fn an_exact_title_wins() {
        let list = windows();
        assert_eq!(find_window(&list, &target(Some("com.apple.Terminal"), "Terminal", Some("build"))).unwrap().id, 1);
    }

    #[test]
    fn a_title_that_changed_matches_by_containment() {
        let list = windows();
        assert_eq!(find_window(&list, &target(Some("com.apple.Terminal"), "Terminal", Some("server"))).unwrap().id, 2);
    }

    #[test]
    fn the_largest_window_of_the_app_is_the_fallback() {
        let list = windows();
        assert_eq!(find_window(&list, &target(Some("com.apple.Terminal"), "Terminal", Some("gone"))).unwrap().id, 2);
        assert_eq!(find_window(&list, &target(Some("com.apple.Terminal"), "Terminal", None)).unwrap().id, 2);
    }

    #[test]
    fn the_bundle_id_decides_the_app_and_the_name_is_used_without_one() {
        let list = windows();
        assert_eq!(find_window(&list, &target(Some("com.apple.finder"), "Renamed", Some("Downloads"))).unwrap().id, 3);
        assert_eq!(find_window(&list, &target(None, "Tool", Some("Main"))).unwrap().id, 4);
        assert!(find_window(&list, &target(None, "Terminal", Some("build"))).is_none());
    }

    #[test]
    fn no_window_of_the_app_is_no_match() {
        let list = windows();
        assert!(find_window(&list, &target(Some("com.apple.Notes"), "Notes", Some("Ideas"))).is_none());
        assert!(find_window(&[], &target(None, "Tool", None)).is_none());
    }

    #[test]
    fn the_label_names_app_and_title() {
        assert_eq!(target(None, "Notes", Some("Ideas")).label(), "Notes - Ideas");
        assert_eq!(target(None, "Notes", None).label(), "Notes");
    }
}
