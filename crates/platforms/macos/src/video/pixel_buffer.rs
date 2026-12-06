//! The native frame type on macOS: a retained, IOSurface-backed `CVPixelBuffer`.

use std::ptr::NonNull;

use platform::PlatformError;
use platform::video::NativeFrame;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetIOSurface, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, kCVPixelFormatType_32BGRA,
};
use objc2_io_surface::IOSurfaceRef;

/// Wrapper so the buffer can cross threads: Core Video pixel buffers are reference counted
/// atomically and immutable once delivered.
pub struct PixelBuffer(pub CFRetained<CVPixelBuffer>);

// SAFETY: CVPixelBuffer retain/release is thread safe, and a buffer is only written by the GPU
// or the capture pipeline that produced it before it is handed out.
unsafe impl Send for PixelBuffer {}
// SAFETY: same invariant as `Send`; this wrapper exposes only reads of buffer metadata and the
// IOSurface reference.
unsafe impl Sync for PixelBuffer {}

impl PixelBuffer {
    pub fn width(&self) -> u32 {
        u32::try_from(CVPixelBufferGetWidth(&self.0)).unwrap_or(u32::MAX)
    }

    pub fn height(&self) -> u32 {
        u32::try_from(CVPixelBufferGetHeight(&self.0)).unwrap_or(u32::MAX)
    }

    pub fn io_surface(&self) -> Option<CFRetained<IOSurfaceRef>> {
        CVPixelBufferGetIOSurface(Some(&self.0))
    }

    pub fn is_bgra(&self) -> bool {
        CVPixelBufferGetPixelFormatType(&self.0) == kCVPixelFormatType_32BGRA
    }

    /// Takes ownership of a buffer that Core Video returned with a +1 reference count.
    ///
    /// # Safety
    /// `raw` must be a valid `CVPixelBufferRef` that the caller owns one reference to.
    pub unsafe fn from_owned(raw: NonNull<CVPixelBuffer>) -> Self {
        // SAFETY: the caller owns one reference, which `from_raw` adopts.
        Self(unsafe { CFRetained::from_raw(raw) })
    }

    pub fn into_native(self) -> NativeFrame {
        let (w, h) = (self.width(), self.height());
        NativeFrame::new(self, w, h)
    }
}

pub fn pixel_buffer(frame: &NativeFrame) -> Result<&PixelBuffer, PlatformError> {
    frame
        .downcast_ref::<PixelBuffer>()
        .ok_or_else(|| PlatformError::Failed("frame was not produced by the macOS capture".into()))
}
