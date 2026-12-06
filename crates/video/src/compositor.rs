//! Draws a render plan into a target texture: one textured quad per layer, blended in order.

use std::collections::HashMap;
use std::sync::Arc;

use crate::error::{Result, VideoError};
use crate::fit::{Rect, place};
use crate::plan::{RenderPlan, SourceId};

pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Layers drawn per frame at most; more are ignored.
pub const MAX_LAYERS: usize = 32;

const UNIFORM_BYTES: usize = 48;

pub struct SourceTexture {
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
    /// Keeps the native frame behind the texture alive while it can be sampled.
    _keepalive: Option<Box<dyn std::any::Any + Send + Sync>>,
}

impl SourceTexture {
    pub fn new(
        texture: &wgpu::Texture,
        keepalive: Option<Box<dyn std::any::Any + Send + Sync>>,
    ) -> Self {
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            width: texture.width(),
            height: texture.height(),
            _keepalive: keepalive,
        }
    }
}

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    stride: usize,
}

impl Compositor {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compositor"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("compositor"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(UNIFORM_BYTES as u64),
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compositor"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("compositor"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TARGET_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("compositor"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let alignment = device.limits().min_uniform_buffer_offset_alignment as usize;
        let stride = UNIFORM_BYTES.next_multiple_of(alignment);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layers"),
            size: (stride * MAX_LAYERS) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { device, queue, pipeline, layout, sampler, uniforms, stride }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Draws the plan into `target` (a `TARGET_FORMAT` texture of the canvas size) and submits; the
    /// caller waits for the GPU (`Device::poll`) before reading the target.
    /// Layers whose source has no frame yet are skipped.
    pub fn composite(
        &self,
        plan: &RenderPlan,
        sources: &HashMap<SourceId, Arc<SourceTexture>>,
        target: &wgpu::Texture,
    ) -> Result<()> {
        if target.format() != TARGET_FORMAT {
            return Err(VideoError::Gpu("target must be Bgra8Unorm".into()));
        }
        let (canvas_w, canvas_h) = (target.width() as f32, target.height() as f32);

        let mut drawn: Vec<&SourceTexture> = Vec::new();
        let mut staging = vec![0u8; self.stride * MAX_LAYERS];
        for layer in &plan.layers {
            if drawn.len() == MAX_LAYERS {
                break;
            }
            let Some(source) = sources.get(&layer.source) else { continue };
            let rect_px = Rect::new(
                layer.rect.x * canvas_w,
                layer.rect.y * canvas_h,
                layer.rect.w * canvas_w,
                layer.rect.h * canvas_h,
            );
            let p = place(rect_px, source.width as f32, source.height as f32, layer.crop, layer.fit);
            let values: [f32; 12] = [
                p.dst.x / canvas_w,
                p.dst.y / canvas_h,
                (p.dst.x + p.dst.w) / canvas_w,
                (p.dst.y + p.dst.h) / canvas_h,
                p.uv.x,
                p.uv.y,
                p.uv.x + p.uv.w,
                p.uv.y + p.uv.h,
                layer.opacity,
                0.0,
                0.0,
                0.0,
            ];
            let at = drawn.len() * self.stride;
            for (i, v) in values.iter().enumerate() {
                staging[at + i * 4..at + i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            }
            drawn.push(source);
        }
        if !drawn.is_empty() {
            self.queue.write_buffer(&self.uniforms, 0, &staging[..self.stride * drawn.len()]);
        }

        let bind_groups: Vec<wgpu::BindGroup> = drawn
            .iter()
            .map(|source| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&source.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.uniforms,
                                offset: 0,
                                size: wgpu::BufferSize::new(UNIFORM_BYTES as u64),
                            }),
                        },
                    ],
                })
            })
            .collect();

        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            for (i, group) in bind_groups.iter().enumerate() {
                pass.set_bind_group(0, group, &[(i * self.stride) as u32]);
                pass.draw(0..6, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    pub fn upload_rgba(&self, width: u32, height: u32, rgba: &[u8]) -> Result<SourceTexture> {
        if rgba.len() != (width as usize) * (height as usize) * 4 || width == 0 || height == 0 {
            return Err(VideoError::Source("bad image size".into()));
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let premultiplied: Vec<u8> = rgba
            .chunks_exact(4)
            .flat_map(|p| {
                let a = u32::from(p[3]);
                let mul = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
                [mul(p[0]), mul(p[1]), mul(p[2]), p[3]]
            })
            .collect();
        self.queue.write_texture(
            texture.as_image_copy(),
            &premultiplied,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        Ok(SourceTexture::new(&texture, None))
    }
}

pub fn solid_color(compositor: &Compositor, rgba: [u8; 4]) -> Result<SourceTexture> {
    compositor.upload_rgba(1, 1, &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::{Crop, Fit};
    use crate::gpu::{Gpu, read_bgra};
    use crate::plan::{Canvas, LayerSpec};

    fn target(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    fn pixel(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [data[i + 2], data[i + 1], data[i], data[i + 3]]
    }

    #[test]
    fn layers_draw_in_order_with_rect_opacity_and_fit() {
        let gpu = Gpu::new(wgpu::Backends::all()).expect("gpu");
        let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone());
        let (w, h) = (200u32, 100u32);
        let out = target(&gpu.device, w, h);

        // 2x2 image: red, green / blue, white.
        let image = compositor
            .upload_rgba(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255])
            .expect("image");
        let mut sources = HashMap::new();
        sources.insert("red".to_string(), Arc::new(solid_color(&compositor, [255, 0, 0, 255]).expect("red")));
        sources.insert("blue".to_string(), Arc::new(solid_color(&compositor, [0, 0, 255, 255]).expect("blue")));
        sources.insert("img".to_string(), Arc::new(image));

        let mut blue = LayerSpec::new("blue");
        blue.rect = Rect::new(0.5, 0.0, 0.5, 0.5);
        blue.opacity = 0.5;
        let mut img = LayerSpec::new("img");
        img.rect = Rect::new(0.0, 0.5, 0.5, 0.5);
        img.fit = Fit::Stretch;
        img.crop = Crop::default();
        let plan = RenderPlan::from_layers(Canvas { width: w, height: h }, &[LayerSpec::new("red"), blue, img]);

        compositor.composite(&plan, &sources, &out).expect("composite");
        let data = read_bgra(&gpu.device, &gpu.queue, &out).expect("read");

        assert_eq!(pixel(&data, w, 150, 80), [255, 0, 0, 255], "red background");
        let mixed = pixel(&data, w, 150, 25);
        assert!((i32::from(mixed[0]) - 128).abs() <= 2 && (i32::from(mixed[2]) - 128).abs() <= 2, "half blue over red: {mixed:?}");
        assert_eq!(mixed[3], 255);
        // Image quadrants land in the lower-left quarter (100x50 px): each source texel is 50x25.
        assert_eq!(pixel(&data, w, 20, 60), [255, 0, 0, 255]);
        assert_eq!(pixel(&data, w, 80, 60), [0, 255, 0, 255]);
        assert_eq!(pixel(&data, w, 20, 90), [0, 0, 255, 255]);
        assert_eq!(pixel(&data, w, 80, 90), [255, 255, 255, 255]);
    }

    fn fill(compositor: &Compositor, w: u32, h: u32, rgba: [u8; 4]) -> Arc<SourceTexture> {
        let pixels: Vec<u8> = (0..w * h).flat_map(|_| rgba).collect();
        Arc::new(compositor.upload_rgba(w, h, &pixels).expect("fill"))
    }

    #[test]
    fn screen_and_camera_scene_geometry() {
        let gpu = Gpu::new(wgpu::Backends::all()).expect("gpu");
        let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone());
        let (w, h) = (1920u32, 1080u32);
        let out = target(&gpu.device, w, h);
        let mut sources = HashMap::new();
        // A 16:10 screen is letterboxed side to side in a 16:9 canvas; a 4:3 camera is cropped to the corner box.
        sources.insert("screen".to_string(), fill(&compositor, 1680, 1050, [0, 255, 0, 255]));
        sources.insert("camera".to_string(), fill(&compositor, 640, 480, [255, 0, 0, 255]));
        let mut screen = LayerSpec::new("screen");
        screen.fit = Fit::Contain;
        let mut cam = LayerSpec::new("camera");
        cam.rect = Rect::new(0.72, 0.70, 0.26, 0.26);
        let plan = RenderPlan::from_layers(Canvas { width: w, height: h }, &[screen, cam]);
        compositor.composite(&plan, &sources, &out).expect("composite");
        let data = read_bgra(&gpu.device, &gpu.queue, &out).expect("read");

        // Contain is height-limited: the screen is 1728 px wide, leaving bars of 96 px.
        assert_eq!(pixel(&data, w, 20, 500), [0, 0, 0, 255], "left bar");
        assert_eq!(pixel(&data, w, 200, 500), [0, 255, 0, 255], "screen");
        assert_eq!(pixel(&data, w, 1900, 500), [0, 0, 0, 255], "right bar");
        // Camera box: x 1382..1881, y 756..1037.
        assert_eq!(pixel(&data, w, 1400, 780), [255, 0, 0, 255], "camera inside");
        assert_eq!(pixel(&data, w, 1370, 780), [0, 255, 0, 255], "screen beside camera");
        assert_eq!(pixel(&data, w, 1600, 1050), [0, 255, 0, 255], "screen below camera");
    }

    #[test]
    fn missing_source_frames_leave_the_canvas_black() {
        let gpu = Gpu::new(wgpu::Backends::all()).expect("gpu");
        let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone());
        let out = target(&gpu.device, 64, 64);
        let plan = RenderPlan::from_layers(Canvas { width: 64, height: 64 }, &[LayerSpec::new("cam")]);
        compositor.composite(&plan, &HashMap::new(), &out).expect("composite");
        let data = read_bgra(&gpu.device, &gpu.queue, &out).expect("read");
        assert_eq!(pixel(&data, 64, 10, 10), [0, 0, 0, 255]);
    }
}
