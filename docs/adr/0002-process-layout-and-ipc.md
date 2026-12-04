# 0002. Process layout and IPC

- Status: Accepted, amended by ADR-0029 (System and Alerts audio goes through shared memory)
- Date: 2026-12-04

## Context

Wave Link loses its virtual devices, freezes and gets out of sync with the Stream Deck. Each of those failures comes from one process owning too much: when it stalls, devices and controls stall with it. Virtual devices on macOS must live in processes the OS owns anyway (`coreaudiod` for audio drivers).

## Decision

Processes on macOS:

| Process | Owner | Talks to |
|---|---|---|
| Core (Rust, in `<product_name>.app`) | LaunchAgent started from a plist the installer writes, `KeepAlive` | everything below |
| Audio driver (AudioServerPlugIn) | `coreaudiod` | Core Audio IO only, no custom IPC |
| Web UI | browser or embedded web view | core over HTTP + WebSocket |
| Stream Deck plugin (Node) | Stream Deck app | core over WebSocket |

- Audio: the core reaches the driver through standard Core Audio IO on hidden loopback devices (ADR-0004). No mach service, no shared-memory broker. System and Alerts are the exception (ADR-0029): the driver publishes them in a shared memory object the core maps read-only, which needed no broker.
- Video: apps share the scene through the output window (ADR-0011). A virtual camera is deferred (ADR-0006).
- Control: one versioned protocol (`/api/v1`, WebSocket `hello` carries the protocol version) for every client. Bound to `127.0.0.1`, token required, `Host` and `Origin` checked to block DNS rebinding and cross-site requests.
- Virtual devices never depend on the core being alive. The driver produces silence on its own when no feed arrives.

## Consequences

- A core crash restarts in about a second through launchd. Devices stay up and the clients reconnect and resync from a snapshot.
- Fewer installed pieces than a shared-memory design: no privileged LaunchDaemon.
- Audio latency includes one extra IO cycle through the loopback device. If it proves too high, ADR-0004 is superseded by a shared-memory design with a broker daemon.
- Rejected: shared memory between driver and core in the MVP. `coreaudiod` cannot look up mach services in a user's LaunchAgent namespace, so it needs a root LaunchDaemon broker (as Background Music's `BGMXPCHelper` does). More moving parts for a gain nobody has measured.
- Rejected: the UI and core in one process. A UI hang would freeze audio control.
