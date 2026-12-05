# 0004. macOS audio driver: AudioServerPlugIn with fixed loopback devices

- Status: Accepted
- Date: 2026-12-04

## Context

Gainly needs one virtual mic and one virtual output that every app selects once and that never disappear. The only public way on macOS is an AudioServerPlugIn (HAL plugin) loaded by `coreaudiod`. BlackHole is GPL-3 and cannot be used or copied for a product that may be sold.

## Decision

- One HAL plugin bundle, written in C++ on top of libASPL (MIT), installed in `/Library/Audio/Plug-Ins/HAL/`.
- It publishes a fixed set of devices with stable UIDs, created at load and never added or removed at runtime:
  - `mixer Mic` (input, visible) and its hidden feed device (output) sharing one ring buffer and one clock.
  - `mixer Output` (output, visible) and its hidden tap device (input) sharing one ring buffer and one clock.
  - `mixer Stream` (input, optional), same pattern.
- The core opens the hidden devices by UID with normal Core Audio IO. The driver has no custom IPC and holds no state from the core.
- When nothing writes to a feed device the visible device delivers silence. Its clock runs on host time at the nominal rate, independent of the core.
- Device names come from the branding file and can change; UIDs never change (ADR-0008).
- The driver stays minimal so it cannot crash `coreaudiod`: no allocation on IO, no file or network access, fixed formats (48 kHz, 32-bit float, stereo).

## Consequences

- Devices survive core crashes, restarts and updates of the core. Updating the driver itself needs `coreaudiod` to restart, which drops audio for a second; driver updates must be rare and announced by the installer.
- Install and uninstall need admin rights (a signed `.pkg`).
- Hidden devices show up in tools that list hidden devices; that is acceptable.
- Rejected: a driver in Rust implementing the plugin vtable by hand. Possible but a lot of property boilerplate libASPL already handles; revisit only if libASPL blocks something.
- Rejected: dynamic per-channel devices like Wave Link. They are exactly what disappears; per-app routing uses process taps instead (ADR-0005).
