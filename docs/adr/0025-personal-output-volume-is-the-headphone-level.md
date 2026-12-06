# 0025. The personal output device's volume is the headphone level

- Status: Accepted
- Date: 2026-12-06

## Context

ADR-0024 links Virtual Output's volume to the Personal master. On hardware, the AirPods' own volume swipe does not touch Virtual Output: macOS sends Bluetooth absolute volume to the AirPods device itself, the one selected as the personal output. That left two levels in series, the device volume and the Personal master (a software gain), and users expect one headphone volume.

## Decision

- When the selected personal output device has an output volume control (`output_level` returns a value), its volume scalar is the Personal master volume, two-way and whatever `hardwareVolume` says: a swipe or the Sound menu moves the master, and a master change (web, Stream Deck, Virtual Output keys in `headphones`) is written to the device. Virtual Output keeps its link from ADR-0024, so in `headphones` all three move together.
- The engine then does not apply the Personal master volume itself: its gain is 1.0 in the Personal mix and in the monitor level of a listened Chat or Stream mix (ADR-0020). Capture rules still read the model value, which equals the device volume.
- Mute stays in software and the device's own mute is neither read nor written, because a device reports no mute control apart from "not muted". The Personal mute still silences the headphones.
- A second `LevelSync` on the device worker follows the personal device by uid, volume only, with the same guarantees as ADR-0024 (echo protection, read-back after a write so rounding such as Bluetooth's coarse steps never counts as a user change, one write per wish, no write while the model lacks a newer device change). The worker's change counter is never reset, and the control thread treats the first report of a device as no change, so the model's level goes to a new device (user pick, smart switch, reconnect) and the old device's last change cannot leak into it.
- A device without a volume control, or no personal output, works as before: a software master.
- State does not change: nothing in the UI needs to know.

## Consequences

- The Personal mix's meters and the Chat or Stream mix heard in the headphones are measured before the device volume, so they no longer move with the Personal master. Chat and Stream devices and their meters are unaffected.
- Connecting a device writes the model's level to it, so headphones that were at another volume change on connect.
- A device mute made outside Gainly is not reflected in the model.
