# 0038. Per-device icon override

- Status: Accepted
- Date: 2026-12-05

## Context

The Devices panel and the strips pick a device icon by role and name (mic, speaker, headphones). It is wrong for a monitor, a car kit or a Bluetooth speaker, and the user cannot fix it. The same rows now show the transport as a badge (docs/design.md), so the main icon can say what the device is while the badge says how it connects.

## Decision

- The user can override the main icon of a device. The override is stored by device uid in `state.devices.icons` (`uid` to `IconId`), shared by the input and the output entry only when they have the same uid. The transport badge is not editable.
- It reuses `IconId`, the curated set of channel and mix icons, extended with `headset`, `laptop`, `smartphone`, `car` and `boombox`. The artwork lives in `scripts/icons.mjs`.
- New command `setDeviceIcon { uid, icon }`; a null icon goes back to the automatic one. The uid must be in a priority list and not be one of Gainly's own devices. An unknown icon id fails to parse, so it is rejected like in `setChannelAppearance`.
- The map only holds uids of the priority lists: `forgetDevice`, `sync_devices` (list cap) and `seed_devices` drop icons of devices that left both lists, and a loaded file drops the rest.
- State version 5 adds `deviceIcons` to `state.json`. A file without it loads with no overrides. Icon ids are read as text, so an unknown one (damaged file) only drops that entry; a value that is not a map makes the file unreadable, like any other damaged section, and the usual backup fallback applies.
- Transport names are no longer merged: Core Audio's DisplayPort is `displayport` (was `hdmi`), and `continuity`, `thunderbolt`, `pci`, `firewire` and `avb` are new (before they were `other`). A remembered device takes the new name on the next device report, because `sync_devices` replaces its entry.

## Consequences

- A version 5 `state.json` is not readable by older builds: they move it to `state.json.corrupt` and fall back to the last version 4 backup, so changes since are lost.
- The channel icon picker also offers the five new icons.
- An override follows the uid, so a device that reconnects keeps it, and a forgotten device loses it.
- Rejected: a field on `Device`. It is rewritten on every report by `sync_devices`, so a user choice would be lost or need special merging.

## Amendment (2026-12-07)

In the Devices lists the transport now leads and what the device is becomes the badge, because each list already says input or output and a column of identical mic or headphones icons told nothing apart. A user-picked icon still leads, with the transport as its badge, so the override keeps its purpose.
