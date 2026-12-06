//! Camera capture with AVFoundation, delivering IOSurface-backed BGRA frames.

use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;

use platform::video::{FrameCallback, Permission, VideoDevice, VideoSourceHandle};
use platform::{PlatformError, Result};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput,
    AVCaptureSession, AVCaptureSessionPreset1920x1080, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::pixel_buffer::PixelBuffer;

const TRANSPORT_VIRTUAL: i32 = 0x7669_7274;

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut AnyObject;
    fn dispatch_release(object: *mut AnyObject);
}

/// A serial dispatch queue. AVFoundation needs one for sample buffer callbacks, and the only
/// typed wrapper for it lives in a crate outside the approved set.
struct SerialQueue(NonNull<AnyObject>);

// SAFETY: dispatch queues are thread safe objects.
unsafe impl Send for SerialQueue {}

impl SerialQueue {
    fn new(label: &str) -> Result<Self> {
        let label = CString::new(label).map_err(|_| PlatformError::Failed("bad queue label".into()))?;
        // SAFETY: `label` is a valid C string and a null attribute makes a serial queue.
        let raw = unsafe { dispatch_queue_create(label.as_ptr(), std::ptr::null()) };
        NonNull::new(raw).map(Self).ok_or_else(|| PlatformError::Failed("dispatch_queue_create failed".into()))
    }

    fn as_ptr(&self) -> *mut AnyObject {
        self.0.as_ptr()
    }
}

impl Drop for SerialQueue {
    fn drop(&mut self) {
        // SAFETY: the queue was created with +1 retain count by `new` and is released once.
        unsafe { dispatch_release(self.0.as_ptr()) };
    }
}

pub struct DelegateIvars {
    callback: FrameCallback,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "AppCameraSampleDelegate"]
    #[ivars = DelegateIvars]
    struct CameraDelegate;

    unsafe impl NSObjectProtocol for CameraDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for CameraDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            // SAFETY: the sample buffer is valid for the duration of the callback.
            let Some(image) = (unsafe { sample.image_buffer() }) else { return };
            let buffer = PixelBuffer(image);
            if buffer.is_bgra() {
                (self.ivars().callback)(buffer.into_native());
            }
        }
    }
);

impl CameraDelegate {
    fn new(callback: FrameCallback) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars { callback });
        // SAFETY: NSObject's init has no preconditions.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct CameraCapture {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    _delegate: Retained<CameraDelegate>,
    _queue: SerialQueue,
}

// SAFETY: AVCaptureSession is documented thread safe for start and stop; the other members are
// only kept alive here.
unsafe impl Send for CameraCapture {}

impl VideoSourceHandle for CameraCapture {}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        // SAFETY: stops the session this value started and detaches the delegate before it is released.
        unsafe {
            self.session.stopRunning();
            let none: *const AnyObject = std::ptr::null();
            let _: () = msg_send![&*self.output, setSampleBufferDelegate: none, queue: none];
        }
    }
}

pub fn permission() -> Permission {
    let Some(media) = (unsafe { AVMediaTypeVideo }) else { return Permission::NotDetermined };
    // SAFETY: `media` is the documented video media type constant.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
        AVAuthorizationStatus::Authorized => Permission::Granted,
        AVAuthorizationStatus::NotDetermined => Permission::NotDetermined,
        _ => Permission::Denied,
    }
}

pub fn request_permission() -> Permission {
    if permission() != Permission::NotDetermined {
        return permission();
    }
    let Some(media) = (unsafe { AVMediaTypeVideo }) else { return Permission::NotDetermined };
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let handler = block2::RcBlock::new(move |granted: objc2::runtime::Bool| {
        let _ = tx.send(granted.as_bool());
    });
    // SAFETY: `media` is the video media type and the block lives until it is called.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &handler) };
    let _ = rx.recv_timeout(std::time::Duration::from_secs(120));
    permission()
}

pub fn list() -> Vec<VideoDevice> {
    let Some(media) = (unsafe { AVMediaTypeVideo }) else { return Vec::new() };
    // SAFETY: plain query of the capture device list.
    #[allow(deprecated)]
    let devices = unsafe { AVCaptureDevice::devicesWithMediaType(media) };
    devices
        .iter()
        .map(|d| {
            // SAFETY: property reads on a live device object.
            unsafe {
                VideoDevice {
                    uid: d.uniqueID().to_string(),
                    name: d.localizedName().to_string(),
                    is_virtual: d.transportType() == TRANSPORT_VIRTUAL,
                }
            }
        })
        .collect()
}

pub fn open(uid: Option<&str>, callback: FrameCallback) -> Result<Box<dyn VideoSourceHandle>> {
    match permission() {
        Permission::Granted => {}
        Permission::NotDetermined => {
            return Err(PlatformError::Failed("Camera permission has not been requested yet".into()));
        }
        Permission::Denied => {
            return Err(PlatformError::Failed(
                "Camera permission is missing: allow this app in System Settings > Privacy & Security > Camera".into(),
            ));
        }
    }

    let devices = list();
    let chosen = match uid {
        Some(uid) => devices.iter().find(|d| d.uid == uid),
        None => devices.iter().find(|d| !d.is_virtual).or(devices.first()),
    }
    .ok_or_else(|| PlatformError::NotFound(uid.unwrap_or("any camera").to_string()))?;

    let unique_id = NSString::from_str(&chosen.uid);
    // SAFETY: plain lookup by unique id.
    let device = unsafe { AVCaptureDevice::deviceWithUniqueID(&unique_id) }
        .ok_or_else(|| PlatformError::NotFound(chosen.uid.clone()))?;
    // SAFETY: the device is a live capture device.
    let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
        .map_err(|e| PlatformError::Failed(format!("camera input: {}", e.localizedDescription())))?;

    // SAFETY: all calls below follow the documented AVCaptureSession configuration sequence on
    // objects this function owns.
    unsafe {
        let session = AVCaptureSession::new();
        session.beginConfiguration();
        if session.canSetSessionPreset(AVCaptureSessionPreset1920x1080) {
            session.setSessionPreset(AVCaptureSessionPreset1920x1080);
        }
        if !session.canAddInput(&input) {
            return Err(PlatformError::Failed("camera input cannot be added".into()));
        }
        session.addInput(&input);

        let output = AVCaptureVideoDataOutput::new();
        // kCVPixelBufferPixelFormatTypeKey is a CFString constant, toll-free bridged to NSString.
        let key: &NSString = &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString);
        let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let settings: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_retained_objects(&[key], &[Retained::cast_unchecked::<AnyObject>(format)]);
        output.setVideoSettings(Some(&settings));
        output.setAlwaysDiscardsLateVideoFrames(true);
        if !session.canAddOutput(&output) {
            return Err(PlatformError::Failed("camera output cannot be added".into()));
        }
        session.addOutput(&output);

        let delegate = CameraDelegate::new(callback);
        let queue = SerialQueue::new("video.camera")?;
        let proto: &ProtocolObject<dyn AVCaptureVideoDataOutputSampleBufferDelegate> = ProtocolObject::from_ref(&*delegate);
        let queue_ptr: *mut AnyObject = queue.as_ptr();
        let _: () = msg_send![&*output, setSampleBufferDelegate: proto, queue: queue_ptr];
        session.commitConfiguration();
        session.startRunning();
        Ok(Box::new(CameraCapture { session, output, _delegate: delegate, _queue: queue }))
    }
}
