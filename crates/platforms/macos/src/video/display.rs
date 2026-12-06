//! Display capture with ScreenCaptureKit, delivering IOSurface-backed BGRA frames.

use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use platform::video::{DisplayInfo, FrameCallback, Permission, VideoSourceHandle};
use platform::{PlatformError, Result};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_graphics::{CGMainDisplayID, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamOutput,
    SCStreamOutputType, SCWindow,
};

use super::pixel_buffer::PixelBuffer;

const CONTENT_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Handed<T>(pub(super) T);

// SAFETY: the wrapped ScreenCaptureKit snapshot is immutable and is only used by the one thread
// that receives it through the channel.
unsafe impl<T> Send for Handed<T> {}

pub fn permission() -> Permission {
    if CGPreflightScreenCaptureAccess() {
        Permission::Granted
    } else {
        // macOS does not say "not determined" for screen recording; a denied state and a
        // never asked state look the same.
        Permission::Denied
    }
}

pub fn request_permission() -> bool {
    CGRequestScreenCaptureAccess()
}

pub(super) fn missing_permission() -> PlatformError {
    PlatformError::Failed(
        "Screen Recording permission is missing: allow this app in System Settings > Privacy & Security > Screen & System Audio Recording".into(),
    )
}

pub(super) fn shareable_content() -> Result<Retained<SCShareableContent>> {
    if !CGPreflightScreenCaptureAccess() {
        return Err(missing_permission());
    }
    let (tx, rx) = mpsc::channel::<std::result::Result<Handed<Retained<SCShareableContent>>, String>>();
    let handler = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: SCK passes either a valid object or null for each argument.
        let result = match unsafe { Retained::retain(content) } {
            Some(content) => Ok(Handed(content)),
            None => Err(unsafe { error.as_ref() }
                .map(|e| e.localizedDescription().to_string())
                .unwrap_or_else(|| "no shareable content".into())),
        };
        let _ = tx.send(result);
    });
    // SAFETY: the block lives until SCK calls it.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&handler) };
    match rx.recv_timeout(CONTENT_TIMEOUT) {
        Ok(Ok(content)) => Ok(content.0),
        Ok(Err(message)) => Err(PlatformError::Failed(format!("screen content: {message}"))),
        Err(_) => Err(PlatformError::Failed("screen content request timed out".into())),
    }
}

pub fn list() -> Result<Vec<DisplayInfo>> {
    let content = shareable_content()?;
    let main = CGMainDisplayID();
    // SAFETY: property reads on live SCK objects.
    let displays = unsafe { content.displays() };
    Ok(displays
        .iter()
        .map(|d| {
            // SAFETY: as above.
            let (id, width, height) = unsafe { (d.displayID(), d.width(), d.height()) };
            DisplayInfo {
                id,
                name: if id == main { "Main display".to_string() } else { format!("Display {id}") },
                width: u32::try_from(width).unwrap_or(0),
                height: u32::try_from(height).unwrap_or(0),
                is_main: id == main,
            }
        })
        .collect())
}

pub struct OutputIvars {
    callback: FrameCallback,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "AppDisplaySampleOutput"]
    #[ivars = OutputIvars]
    struct DisplayOutput;

    unsafe impl NSObjectProtocol for DisplayOutput {}

    unsafe impl SCStreamOutput for DisplayOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // Idle and blank frames carry no image buffer.
            // SAFETY: the sample buffer is valid for the duration of the callback.
            let Some(image) = (unsafe { sample.image_buffer() }) else { return };
            let buffer = PixelBuffer(image);
            if buffer.is_bgra() {
                (self.ivars().callback)(buffer.into_native());
            }
        }
    }
);

impl DisplayOutput {
    fn new(callback: FrameCallback) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars { callback });
        // SAFETY: NSObject's init has no preconditions.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct DisplayCapture {
    stream: Retained<SCStream>,
    _output: Retained<DisplayOutput>,
}

// SAFETY: SCStream may be stopped from any thread; the other member is only kept alive.
unsafe impl Send for DisplayCapture {}

impl VideoSourceHandle for DisplayCapture {}

impl Drop for DisplayCapture {
    fn drop(&mut self) {
        // SAFETY: stopping a stream that may already have stopped only reports an error, which
        // is ignored here by passing no handler.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

pub fn open(id: Option<u32>, fps: u32, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
    let content = shareable_content()?;
    let wanted = id.unwrap_or_else(|| CGMainDisplayID());
    // SAFETY: property reads on live SCK objects.
    let displays = unsafe { content.displays() };
    let display: Retained<SCDisplay> = displays
        .iter()
        .find(|d| unsafe { d.displayID() } == wanted)
        .ok_or_else(|| PlatformError::NotFound(format!("display {wanted}")))?;

    // The app's own windows (the output window) would otherwise feed back into the picture.
    // Excluding the application also covers windows opened after the stream started, as long as
    // ScreenCaptureKit lists the app, which it does once the app has a window.
    let own_pid = i32::try_from(std::process::id()).unwrap_or(-1);
    // SAFETY: as above.
    let apps = unsafe { content.applications() };
    let own: Vec<Retained<SCRunningApplication>> =
        apps.iter().filter(|app| unsafe { app.processID() } == own_pid).collect();
    let excluded = NSArray::from_retained_slice(&own);
    let no_windows: Retained<NSArray<SCWindow>> = NSArray::new();

    // SAFETY: the display and application objects come from the snapshot above.
    let filter = unsafe {
        SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            &display,
            &excluded,
            &no_windows,
        )
    };

    // SAFETY: configuration setters on a configuration this function owns.
    let config = unsafe {
        let scale = f64::from(filter.pointPixelScale()).max(1.0);
        let config = SCStreamConfiguration::new();
        config.setWidth((display.width() as f64 * scale) as usize);
        config.setHeight((display.height() as f64 * scale) as usize);
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        config.setShowsCursor(true);
        config.setQueueDepth(4);
        config.setMinimumFrameInterval(CMTime {
            value: 1,
            timescale: i32::try_from(fps.max(1)).unwrap_or(30),
            flags: CMTimeFlags::Valid,
            epoch: 0,
        });
        config
    };

    // SAFETY: filter and configuration are valid; no delegate is needed.
    let stream = unsafe { SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, None) };
    let output = DisplayOutput::new(callback);
    let proto: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*output);
    // SAFETY: a nil queue makes SCK deliver on its default queue.
    unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(proto, SCStreamOutputType::Screen, None) }
        .map_err(|e| PlatformError::Failed(format!("screen output: {}", e.localizedDescription())))?;

    let (tx, rx) = mpsc::channel::<Option<String>>();
    let started = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: SCK passes a valid error or null.
        let message = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.send(message);
    });
    // SAFETY: the block lives until SCK calls it.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&started)) };
    match rx.recv_timeout(START_TIMEOUT) {
        Ok(None) => Ok(Box::new(DisplayCapture { stream, _output: output })),
        Ok(Some(message)) => Err(PlatformError::Failed(format!("screen capture: {message}"))),
        Err(_) => Err(PlatformError::Failed("screen capture start timed out".into())),
    }
}
