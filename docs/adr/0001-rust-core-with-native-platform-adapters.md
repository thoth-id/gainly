# 0001. Rust core with native platform adapters behind traits

- Status: Accepted
- Date: 2026-12-04

## Context

Gainly replaces OBS (scenes) and Elgato Wave Link (audio routing and mixing). It ships on macOS first, and Windows and Linux must be possible later by writing platform adapters only. The real-time audio path and the zero-copy video path cannot cross a serializing FFI layer (UniFFI and swift-bridge allocate or copy per call).

## Decision

- One Rust workspace holds everything that is the same on every OS: scene model, compositor, audio engine and routing, module registry, configuration, state store and the control API.
- The core defines platform traits in the `platform` crate (for example `AudioDevices`, `AppAudioTap`, `GpuInterop`). Each OS has one crate that implements them (`platform-macos`, later `-windows`, `-linux`).
- On macOS the adapters are written in Rust and call Apple frameworks directly through the `objc2` framework crates and the C APIs (Core Audio, CoreMediaIO, CoreVideo, IOSurface). The main process is a Rust binary inside the `.app` bundle.
- Swift is used only where Apple requires a separate bundle, such as a Camera Extension when the virtual camera returns (ADR-0006). It would not link the Rust core. The audio driver is a separate C++ bundle (ADR-0004).
- UniFFI and swift-bridge are not used in the MVP. They come back only if a native Swift UI shell is ever wanted, and then only for non-real-time calls.

## Consequences

- One language owns the process, so RT audio callbacks and IOSurface handles never cross a bridge.
- Porting means implementing the trait crate plus the OS's out-of-process pieces (virtual audio, virtual display, later a virtual camera).
- `objc2` bindings are less documented than Swift samples; some Apple sample code must be translated by hand.
- Rejected: Swift app hosting the Rust core through UniFFI. Two languages in the hot path, a bridge that copies, and duplicated adapter logic on other OSes.
- Rejected: Electron or Tauri shell. Adds a runtime the user does not need; the UI is a web client of the core anyway (ADR-0007).

Note: the Rust crates lost their `mixer-` prefix (`mixer-model` is now `model`, `mixer-platform-macos` is `crates/platforms/macos`).
