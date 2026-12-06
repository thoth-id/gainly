//! Single window capture with ScreenCaptureKit, delivering IOSurface-backed BGRA frames.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use platform::sync::lock;
use platform::video::{FrameCallback, VideoSourceHandle, WindowInfo, WindowTarget, find_window};
use platform::{PlatformError, Result};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::NSError;
use objc2_screen_capture_kit::{
    SCContentFilter, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType, SCWindow,
};

use super::display::{START_TIMEOUT, shareable_content};
use super::pixel_buffer::PixelBuffer;

/// Windows smaller than this are tooltips, handles and other fragments.
const MIN_SIDE: f64 = 64.0;

/// Owners of the menu bar, the desktop and other system surfaces that are not app windows.
const SYSTEM_BUNDLES: [&str; 5] = [
    "com.apple.dock",
    "com.apple.controlcenter",
    "com.apple.notificationcenterui",
    "com.apple.WindowManager",
    "com.apple.accessibility.universalAccessAuthWarn",
];
const SYSTEM_APPS: [&str; 3] = ["Window Server", "Dock", "universalAccessAuthWarn"];

fn describe(window: &SCWindow, own_pid: i32) -> Option<WindowInfo> {
    // SAFETY: property reads on a live SCK object.
    unsafe {
        if !window.isOnScreen() || window.windowLayer() != 0 {
            return None;
        }
        let title = window.title().map(|t| t.to_string()).filter(|t| !t.is_empty())?;
        let frame = window.frame();
        if frame.size.width < MIN_SIDE || frame.size.height < MIN_SIDE {
            return None;
        }
        let app = window.owningApplication()?;
        if app.processID() == own_pid {
            return None;
        }
        let app_name = app.applicationName().to_string();
        let bundle_id = Some(app.bundleIdentifier().to_string()).filter(|b| !b.is_empty());
        let system = bundle_id.as_deref().is_some_and(|b| SYSTEM_BUNDLES.contains(&b)) || SYSTEM_APPS.contains(&app_name.as_str());
        if system {
            return None;
        }
        Some(WindowInfo {
            id: window.windowID(),
            bundle_id,
            app_name,
            title,
            width: frame.size.width as u32,
            height: frame.size.height as u32,
        })
    }
}

fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(-1)
}

pub fn list() -> Result<Vec<WindowInfo>> {
    let content = shareable_content()?;
    let own = own_pid();
    // SAFETY: property read on a live SCK object.
    let windows = unsafe { content.windows() };
    let mut listed: Vec<WindowInfo> = windows.iter().filter_map(|w| describe(&w, own)).collect();
    listed.sort_by(|a, b| a.app_name.cmp(&b.app_name).then_with(|| a.title.cmp(&b.title)).then(a.id.cmp(&b.id)));
    Ok(listed)
}

pub struct OutputIvars {
    callback: FrameCallback,
    failure: Arc<Mutex<Option<String>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "AppWindowSampleOutput"]
    #[ivars = OutputIvars]
    struct WindowOutput;

    unsafe impl NSObjectProtocol for WindowOutput {}

    unsafe impl SCStreamOutput for WindowOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // Idle frames carry no image buffer.
            // SAFETY: the sample buffer is valid for the duration of the callback.
            let Some(image) = (unsafe { sample.image_buffer() }) else { return };
            let buffer = PixelBuffer(image);
            if buffer.is_bgra() {
                (self.ivars().callback)(buffer.into_native());
            }
        }
    }

    unsafe impl SCStreamDelegate for WindowOutput {
        #[unsafe(method(stream:didStopWithError:))]
        fn stream_did_stop(&self, _stream: &SCStream, error: &NSError) {
            *lock(&self.ivars().failure) = Some(format!("window capture stopped: {}", error.localizedDescription()));
        }
    }
);

impl WindowOutput {
    fn new(callback: FrameCallback, failure: Arc<Mutex<Option<String>>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars { callback, failure });
        // SAFETY: NSObject's init has no preconditions.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct WindowCapture {
    stream: Retained<SCStream>,
    _output: Retained<WindowOutput>,
    failure: Arc<Mutex<Option<String>>>,
}

// SAFETY: SCStream may be stopped from any thread; the other members are only kept alive or
// behind a mutex.
unsafe impl Send for WindowCapture {}

impl VideoSourceHandle for WindowCapture {
    fn failure(&self) -> Option<String> {
        lock(&self.failure).clone()
    }
}

impl Drop for WindowCapture {
    fn drop(&mut self) {
        // SAFETY: stopping a stream that may already have stopped only reports an error, which
        // is ignored here by passing no handler.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

pub fn open(target: &WindowTarget, fps: u32, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
    let content = shareable_content()?;
    let own = own_pid();
    // SAFETY: property read on a live SCK object.
    let windows = unsafe { content.windows() };
    let candidates: Vec<(WindowInfo, Retained<SCWindow>)> =
        windows.iter().filter_map(|w| describe(&w, own).map(|info| (info, w))).collect();
    let infos: Vec<WindowInfo> = candidates.iter().map(|(info, _)| info.clone()).collect();
    let picked = find_window(&infos, target)
        .and_then(|found| candidates.iter().find(|(info, _)| info.id == found.id))
        .ok_or_else(|| PlatformError::Failed(format!("window not found: {}", target.label())))?;
    let window = &picked.1;

    // SAFETY: the window object comes from the snapshot above.
    let filter = unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window) };

    // SAFETY: configuration setters on a configuration this function owns.
    let config = unsafe {
        let scale = f64::from(filter.pointPixelScale()).max(1.0);
        let frame = window.frame();
        let config = SCStreamConfiguration::new();
        config.setWidth((frame.size.width * scale).ceil() as usize);
        config.setHeight((frame.size.height * scale).ceil() as usize);
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        config.setShowsCursor(true);
        config.setIgnoreShadowsSingleWindow(true);
        config.setQueueDepth(4);
        config.setMinimumFrameInterval(CMTime {
            value: 1,
            timescale: i32::try_from(fps.max(1)).unwrap_or(30),
            flags: CMTimeFlags::Valid,
            epoch: 0,
        });
        config
    };

    let failure = Arc::new(Mutex::new(None));
    let output = WindowOutput::new(callback, failure.clone());
    let delegate: &ProtocolObject<dyn SCStreamDelegate> = ProtocolObject::from_ref(&*output);
    // SAFETY: filter and configuration are valid; the delegate is kept alive by the capture.
    let stream =
        unsafe { SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, Some(delegate)) };
    let proto: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*output);
    // SAFETY: a nil queue makes SCK deliver on its default queue.
    unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(proto, SCStreamOutputType::Screen, None) }
        .map_err(|e| PlatformError::Failed(format!("window output: {}", e.localizedDescription())))?;

    let (tx, rx) = mpsc::channel::<Option<String>>();
    let started = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: SCK passes a valid error or null.
        let message = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.send(message);
    });
    // SAFETY: the block lives until SCK calls it.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&started)) };
    match rx.recv_timeout(START_TIMEOUT) {
        Ok(None) => Ok(Box::new(WindowCapture { stream, _output: output, failure })),
        Ok(Some(message)) => Err(PlatformError::Failed(format!("window capture: {message}"))),
        Err(_) => Err(PlatformError::Failed("window capture start timed out".into())),
    }
}
