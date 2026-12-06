//! ImageIO: PNG and JPEG decode for image sources, JPEG and PNG encode for previews.

use std::ffi::c_void;

use platform::video::{DecodedImage, ImageDecoder, JpegEncoder, NativeFrame};
use platform::{PlatformError, Result};
use objc2_core_foundation::{CFData, CFDictionary, CFMutableData, CFNumber, CGPoint, CGRect, CGSize, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage,
    CGImageAlphaInfo, CGInterpolationQuality,
};
use objc2_core_video::{CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVReturnSuccess};
use objc2_image_io::{CGImageDestination, CGImageSource, kCGImageDestinationLossyCompressionQuality};

use super::pixel_buffer::pixel_buffer;

#[derive(Default)]
pub struct MacImageCodec;

impl MacImageCodec {
    pub fn new() -> Self {
        Self
    }

    pub fn encode_png(&self, frame: &NativeFrame, max_width: u32) -> Result<Vec<u8>> {
        encode(frame, max_width, "public.png", None)
    }
}

fn failed(message: &str) -> PlatformError {
    PlatformError::Failed(message.to_string())
}

fn color_space() -> Result<CFRetained<CGColorSpace>> {
    CGColorSpace::new_device_rgb().ok_or_else(|| failed("no RGB color space"))
}

/// BGRA in memory, alpha first and ignored.
fn bgra_info() -> u32 {
    CGImageAlphaInfo::NoneSkipFirst.0 | 2 << 12
}

/// RGBA in memory with premultiplied alpha.
fn rgba_info() -> u32 {
    CGImageAlphaInfo::PremultipliedLast.0
}

fn full_rect(width: usize, height: usize) -> CGRect {
    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64, height as f64))
}

fn bitmap_context(data: *mut c_void, width: usize, height: usize, row: usize, info: u32) -> Result<CFRetained<CGContext>> {
    let space = color_space()?;
    // SAFETY: `data` is either null (CoreGraphics allocates) or points to at least
    // `row * height` writable bytes that outlive the context; every caller upholds this.
    unsafe { CGBitmapContextCreate(data, width, height, 8, row, Some(&space), info) }
        .ok_or_else(|| failed("CGBitmapContextCreate failed"))
}

impl ImageDecoder for MacImageCodec {
    fn decode(&self, bytes: &[u8]) -> Result<DecodedImage> {
        let data = CFData::from_bytes(bytes);
        // SAFETY: no options are passed.
        let source = unsafe { CGImageSource::with_data(&data, None) }.ok_or_else(|| failed("not an image"))?;
        // SAFETY: index 0 exists for any decodable image; no options are passed.
        let image = unsafe { source.image_at_index(0, None) }.ok_or_else(|| failed("image decode failed"))?;
        let width = CGImage::width(Some(&image));
        let height = CGImage::height(Some(&image));
        if width == 0 || height == 0 {
            return Err(failed("empty image"));
        }
        let row = width * 4;
        let mut pixels = vec![0u8; row * height];
        let context = bitmap_context(pixels.as_mut_ptr().cast(), width, height, row, rgba_info())?;
        CGContext::draw_image(Some(&context), full_rect(width, height), Some(&image));
        drop(context);
        for px in pixels.chunks_exact_mut(4) {
            let a = u32::from(px[3]);
            if a != 0 && a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Ok(DecodedImage {
            width: u32::try_from(width).map_err(|_| failed("image too wide"))?,
            height: u32::try_from(height).map_err(|_| failed("image too tall"))?,
            rgba: pixels,
        })
    }
}

impl JpegEncoder for MacImageCodec {
    fn encode_jpeg(&self, frame: &NativeFrame, max_width: u32, quality: f32) -> Result<Vec<u8>> {
        encode(frame, max_width, "public.jpeg", Some(quality))
    }
}

fn encode(frame: &NativeFrame, max_width: u32, uti: &str, quality: Option<f32>) -> Result<Vec<u8>> {
    let buffer = pixel_buffer(frame)?;
    let (src_w, src_h) = (buffer.width() as usize, buffer.height() as usize);
    if src_w == 0 || src_h == 0 || !buffer.is_bgra() {
        return Err(failed("frame is not a BGRA image"));
    }
    let width = src_w.min(max_width.max(1) as usize);
    let height = (src_h * width / src_w).max(1);

    // SAFETY: the buffer is valid and the lock is paired with the unlock below.
    let locked = unsafe { CVPixelBufferLockBaseAddress(&buffer.0, CVPixelBufferLockFlags::ReadOnly) };
    if locked != kCVReturnSuccess {
        return Err(failed("could not lock the frame"));
    }
    let scaled = scale_locked(buffer, src_w, src_h, width, height);
    // SAFETY: balances the successful lock above.
    unsafe { CVPixelBufferUnlockBaseAddress(&buffer.0, CVPixelBufferLockFlags::ReadOnly) };
    let image = scaled?;

    let out = CFMutableData::new(None, 0).ok_or_else(|| failed("no memory for the image"))?;
    let kind = CFString::from_str(uti);
    let options = quality.map(|q| {
        let value = CFNumber::new_f64(f64::from(q.clamp(0.0, 1.0)));
        // SAFETY: valid immortal CFString constant exported by ImageIO.
        let key = unsafe { kCGImageDestinationLossyCompressionQuality };
        CFDictionary::<CFType, CFType>::from_slices(&[key.as_ref()], &[value.as_ref()])
    });
    // SAFETY: `out` is a valid mutable data object and the options hold valid CF types.
    let destination = unsafe { CGImageDestination::with_data(&out, &kind, 1, None) }
        .ok_or_else(|| failed("no image encoder"))?;
    // SAFETY: `image` is a valid CGImage and the options dictionary has the documented key types.
    unsafe { destination.add_image(&image, options.as_deref().map(|d| d.as_opaque())) };
    // SAFETY: one image was added as declared at creation.
    if !unsafe { destination.finalize() } {
        return Err(failed("image encode failed"));
    }
    Ok(CFData::to_vec(&out))
}

/// Draws the locked frame into a context of the target size (a single GPU-free CPU resample,
/// preview path only).
fn scale_locked(
    buffer: &super::pixel_buffer::PixelBuffer,
    src_w: usize,
    src_h: usize,
    width: usize,
    height: usize,
) -> Result<CFRetained<CGImage>> {
    let base = CVPixelBufferGetBaseAddress(&buffer.0);
    if base.is_null() {
        return Err(failed("frame has no base address"));
    }
    let row = CVPixelBufferGetBytesPerRow(&buffer.0);
    // SAFETY: the buffer is locked by the caller, so `base` points to `row * src_h` readable
    // bytes; CoreGraphics only reads from a context we draw from, and the context is dropped
    // before the caller unlocks.
    let source = bitmap_context(base, src_w, src_h, row, bgra_info())?;
    let source_image = CGBitmapContextCreateImage(Some(&source)).ok_or_else(|| failed("could not wrap the frame"))?;
    let target = bitmap_context(std::ptr::null_mut(), width, height, 0, bgra_info())?;
    CGContext::set_interpolation_quality(Some(&target), CGInterpolationQuality::High);
    CGContext::draw_image(
        Some(&target),
        full_rect(width, height),
        Some(&source_image),
    );
    CGBitmapContextCreateImage(Some(&target)).ok_or_else(|| failed("could not read the scaled frame"))
}
