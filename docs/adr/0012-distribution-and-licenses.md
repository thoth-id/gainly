# 0012. Developer ID distribution as a signed pkg; permissive dependencies only

- Status: Accepted
- Date: 2026-12-04

## Context

The product may be sold. It installs a HAL plugin (needs root), so it cannot ship on the Mac App Store. Dependencies under GPL, LGPL or AGPL would block or complicate a closed commercial product.

## Decision

- Distribute outside the App Store: a `.pkg` built with `productbuild`, signed with Developer ID Installer, containing `<product_name>.app` (Developer ID Application, hardened runtime) and the HAL plugin. Notarized with `notarytool` and stapled.
- `postinstall` restarts `coreaudiod` only when the driver changed. A LaunchAgent plist starts the app at login; the `login` component of the pkg writes and loads it.
- Uninstall is a first-class feature (`Contents/Resources/uninstall.sh` inside the app).
- Dependency policy: allowed licenses are MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode, MPL-2.0 (file-level only, unmodified). GPL, LGPL and AGPL are denied. Enforced with `cargo-deny` in Rust and a license check in the pnpm workspaces. Each new dependency is approved by the user first.
- Bundled fonts are the one exception to the code license list: Geist and Geist Mono (SIL OFL 1.1, by Vercel), from the `geist` npm package and self-hosted in the web build. The OFL allows bundling and redistribution in a commercial product as long as the fonts are not sold on their own and keep their license text, so the license text ships with the app's third-party notices. Approved by the user.
- No copying from GPL projects (BlackHole, OBS, v4l2loopback) into the codebase.

## Consequences

- Updates later through Sparkle (MIT) or an own updater.
- FFmpeg is out; future recording and streaming use VideoToolbox and AVFoundation on macOS.
- Rejected: Mac App Store. Does not allow HAL plugin installation.
