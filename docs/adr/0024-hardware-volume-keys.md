# 0024. Hardware volume keys act on the mixes, not on the driver

- Status: Accepted
- Date: 2026-12-05

## Context

Virtual Output is the Mac's default output, and it had no volume or mute control. The Mac volume keys, the menu bar slider and the AirPods volume therefore did nothing. Apps such as Spotify, Apple Music, Safari, Chrome, Orion and Firefox (YouTube, YouTube Music) do not play into Virtual Output's ring: they reach mixer through process taps (ADR-0019), which mute them at their normal output. A gain applied inside the driver would not reach them. The level has to be applied by the core, on the mixes.

## Decision

- The driver adds a volume control and a mute control on the output scope of Virtual Output only (libASPL `VolumeControl` and `MuteControl`, not attached to the stream). They only store and report the value; the driver never scales samples, and the System channel and every other device stay as they were. The hidden Output Tap is unchanged.
- The core follows `kAudioDevicePropertyVolumeScalar` and `kAudioDevicePropertyMute` of Virtual Output (output scope, main element, or channels 1 and 2 when the main element is missing). All HAL calls run on the device worker (ADR-0014): a property listener wakes the worker, which reads the device, and the report carries the level and a counter of changes made on the device. A driver without the controls reports nothing and the feature stays off.
- State has `hardwareVolume: "headphones" | "playingApp"`, set with `setHardwareVolume`, stored in `state.json` as an optional field with a default (Headphones), so the schema version does not change (same approach as `listen` in ADR-0020). `hardwareTarget` is the channel id the controls act on now, runtime only.
  - `headphones` (default): the slider and mute are the Personal master volume and mute, which ADR-0020 makes the headphone level whatever mix is listened. The sync is two-way.
  - `playingApp`: they are the Personal send (volume, mute) of the app channel whose app started playing last. The worker follows `is_outputting` of every routed app (also with a muted send, so the key can unmute it) and numbers each start. `choose_target` in `model` is the pure rule: the highest start number among app channels, ties to the first channel in the list. With no playing app, the controls fall back to `headphones`. When the target changes, the slider and mute are set to the new target's Personal send.
- Mapping: the Core Audio scalar is already a perceptual curve and the mixer's volume is a fader position, so the scalar is the volume unchanged (0 to 1), and the mute is the mute.
- No feedback loops and no fighting: the worker remembers the level it last read or wrote, and counts a change only when the device differs from that. A write reads the device back, so the device's rounding (96 steps) never looks like a user change. A wish from the model is written once, when it changes, and only when the model has taken in every device change counted so far (`seen` equals the counter); a stale wish is dropped and the model catches up from the report. Wishes queued while the worker is busy fold into the latest one. A new or restarted driver device gets the model's level.
- Control flow: the control thread turns a report's change into `State::set_hardware_level` (the target's send or the Personal master) and recomputes `hardwareTarget`; `apply_params` sends the wish `State::hardware_level` to the worker whenever it differs from the last one sent.

## Consequences

- Moving the Personal master in the web UI or Stream Deck moves the macOS slider, and the keys move the Personal master. The same holds for the target's Personal send in `playingApp`.
- The driver has to be installed again (`install.sh`, which restarts `coreaudiod`) to get the controls.
- Slider and mute changes show up in the model within a listener wake plus a control tick (tens of milliseconds); the 2 s worker poll covers a missed notification.
- With the Personal master used as the volume in `headphones`, the macOS slider also changes what Chat or Stream listening plays (ADR-0020), never what the call or the stream gets.
- In `playingApp` the System channel and the Mic have no hardware target: only app channels are chosen, since only they have a process that can be asked whether it plays.
- Rejected: MediaRemote (the "now playing" private API). It is private and restricted since macOS 15.4, and it names the app the system thinks is current, not the ones making sound.
- Rejected: applying the gain in the driver. It would miss every tapped app, which is most of the sound that matters here.
- Rejected: a driver-side mute or volume that also scales the samples. It would attenuate the System channel twice and make the mixer's own level meaningless.

Note: the Rust crates lost their `mixer-` prefix (`mixer-model` is now `model`, `mixer-platform-macos` is `crates/platforms/macos`).
