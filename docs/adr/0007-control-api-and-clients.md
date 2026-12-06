# 0007. Core is the single source of truth; web UI and Stream Deck are API clients

- Status: Accepted (the delta part is replaced by ADR-0013)
- Date: 2026-12-04

## Context

Wave Link's Stream Deck keys and dials drift from the real state because the plugin keeps its own copy and applies changes optimistically. Gainly has two clients from day one (web UI, Stream Deck+) and will have more.

## Decision

- The core holds the only state. Every change, from any client, is a command to the core; the core applies it and broadcasts the result.
- WebSocket protocol: on connect the client gets a full snapshot with a revision number, then deltas with increasing revisions. A gap or a reconnect triggers a new snapshot. Clients never change their display before the core confirms.
- Commands are idempotent `set` operations (`set_mute(channel, mix, true)`), except dial turns, which send relative ticks and get the resulting value back.
- HTTP for one-off calls and static files; WebSocket for live state, meters (30 Hz) and preview frames.
- Web UI: Vite + React + TypeScript, built to static files embedded in the core binary (`rust-embed`) and served on `127.0.0.1`. No Node at runtime. API types are generated from Rust (`ts-rs`) and shared by the web UI and the Stream Deck plugin.
- Stream Deck plugin: TypeScript on the official SDK (`@elgato/streamdeck`). It is a thin view: keys and dials render core state only. While disconnected, keys show an offline image and input is ignored.
- Auth: a random token in a `0600` file in the app's support folder. The web UI gets it as a `SameSite=Strict`, `HttpOnly` cookie from the page the core serves; the Stream Deck plugin reads the file.

## Consequences

- Keys and dials cannot drift: after any reconnect or profile switch they are redrawn from a snapshot.
- Any future client (CLI, mobile, MCP) uses the same API.
- Rejected: a native UI in Swift or a Tauri app. Duplicates the API surface and is per-OS work.
- Rejected: Stream Deck plugin that talks to the core through the Stream Deck app's own settings storage. Two sources of truth.
