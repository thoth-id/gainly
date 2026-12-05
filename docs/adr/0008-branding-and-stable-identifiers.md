# 0008. One branding file; display names change, identifiers do not

- Status: Accepted
- Date: 2026-12-04

## Context

`mixer` is a placeholder. The product name, bundle IDs, Stream Deck plugin UUID and device names must live in one place. Apps remember cameras and audio devices by UID, so renaming must not make every app lose its selection.

## Decision

- `branding.toml` at the repo root is the only source. `scripts/brand.py` generates from it: the Rust constants crate, the driver header and `Info.plist`, the app `Info.plist` and LaunchAgent plist, and the Stream Deck and web `brand.ts`.
- Two kinds of values:
  - Display values (product name, device names, plugin and action names): change freely in any release.
  - Identity values (bundle ID root, Stream Deck plugin UUID, audio device UIDs): opaque and frozen. Device UIDs never change, even after a rebrand.
- Changing bundle IDs or the plugin UUID is a migration, not an edit. A future identity change needs a migration designed at that time.
- The final bundle ID root must be chosen before the first build given to anyone else.

## Consequences

- A rebrand changes names in apps without users reselecting devices.
- Every generated file comes from `scripts/brand.py`; hand edits are lost.
- Rejected: identifiers derived from the product name. A rename would break every saved device selection.
