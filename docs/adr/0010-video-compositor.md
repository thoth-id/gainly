# 0010. Video compositor: wgpu with per-platform zero-copy import

- Status: Accepted
- Date: 2026-12-04

## Context

Scenes combine webcam, screen and still sources live. ScreenCaptureKit and AVFoundation deliver IOSurface-backed `CVPixelBuffer`s (BGRA or NV12). The output must end as an IOSurface that can go to the output window without a copy. The compositor should be reusable on Windows (D3D11 textures from Windows.Graphics.Capture) and Linux (dmabuf from PipeWire).

## Decision

- The compositor is core code that turns a scene into a render plan (layers with transform, crop, opacity, z order, transition) and draws it with wgpu (Metal backend on macOS).
- `GpuInterop` (platform trait) imports a native frame as a wgpu texture without copying (IOSurface to `MTLTexture` through wgpu-hal on macOS, one texture per plane for NV12) and exports the render target as a native frame.
- The output target is an IOSurface from a `CVPixelBufferPool`, converted to NV12 in a shader when an output format needs it.
- Target at 1080p30 with webcam plus screen: no CPU copies, under 1 frame of added latency, and stable memory over 30 minutes. If wgpu cannot meet it, switch to a native Metal compositor behind the same render-plan interface and write a new ADR.

## Consequences

- One compositor and shader set for all OSes; only import and export are per platform.
- Depends on wgpu-hal interop APIs, which change between wgpu releases; pin the version and wrap all unsafe interop in `GpuInterop`.
- Rejected for now: Metal-only compositor. Faster to write on macOS but rewritten for each OS.
- Rejected: CPU compositing. Too slow at 1080p with several sources.
