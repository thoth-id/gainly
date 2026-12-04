# 0034. Community plugins run out of process

- Status: Proposed
- Date: 2026-12-07

## Context

Gainly should accept community plugins, like Stream Deck plugins, limited to audio filters, mix processing and video presets. Plugins must not change the UI or add virtual devices. ADR-0009 rules out loading third-party code into the core, because a crash or a stall there takes the audio down.

## Decision

- A plugin is a folder with a `manifest.json` (stable reverse-DNS id, version, name, author, the API version it targets, one executable per OS, and what it provides) plus its files. It is installed into a `plugins` folder inside the app's support directory. Nothing is loaded into the core process.
- What a plugin can provide:
  - Audio effects: inserted on a channel or a mix (filters, EQ, gate, compressor, mix processing).
  - Video presets: data only (scene and layer templates as JSON), validated against a schema. No process is started for them.
- Each effect declares its parameters as JSON Schema. The built-in UI and the Stream Deck plugin draw the controls from it. Plugins ship no HTML and cannot add views, menus or keys.
- The core starts each enabled plugin process with the API port, a per-plugin token and its id, as Stream Deck does. The plugin connects to the local API with a plugin role that can only register its effects, read the state its effects need and receive its parameters. It cannot send user commands, create devices or change routing.
- Audio goes through shared memory: one ring per insert, a block in and a block out. The insert adds one engine buffer of latency, shown in the UI. The audio thread never waits for a plugin: if the processed block is not there in time, the dry block passes and a miss is counted. Too many misses, or a crash, mark the plugin unhealthy and bypass it; the core restarts it with backoff.
- SDKs: a TypeScript package first (same client package as the web and Stream Deck), a Rust crate later.

## Consequences

- A broken plugin can only lose its own effect, never the mix or the virtual devices.
- One buffer of extra latency per plugin insert; built-in effects (compiled in, ADR-0033) have none.
- The API needs a plugin role, a scoped token and an effect registry; the audio engine needs insert points with shared memory rings (the shm transport of ADR-0029 is the model).
- Signing, a plugin store and update checks are later decisions.
- Rejected: dylib plugins (ADR-0009). Rejected: WASM inside the core. Safer than dylibs, but adds a large runtime to the core and still runs plugin code on the audio path.
