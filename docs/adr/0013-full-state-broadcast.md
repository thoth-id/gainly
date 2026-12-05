# 0013. Broadcast the full state on every change instead of deltas

- Status: Accepted
- Date: 2026-12-04

## Context

ADR-0007 planned a snapshot followed by revisioned deltas. The audio MVP state (devices, a few channels, three mixes, overrides) is a few kilobytes, and changes happen at human speed (dial turns at most a few dozen per second).

## Decision

The core sends the full `State`, with a growing `revision`, after every change. Meters go in a separate `meters` message at about 30 Hz. The rest of ADR-0007 stands. Protocol details are in `docs/protocol.md`.

## Consequences

- Clients have no patch logic and cannot apply a delta to the wrong base, which removes one way to get out of sync.
- More bytes per change; irrelevant on localhost at this size.
- Revisit if the state grows past about 100 KB (scene graphs with many sources may get there); then add deltas with a new ADR.
