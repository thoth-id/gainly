//! IOSurface to wgpu texture import and the IOSurface-backed output pool (ADR-0010).

use std::ptr::NonNull;
use std::sync::Mutex;

use platform::gpu::{GpuInterop, OutputTarget};
use platform::video::NativeFrame;
use platform::{PlatformError, Result};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferPool, kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferPoolAllocationThresholdKey,
    kCVPixelBufferPoolMinimumBufferCountKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
    kCVReturnSuccess, kCVReturnWouldExceedAllocationThreshold,
};
use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{MTLDevice, MTLPixelFormat, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage};
use wgpu::hal::api::Metal;

use super::pixel_buffer::{PixelBuffer, pixel_buffer};

/// Output buffers the pool may hand out at once. Consumers hold some (the camera sink, the
/// preview slot), the clock holds one while drawing.
const POOL_LIMIT: i32 = 8;
const POOL_MIN: i32 = 3;

struct OutputPool {
    pool: CFRetained<CVPixelBufferPool>,
    width: u32,
    height: u32,
}

// SAFETY: CVPixelBufferPool is documented thread safe.
unsafe impl Send for OutputPool {}

#[derive(Default)]
pub struct MacGpuInterop {
    pool: Mutex<Option<OutputPool>>,
}

impl MacGpuInterop {
    pub fn new() -> Self {
        Self::default()
    }
}

fn gpu_err(message: impl Into<String>) -> PlatformError {
    PlatformError::Failed(format!("gpu: {}", message.into()))
}

fn dictionary(entries: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFType, CFType>> {
    let keys: Vec<&CFType> = entries.iter().map(|(k, _)| AsRef::<CFType>::as_ref(*k)).collect();
    let values: Vec<&CFType> = entries.iter().map(|(_, v)| *v).collect();
    CFDictionary::from_slices(&keys, &values)
}

fn create_pool(width: u32, height: u32) -> Result<OutputPool> {
    let io_surface_props = CFMutableDictionary::<CFType, CFType>::empty();
    let min = CFNumber::new_i32(POOL_MIN);
    let w = CFNumber::new_i32(i32::try_from(width).map_err(|_| gpu_err("width too large"))?);
    let h = CFNumber::new_i32(i32::try_from(height).map_err(|_| gpu_err("height too large"))?);
    let format = CFNumber::new_i32(i32::try_from(kCVPixelFormatType_32BGRA).map_err(|_| gpu_err("format"))?);
    let metal = CFBoolean::new(true);
    // SAFETY: these are valid immortal CFString constants exported by Core Video.
    let (k_min, k_w, k_h, k_format, k_io, k_metal) = unsafe {
        (
            kCVPixelBufferPoolMinimumBufferCountKey,
            kCVPixelBufferWidthKey,
            kCVPixelBufferHeightKey,
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        )
    };
    let pool_attrs = dictionary(&[(k_min, min.as_ref())]);
    let buffer_attrs = dictionary(&[
        (k_w, w.as_ref()),
        (k_h, h.as_ref()),
        (k_format, format.as_ref()),
        (k_io, io_surface_props.as_ref()),
        (k_metal, metal.as_ref()),
    ]);
    let mut out: *mut CVPixelBufferPool = std::ptr::null_mut();
    // SAFETY: both dictionaries are valid CFDictionaries and `out` is a valid out pointer.
    let status = unsafe {
        CVPixelBufferPool::create(None, Some(pool_attrs.as_opaque()), Some(buffer_attrs.as_opaque()), NonNull::from(&mut out))
    };
    let pool = NonNull::new(out).filter(|_| status == kCVReturnSuccess);
    let Some(pool) = pool else {
        return Err(gpu_err(format!("CVPixelBufferPoolCreate failed ({status})")));
    };
    // SAFETY: the create call returned a +1 pool pointer that we adopt.
    let pool = unsafe { CFRetained::from_raw(pool) };
    Ok(OutputPool { pool, width, height })
}

fn metal_device(device: &wgpu::Device) -> Result<Retained<ProtocolObject<dyn MTLDevice>>> {
    // SAFETY: the guard is only used to clone the retained MTLDevice, and the wgpu device was
    // created with the Metal backend only.
    let hal = unsafe { device.as_hal::<Metal>() }.ok_or_else(|| gpu_err("wgpu device is not Metal"))?;
    Ok(hal.raw_device().clone())
}

fn wrap_surface(
    device: &wgpu::Device,
    surface: &IOSurfaceRef,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
    keepalive: Box<dyn FnOnce() + Send + Sync>,
) -> Result<wgpu::Texture> {
    let mtl = metal_device(device)?;
    // SAFETY: plain descriptor construction with valid dimensions.
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            MTLPixelFormat::BGRA8Unorm,
            width as usize,
            height as usize,
            false,
        )
    };
    let mut mtl_usage = MTLTextureUsage::ShaderRead;
    if usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) {
        mtl_usage |= MTLTextureUsage::RenderTarget;
    }
    descriptor.setUsage(mtl_usage);
    let raw = mtl
        .newTextureWithDescriptor_iosurface_plane(&descriptor, surface, 0)
        .ok_or_else(|| gpu_err("MTLTexture from IOSurface failed"))?;

    // SAFETY: `raw` is a 2D BGRA8 texture of exactly width x height, matching the format and
    // extent passed, and `keepalive` holds the IOSurface owner until wgpu drops the texture.
    let hal_texture = unsafe {
        wgpu::hal::metal::Device::texture_from_raw(
            raw,
            wgpu::TextureFormat::Bgra8Unorm,
            MTLTextureType::Type2D,
            1,
            1,
            wgpu::hal::CopyExtent { width, height, depth: 1 },
            Some(keepalive),
        )
    };
    let desc = wgpu::TextureDescriptor {
        label: Some("iosurface"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    };
    let state = if usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) {
        wgpu::TextureUses::COLOR_TARGET
    } else {
        wgpu::TextureUses::RESOURCE
    };
    // SAFETY: the hal texture was created from this device's MTLDevice and matches `desc`.
    Ok(unsafe { device.create_texture_from_hal::<Metal>(hal_texture, &desc, state, true) })
}

