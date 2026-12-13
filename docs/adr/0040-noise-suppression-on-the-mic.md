# 0040. Noise suppression on the mic

- Status: Accepted. ADR-0042 supersedes the parts that tie noise suppression to the Mic slot: it is now an effect that any channel can have.
- Date: 2026-12-12

## Context

Discord's Krisp only cleans the audio Discord sends, so the stream gets the raw mic: air conditioning, keyboard and desk knocks, a neighbor talking, cars and motorcycles. Gainly should clean the mic once, before it reaches any mix. The Krisp SDK is enterprise-only. A spike (branch `spike/noise-suppression`, M2 Pro) measured the free options: DeepFilterNet3 takes about 0.4 ms per 10 ms hop with 30 ms latency and adds about 21 MB to the binary; RNNoise takes about 0.04 ms with 10 ms latency and is weaker on transients; Apple's AUSoundIsolation adds about 56 ms and runs only on macOS. DeepFilterNet3's `process` allocates on every call, so it cannot run on the audio thread (ADR-0003).

## Decision

- DeepFilterNet3 (libDF, MIT or Apache-2.0, model weights included) is the first engine. It is a git dependency pinned to tag v0.5.6, since crates.io stops at 0.2.5, with default features off and `tract` plus `default-model`.
- Engines sit behind a `Denoiser` trait (mono 48 kHz hops in, cleaned hops out, a strength setting, a reported latency), so RNNoise or AUSoundIsolation can be added or swapped later without touching the engine or the API. The DeepFilterNet3 code lives in its own crate, `denoise`, so only that crate pulls in tract.
- The audio crate owns a worker insert on the Mic slot, right after the input is read and before the meters and sends. The audio thread downmixes to mono, pushes samples into an `rtrb` ring and pulls cleaned samples from a second ring after a delay sized from the denoiser latency, its hop and the engine block (plus 2 ms for the worker to wake up); a dedicated worker thread runs the denoiser in hops. The audio thread never waits: on a miss or before the first hop it outputs the delayed dry signal, crossfading between wet and dry so a switch does not click. Misses are counted. The rings are flushed when the mic closes (ADR-0018).
- The muted-speech detector and the channel meter keep reading the raw mic peak; the sends see the cleaned signal.
- A `noise-suppression` feature crate (ADR-0033) owns the settings: on or off and a strength, saved in `state.json` (new state version), shown on the web Mic row and as a Stream Deck key. Turning it on loads the model on the worker, never on the audio or control thread.

## Consequences

- The mic reaches every mix about 50 ms later with 256 to 512-frame blocks while suppression is on, which also delays it against video by about 50 ms; that is within lip-sync tolerance. Off means no added latency.
- The app grows by about 21 MB, mostly tract. Upstream DeepFilterNet has had no code changes since October 2024, so fixes are ours.
- ADR-0034 says built-in effects add no latency; that stays true for effects running on the audio thread, but this one adds its own fixed delay.
- Rejected: Krisp SDK (enterprise licensing only). RNNoise as the only engine (weak on keyboard noise and background voices). AUSoundIsolation as the only engine (macOS only, 56 ms, no control). Running the model on the audio thread (allocates per call).
