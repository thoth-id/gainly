//! GPU interop. This is the one place the platform traits name wgpu types: the video crate draws
//! with wgpu and each OS shares its native frames with it.

use crate::video::NativeFrame;

use crate::Result;

pub struct OutputTarget {
    pub texture: wgpu::Texture,
    pub frame: NativeFrame,
}

/// Receives each output frame on the clock thread. Must not block: return `false` when busy and
/// the frame is dropped for this consumer.
pub trait FrameSink: Send + Sync {
    fn offer(&self, frame: &NativeFrame) -> bool;
}

pub trait GpuInterop: Send + Sync {
    fn backends(&self) -> wgpu::Backends;

    /// Wraps a captured frame as a texture without copying its pixels. The texture keeps the
    /// frame alive.
    fn import(&self, device: &wgpu::Device, frame: &NativeFrame) -> Result<wgpu::Texture>;

    /// Takes a `TARGET_FORMAT` target of the given size from a pool. `None` when every pooled
    /// buffer is still held by a consumer, so the caller drops the frame.
    fn acquire_target(&self, device: &wgpu::Device, width: u32, height: u32) -> Result<Option<OutputTarget>>;
}