impl GpuInterop for MacGpuInterop {
    fn backends(&self) -> wgpu::Backends {
        wgpu::Backends::METAL
    }

    fn import(&self, device: &wgpu::Device, frame: &NativeFrame) -> Result<wgpu::Texture> {
        let buffer = pixel_buffer(frame)?;
        if !buffer.is_bgra() {
            return Err(gpu_err("only BGRA frames can be imported"));
        }
        let surface = buffer.io_surface().ok_or_else(|| gpu_err("frame has no IOSurface"))?;
        let keepalive = frame.clone();
        wrap_surface(
            device,
            &surface,
            buffer.width(),
            buffer.height(),
            wgpu::TextureUsages::TEXTURE_BINDING,
            Box::new(move || drop(keepalive)),
        )
    }

    fn acquire_target(&self, device: &wgpu::Device, width: u32, height: u32) -> Result<Option<OutputTarget>> {
        let mut guard = self.pool.lock().unwrap_or_else(|p| p.into_inner());
        if guard.as_ref().is_none_or(|p| p.width != width || p.height != height) {
            *guard = Some(create_pool(width, height)?);
        }
        let Some(pool) = guard.as_ref() else { return Ok(None) };

        let threshold = CFNumber::new_i32(POOL_LIMIT);
        // SAFETY: valid immortal CFString constant exported by Core Video.
        let key = unsafe { kCVPixelBufferPoolAllocationThresholdKey };
        let aux = dictionary(&[(key, threshold.as_ref())]);
        let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY: the pool and dictionary are valid and `out` is a valid out pointer.
        let status = unsafe {
            CVPixelBufferPool::create_pixel_buffer_with_aux_attributes(
                None,
                &pool.pool,
                Some(aux.as_opaque()),
                NonNull::from(&mut out),
            )
        };
        if status == kCVReturnWouldExceedAllocationThreshold {
            return Ok(None);
        }
        let raw = NonNull::new(out).filter(|_| status == kCVReturnSuccess);
        let Some(raw) = raw else {
            return Err(gpu_err(format!("CVPixelBufferPoolCreatePixelBuffer failed ({status})")));
        };
        // SAFETY: the create call returned a +1 pixel buffer that we adopt.
        let buffer = unsafe { PixelBuffer::from_owned(raw) };
        let surface = buffer.io_surface().ok_or_else(|| gpu_err("pool buffer has no IOSurface"))?;
        let frame = buffer.into_native();
        let keepalive = frame.clone();
        let texture = wrap_surface(
            device,
            &surface,
            width,
            height,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            Box::new(move || drop(keepalive)),
        )?;
        Ok(Some(OutputTarget { texture, frame }))
    }
}
