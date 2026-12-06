# 0011. Screen-share output on macOS: output window first, CGVirtualDisplay opt-in

- Status: Accepted
- Date: 2026-12-04

## Context

The scene should be shareable as a screen share. macOS has no public API for a virtual display:

- `CGVirtualDisplay` is private CoreGraphics SPI (used by BetterDisplay, DeskPad). It works today, notarization does not check private APIs, but it can break in any macOS update and rules out the App Store.
- DriverKit has no public virtual display family; framebuffer kexts are deprecated and need reduced security on Apple silicon.
- A window is public API: Discord and browsers can share a single window through ScreenCaptureKit.

## Decision

- MVP: an "Output window" that shows the composited scene at canvas resolution. Users share that window. It keeps rendering at canvas resolution when covered or on another Space.
- Later, behind a setting marked experimental: a virtual display with `CGVirtualDisplay`, isolated in its own module with a runtime capability check, so a macOS update that breaks it disables only that feature.
- The `ScreenShareOutput` trait covers both, and on Windows an Indirect Display Driver.

## Consequences

- MVP depends on public APIs only.
- Window sharing shows a window, not a whole screen; some apps only offer full screens.
- If the product is sold, private API use must be disclosed in support docs and may break without notice.
- Rejected: framebuffer kext. Not viable on Apple silicon without lowering security.
