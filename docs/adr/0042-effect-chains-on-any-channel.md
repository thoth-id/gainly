# 0042. Effect chains on any channel

- Status: Accepted, amended on 2026-12-13: a channel holds at most one effect of each kind (see Decision)
- Date: 2026-12-13

## Context

Noise suppression (ADR-0040) and the gain with its limiter (ADR-0041) are wired to the Mic slot only. The user wants them as components: picked from an effects palette and dragged onto any channel, in any order, like inserts in a DAW. Cleaning a friend's noisy voice on a Discord app channel, or lifting a quiet app, are the first cases. ADR-0034 already plans plugin effects inserted on a channel, so built-in effects should use the same insert model.

## Decision

- Each channel has an ordered effect chain, `channel.effects`, stored in `state.json` (state version 11). An effect is `{ id, kind, enabled, params }`. Kinds today:
  - `noiseSuppression`, params `{ strength }` from 0 to 1.
  - `gain`, params `{ db }` from 0 to 20, with the always-on -1 dBFS lookahead limiter of ADR-0041 built in. The limiter runs even while the gain is disabled, so a disabled gain block still catches peaks.
- Amended 2026-12-13: a channel holds at most one effect of each kind (one `gain`, one `noiseSuppression`). `addEffect` of a kind the channel already has, and `moveEffect` to another channel that already has that kind, fail with "the channel already has an effect of this kind". Moving within a channel is fine. Saved files are not migrated and the state version stays 11: a chain that already holds duplicates loads unchanged and keeps working, and its duplicates stay until the user removes them. The limits below stay as they are; 4 per chain is now the number of kinds, with room for plugin kinds (ADR-0034).
- A chain holds at most 4 effects. At most 3 noise suppression effects exist across all channels, since each one runs its own worker thread (about 0.4 ms per 10 ms hop) and adds about 50 ms of latency. Adding more is an error.
- Noise suppression works in mono: a stereo channel is downmixed and the cleaned signal goes to both sides. It is meant for voice; clients warn before putting it on music.
- Commands: `addEffect { channel, kind, index? }`, `removeEffect { effect }`, `moveEffect { effect, channel?, index }` and `setEffect { effect, enabled?, params? }`. Effect ids are created by the core and stay stable across moves.
- `setNoiseSuppression` and `setMicGain` stay as aliases for the first effect of that kind in the Mic chain, adding it when it is missing (noise suppression at the start, gain at the end), so the Stream Deck plugin and older clients keep working.
- Migration from version 10: the Mic chain becomes `[noiseSuppression, gain]` with the stored strength, gain and on/off values; other channels start empty. The old `noiseSuppression` and `mic.gainDb` fields are dropped from the stored file.
- Engine: every slot runs its chain right after the input is read, before the meters and sends. Gain blocks are preallocated per slot and position. Noise suppression uses a fixed pool of 3 inserts (the ring and worker design of ADR-0040) that the control thread assigns to a slot and position. The audio thread reads the chain layout without locks or allocation (ADR-0003); a layout change crossfades like an enable or disable does.
- Meters: the raw channel meter and the muted-speech detector keep reading the raw input. Each effect publishes its own output peak, and gain effects publish their limiter reduction, under `meters.effects[effectId]`. `micDenoised`, `micProcessed` and `micLimiterReductionDb` are removed. Runtime status of noise suppression (loading, active, misses, latency) moves to `effects[i].status`.
- The web shows an effects palette in the audio view and each channel's chain as chips; dragging a chip onto a channel adds or moves it, and a menu on each channel does the same without a mouse.

## Consequences

- Supersedes the Mic-only parts of ADR-0040 and ADR-0041: the suppressor and the gain no longer have a fixed place, and the Mic can run with either, both in any order, or none.
- A channel with noise suppression reaches every mix about 50 ms late; a channel with a gain block 1 ms late. A channel with no effects has no added latency, and the Mic loses the always-on 1 ms limiter if the user removes its gain block.
- Gain before noise suppression is allowed, though it lifts the noise the model has to remove; the web places new noise suppression before an existing gain.
- Plugin effects (ADR-0034) become another `kind` with the same chain and commands.
- Rejected: effects on mixes for now (doubles the engine work, no request for it). One gain block and one suppressor per channel with fixed order (less flexible and no simpler in the engine). Unlimited noise suppression instances (CPU and threads grow with each one).
