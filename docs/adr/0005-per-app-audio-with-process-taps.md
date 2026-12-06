# 0005. Per-app audio routing with Core Audio process taps

- Status: Accepted
- Date: 2026-12-04

## Context

The user sets `mixer Output` as the output of every app once. Some apps still need their own channel (for example Discord to "Voice chat", so it is left out of the Chat Mix and does not echo back to the call). Wave Link solves this with one virtual device per channel, which every app must be pointed at.

## Decision

- All apps play into `mixer Output`, which feeds the "System" channel.
- A per-app override creates a Core Audio process tap (`CATapDescription`, `AudioHardwareCreateProcessTap`, macOS 14.2+) for that app's processes, with `muteBehavior` set so the app's audio is removed from its normal output, and feeds the tap into the chosen channel.
- Overrides are matched by bundle ID and reapplied when the app launches or restarts (process list notifications).
- Requires the "System Audio Recording" permission (`NSAudioCaptureUsageDescription`).

## Consequences

- One output device for the user to pick, and routing changes without touching the app.
- Minimum macOS is at least 14.2.
- Tap behavior on newer macOS versions must be checked on each major release.
- Windows and Linux need their own way (process loopback capture on Windows, PipeWire links on Linux); the `AppAudioTap` trait hides it.
- Rejected: one virtual device per channel. More devices to keep alive and to configure in every app.
- Rejected: ScreenCaptureKit audio capture for apps. Higher latency and cannot mute the original.
