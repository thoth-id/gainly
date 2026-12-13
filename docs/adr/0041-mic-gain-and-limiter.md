# 0041. Mic gain and an always-on limiter

- Status: Accepted. ADR-0042 supersedes the parts that tie the gain and limiter to the Mic: it is now an effect that any channel can have, and `mic.gainDb`, `mic.gainEnabled` and the `mic*` meters are replaced by the effect chain and `meters.effects`.
- Date: 2026-12-12

## Context

A quiet mic cannot be fixed in the mix: the send faders stop at 100 % (0 dB), so nothing can raise the mic above what the device gives. Raising it at the source makes shouts and laughs clip. The mic also runs through noise suppression (ADR-0040), which should stay first so the gain does not lift the noise it is about to remove.

## Decision

- A `Mic gain` setting from 0 to +20 dB, stored in `state.json` (state version 9) as `micGainDb`, default 0, shown as `mic.gainDb` in the state and set with `setMicGain { db }`. A value outside 0 to 20 is an error. The gain is the same for every mix.
- The gain is applied after the noise suppression insert, or right after the raw mic while suppression is off. The engine smooths it with a one-pole filter (10 ms) so a change does not click.
- A limiter follows the gain and is always on, at any gain, with a ceiling of -1 dBFS (0.891). It is a stereo-linked peak limiter with a lookahead of 48 frames (1 ms): the gain each frame needs is found before it plays, the envelope drops at once to the smallest need in the window and recovers with a 100 ms release, and the applied gain is its average over the lookahead, so the attack is a 1 ms ramp. A final clamp at the ceiling covers float rounding. Delay lines and windows are fixed arrays: nothing allocates or locks on the audio thread (ADR-0003).
- The raw channel meter and the muted-speech detector keep reading the raw mic (ADR-0040). `meters.micProcessed` is now the final mic signal and is published while suppression is active or the gain is above 0 dB. `meters.micLimiterReductionDb` carries the strongest reduction in the window, in dB, so the UI can show when the limiter acts.
- The setting lives in the control crate with the other gains, not in a feature crate: it is a number folded into the engine's parameters on every sync, with no worker, status or tick, so a crate would hold two lines. The web controls sit in the noise folder next to the second meter they share.

## Consequences

- The mic reaches every mix 1 ms later, with or without suppression, because the lookahead is always in the path. With suppression on it adds to the 50 ms of ADR-0040. Below the ceiling the limiter is bit-exact apart from that delay.
- A mic that peaks above -1 dBFS is reduced even at 0 dB gain. This is intended, but it shows on the second meter and the limiter lamp only while the gain is above 0 or suppression is active.
- Mic gain is not in the Stream Deck plugin yet.
- The gain has its own on/off switch, stored as `mic.gainEnabled` (state version 10, default on) and set with `setMicGain { db?, enabled? }`. Off applies 0 dB and keeps the value; the limiter stays on. `meters.micProcessed` follows the effective gain, and `meters.micDenoised` (after the suppressor, before the gain) feeds the meter of the noise stage in the UI.
- Rejected: faders above 100 % (they would raise every channel, not only the mic, and a single fader cannot limit one source). Gain without a limiter (a shout at +20 dB clips in the stream and in the call). A limiter without lookahead (its first milliseconds of a loud peak would pass the ceiling or need a hard clip). Gain before the suppressor (it would also raise the noise and change what the model sees).
