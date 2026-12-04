# 0009. Modules are compiled in behind stable traits

- Status: Accepted
- Date: 2026-12-04

## Context

Sources, effects and outputs should be plug-and-play. Rust has no stable ABI, so loading third-party dylibs is unsafe, and a plugin crash inside the audio process is exactly the failure Gainly exists to avoid.

## Decision

- A module is a Rust type implementing one of the traits `VideoSource`, `AudioSource`, `AudioEffect`, `VideoEffect` or `Output`, plus a descriptor: stable `id` (e.g. `builtin.webcam`), version, kind, parameter schema (JSON Schema, used by the web UI to build forms) and capabilities.
- Modules register in a static registry at build time. Config stores module `id`, version and instance UUID, with a per-module migration hook when the version changes.
- Audio effects process in place on preallocated buffers and follow the RT rules of ADR-0003.
- Third-party modules, if ever, run out of process (or in WASM) and talk through the same descriptor and a shared-memory frame or audio channel.

## Consequences

- Adding a module is a new crate and one registry line; the API and UI pick it up from the descriptor.
- No third-party plugins in the MVP.
- Rejected: `dlopen` of Rust or C plugins in the core. ABI breakage and crashes in the audio process.
