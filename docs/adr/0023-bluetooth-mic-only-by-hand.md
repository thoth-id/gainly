# 0023. Bluetooth mics only by hand

- Status: Accepted
- Date: 2026-12-05

## Context

ADR-0017 makes the first present device of the Mic list active. AirPods and other Bluetooth headsets sit high in that list, so they took the mic whenever they connected. When macOS opens a Bluetooth mic it switches the headset to the hands-free profile (HFP): audio quality drops, and a stem press mutes the mic instead of playing or pausing media in Spotify, YouTube and similar apps.

## Decision

- The derived `selection.micUid` is the first present device that is not Bluetooth, unless it is the Bluetooth device the user picked by hand. Every Bluetooth transport counts (Classic and LE both report `bluetooth`). The check is one helper in `model`.
- A hand pick is `selectDevice` on a Bluetooth mic. It is kept in runtime state only (not in `state.json`, so no version bump). It is cleared when `selectDevice` picks another mic and when the picked device becomes absent, so a reconnect does not take the mic back and the user picks it again. `moveDevice` does not count as a pick.
- When only Bluetooth mics are present, `micUid` is null until one is picked. ADR-0017 already allows an empty mic.
- Only the Mic role changes. Outputs keep the ADR-0017 rule, because playing to a Bluetooth device does not start HFP.
- The Devices panel gives a connected Bluetooth mic that is not in use a tooltip that says to choose Use as Mic input.

## Consequences

- Connecting AirPods no longer changes the mic or the headset profile. Audio stays in high quality and the stem press keeps controlling playback.
- A user who wants the AirPods mic picks it each time the device reconnects. After a restart the pick is gone too.
- With only Bluetooth mics present, the Mic strip is empty and the mic channel captures nothing until a pick.
- Rejected: a saved preference that allows Bluetooth auto-selection. It brings back the problem for a rare benefit, and it needs a state version bump.
- Rejected: keeping the pick across reconnects. The device would silently take the mic again on a later connect, which is the behavior this ADR removes.
- Rejected: filtering Bluetooth devices out of the Mic list. They must stay listed so the user can pick them by hand and order them.

Note: the Rust crates lost their `mixer-` prefix (`mixer-model` is now `model`, `mixer-platform-macos` is `crates/platforms/macos`).
