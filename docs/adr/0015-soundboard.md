# 0015. Soundboard clips are decoded into memory and mixed by preallocated voices

- Status: Accepted
- Date: 2026-12-05

## Context

The soundboard plays short clips (horns, stingers, voice lines) from a web tile or a Stream Deck key into one audio channel that is routed to the mixes like any other. A press must start the sound with no audible delay, many presses can overlap, and ADR-0003 forbids locks, allocation, syscalls and logging on the IO thread.

## Decision

- Uploads are written to `<support>/sounds/<id>.<ext>` and decoded once, off the IO thread, by the platform adapter (`AudioDecoder` in `platform`; on macOS AudioToolbox's ExtAudioFile through a small FFI layer, no new crates). The result is stereo `f32` at 48 kHz in an `Arc<[f32]>`. At startup a loader thread decodes the stored files; sounds can be played as each clip arrives.
- Limits: 20 MB per upload, 60 s decoded length, 64 sounds. A 60 s clip is 23 MB in memory, so the worst case is about 1.5 GB; the usual clip is a few seconds. Over-limit and undecodable files are rejected with a clear error and leave no file behind.
- The engine has one fixed channel slot (`SOUNDBOARD_SLOT`) fed by 12 preallocated voices, 8 of them live at once. The 9th press fades out the oldest voice. Stopping or stealing a voice is a 5 ms fade, so there are no clicks; a new voice starts with a 1 ms fade in.
- Control to audio goes on a dedicated `rtrb` queue whose producer lives in `Shared` behind a mutex that only the control side locks. A press therefore never waits for the device worker (ADR-0014). Play, stop and stop all are the only commands. The play mode (`play` overlaps, `restart` stops the sound's voices first, `toggle` stops them instead of starting) is decided on the IO thread, so a double press is exact.
- A clip handed to a voice is a clone of the control side's `Arc`. A finished, stolen or unused clip travels back on a second queue and is dropped on the control thread, so the IO thread never frees memory. If that queue were full the clip is leaked instead of freed on the IO thread.
- The IO thread publishes where each sound is in its clip in one atomic per sound. The control thread reads them on its 30 Hz tick, puts the ids in `State.playing` (published only when the set changes) and the progress in `Meters.sounds`.
- The channel is the fourth built-in: kind `soundboard`, id `soundboard`, created with the defaults, sends open to every mix. It can be renamed, moved and restyled like any channel, but not removed, because the sounds would have nowhere to go.
- Clip volume is a linear gain from 0.0 to 1.0, separate from the channel's faders.

## Consequences

- Latency of a press is one engine block plus the 30 Hz state update for the playing indicator.
- Memory grows with the library; the limits bound it. Editing a sound's volume applies from the next press.
- A decoder for another OS only has to implement `AudioDecoder`.
- Engine slot 2 is now the soundboard, so app channels start at slot 3 and at most 13 app channels fit.
- Rejected: streaming from disk. It needs file reads on a thread that feeds a ring buffer, adds start latency and an underrun path, and the clips are short enough to hold in memory.
- Rejected: decoding in the IO callback or on the first press. Both are slow and unbounded.
- Rejected: sending play commands through the device worker's queue. A hung Core Audio call would freeze every key.

Note: the Rust crates lost their `mixer-` prefix (`mixer-model` is now `model`, `mixer-platform-macos` is `crates/platforms/macos`).
