# 0006. Virtual camera as a CoreMediaIO Camera Extension with a still-frame fallback

- Status: Deferred
- Date: 2026-12-04

The camera was removed before the first release. This is the design to use when it returns.

## Context

The composited scene must appear as a camera in Discord, Relay.lat, browsers and similar apps, and must not vanish or freeze when the core restarts. DAL plugins are deprecated; Camera Extensions (macOS 12.3+) are the supported path and are what OBS uses today.

## Decision

- A Camera Extension (system extension, Swift, sandboxed) exposes one device, `mixer Camera`, with a stable device UUID, a source stream for apps and a sink stream for the core.
- The core composites into IOSurface-backed `CVPixelBuffer`s and enqueues them on the sink stream (zero copy).
- The extension drives its own frame timer. It forwards the latest sink frame when one arrived recently; otherwise it shows a still frame: the last frame for a short grace period, then the "offline" image stored in the app group container (the user can set it, defaulting to the "Be right back" scene rendered by the core).
- Formats: 1280x720 and 1920x1080 at 30 fps, NV12 and BGRA (checked against Discord, Relay.lat and browsers).
- The extension is activated from the app with `OSSystemExtensionRequest` and approved by the user once in System Settings.

## Consequences

- Apps never see the camera disappear; at worst they see the offline image.
- The app must live in `/Applications` and carry the system extension entitlement and a Developer ID provisioning profile.
- Updating the extension replaces it through a new activation request; apps holding the camera may need to reopen it.
- Rejected: DAL plugin. Deprecated and blocked by many apps.
