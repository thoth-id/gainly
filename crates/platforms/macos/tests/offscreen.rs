//! Composites into IOSurface-backed targets and reads the surface back on the CPU.

use std::collections::HashMap;
use std::sync::Arc;

use platform::video::{ImageDecoder, NativeFrame};
use platform_macos::video::{MacGpuInterop, MacImageCodec, PixelBuffer};
use video::compositor::solid_color;
use platform::gpu::GpuInterop;
use video::{Canvas, Compositor, Fit, Gpu, LayerSpec, Rect, RenderPlan, SourceTexture};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};

fn read_pixels(frame: &NativeFrame, points: &[(usize, usize)]) -> Vec<[u8; 4]> {
    let buffer = frame.downcast_ref::<PixelBuffer>().expect("pixel buffer");
    let flags = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: paired with the unlock below.
    assert_eq!(unsafe { CVPixelBufferLockBaseAddress(&buffer.0, flags) }, 0);
    let base = CVPixelBufferGetBaseAddress(&buffer.0).cast::<u8>();
    let row = CVPixelBufferGetBytesPerRow(&buffer.0);
    let out = points
        .iter()
        .map(|&(x, y)| {
            // SAFETY: the buffer is locked and the test points are inside the frame.
            let px = unsafe { std::slice::from_raw_parts(base.add(y * row + x * 4), 4) };
            [px[2], px[1], px[0], px[3]]
        })
        .collect();
    // SAFETY: balances the lock above.
    unsafe { CVPixelBufferUnlockBaseAddress(&buffer.0, flags) };
    out
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

#[test]
fn two_colors_and_a_decoded_image_land_in_an_iosurface() {
    let interop = MacGpuInterop::new();
    let gpu = Gpu::new(interop.backends()).expect("gpu");
    let codec = MacImageCodec::new();
    let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone());
    let canvas = Canvas { width: 320, height: 180 };

    // Pass 1: red with a blue right half, then round-trip it through PNG as the generated image.
    let mut sources: HashMap<String, Arc<SourceTexture>> = HashMap::new();
    sources.insert("red".into(), Arc::new(solid_color(&compositor, [255, 0, 0, 255]).expect("red")));
    sources.insert("blue".into(), Arc::new(solid_color(&compositor, [0, 0, 255, 255]).expect("blue")));
    let mut right = LayerSpec::new("blue");
    right.rect = Rect::new(0.5, 0.0, 0.5, 1.0);
    let plan = RenderPlan::from_layers(canvas, &[LayerSpec::new("red"), right]);
    let first = interop.acquire_target(&gpu.device, canvas.width, canvas.height).expect("target").expect("pool");
    compositor.composite(&plan, &sources, &first.texture).expect("composite");
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let png = codec.encode_png(&first.frame, 320).expect("png");
    assert_eq!(&png[1..4], b"PNG");
    let image = codec.decode(&png).expect("decode");
    assert_eq!((image.width, image.height), (320, 180));
    let texel = |x: usize, y: usize| {
        let i = (y * 320 + x) * 4;
        [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2], image.rgba[i + 3]]
    };
    assert!(close(texel(40, 90), [255, 0, 0, 255]) && close(texel(280, 90), [0, 0, 255, 255]));

    // Pass 2: green background, the image contained in the lower-left quarter, 50% red on top.
    sources.insert("green".into(), Arc::new(solid_color(&compositor, [0, 255, 0, 255]).expect("green")));
    sources.insert("img".into(), Arc::new(compositor.upload_rgba(image.width, image.height, &image.rgba).expect("image")));
    let mut img = LayerSpec::new("img");
    img.rect = Rect::new(0.0, 0.5, 0.5, 0.5);
    img.fit = Fit::Contain;
    let mut veil = LayerSpec::new("red");
    veil.rect = Rect::new(0.5, 0.0, 0.5, 0.5);
    veil.opacity = 0.5;
    let plan = RenderPlan::from_layers(canvas, &[LayerSpec::new("green"), img, veil]);
    let out = interop.acquire_target(&gpu.device, canvas.width, canvas.height).expect("target").expect("pool");
    compositor.composite(&plan, &sources, &out.texture).expect("composite");
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");

    let px = read_pixels(&out.frame, &[(250, 40), (250, 140), (40, 140), (120, 140), (40, 20)]);
    assert!(close(px[0], [128, 128, 0, 255]), "50% red over green: {:?}", px[0]);
    assert!(close(px[1], [0, 255, 0, 255]), "plain green: {:?}", px[1]);
    // The 320x180 image has the canvas aspect, so contain fills the 160x90 quarter: left half red, right half blue.
    assert!(close(px[2], [255, 0, 0, 255]), "image left: {:?}", px[2]);
    assert!(close(px[3], [0, 0, 255, 255]), "image right: {:?}", px[3]);
    assert!(close(px[4], [0, 255, 0, 255]), "green above image: {:?}", px[4]);
}

#[test]
fn imported_iosurface_frames_are_sampled_without_a_copy() {
    let interop = MacGpuInterop::new();
    let gpu = Gpu::new(interop.backends()).expect("gpu");
    let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone());
    let canvas = Canvas { width: 64, height: 64 };

    // A frame drawn by the GPU stands in for a captured one: import it as a texture and draw it.
    let mut sources: HashMap<String, Arc<SourceTexture>> = HashMap::new();
    sources.insert("c".into(), Arc::new(solid_color(&compositor, [10, 200, 30, 255]).expect("color")));
    let producer = interop.acquire_target(&gpu.device, 64, 64).expect("target").expect("pool");
    let plan = RenderPlan::from_layers(canvas, &[LayerSpec::new("c")]);
    compositor.composite(&plan, &sources, &producer.texture).expect("composite");
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");

    let imported = interop.import(&gpu.device, &producer.frame).expect("import");
    let mut live: HashMap<String, Arc<SourceTexture>> = HashMap::new();
    live.insert("cam".into(), Arc::new(SourceTexture::new(&imported, None)));
    let out = interop.acquire_target(&gpu.device, 64, 64).expect("target").expect("pool");
    let plan = RenderPlan::from_layers(canvas, &[LayerSpec::new("cam")]);
    compositor.composite(&plan, &live, &out.texture).expect("composite");
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let px = read_pixels(&out.frame, &[(32, 32)]);
    assert!(close(px[0], [10, 200, 30, 255]), "{:?}", px[0]);
}
