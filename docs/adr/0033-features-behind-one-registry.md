# 0033. Features are crates behind one registry

- Status: Accepted
- Date: 2026-12-07

## Context

ADR-0009 planned compiled-in modules with stable descriptors, but the registry was never built. Every feature (audio routing, devices, soundboard, talk and privacy, pause media and now playing, video, volume keys) is wired by hand in the app crate: one `Message` variant, one field on `Control`, one entry in the `params_only` list and one arm in the dispatch match per feature, plus hand wiring in `main.rs`. Adding a feature means editing all of them, and a Windows or Linux build has to repeat the wiring.

## Decision

- Each feature is its own crate under `crates/features/<name>` (package `feature-<name>`), depending only on `control`, `platform`, `model` and the engines it uses (`audio`, `video`). Features never depend on each other or on an OS crate.
- The `control` crate owns the `Feature` trait, the registry and the control loop. A feature gives a descriptor (stable id, version, capabilities), says which commands it handles and whether they need an audio sync, applies them, receives its own worker reports, starts and stops, and reports health.
- A feature reaches the control thread through a `Context` (state, audio engine, commit) and a `Mailbox` for its worker threads and API callbacks. It runs where its code ran before: on the control thread, in registration order, with no new locks on the audio path. `control` re-exports the few `api` types the upload hooks need, so a feature does not depend on `api`.
- Audio routing, devices and volume keys are the engine inside `control`, not feature crates: the device worker owns the device and level sync (ADR-0014, ADR-0024). Hooks and ticks run in registration order.
- The app binary for each OS (`crates/apps/<os>`) picks the platform crate and registers the features. Nothing else names an OS crate.
- The wire protocol and `state.json` stay as they are: features own their slice of `Command` and `State` in Rust, and the slices serialize to the same JSON as before. Splitting the wire format is a separate decision.
- Crate folders and package names carry no product name (brand not final): `model`, `platform`, `control`, `audio`, `video`, `api`, `feature-*`, `platform-<os>`, `app-<os>`. The core crate is `control`, since `core` clashes with Rust's own crate.

## Consequences

- Adding a feature is a new crate plus one registration line; a port adds a platform crate and an app crate.
- Cargo enforces the boundaries: a feature that needs another feature's data has to go through `control` or `model`.
- More crates and Cargo.toml files; incremental builds get faster, a clean build slightly slower.
- Third-party plugins are not features: they run out of process (ADR-0009, ADR-0034).
- Rejected: one crate with a module per feature. Fewer files, but boundaries kept only by convention.
