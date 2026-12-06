# 0017. Device priority with automatic switching

- Status: Accepted
- Date: 2026-12-05

## Context

The Mic channel and the Me mix each used one device chosen by hand. When AirPods connected or disconnected, the choice stayed on a missing device (shown by its raw uid) or on the wrong one, and the user had to pick again. Other software's virtual devices (BlackHole, Loopback) were hidden.

## Decision

- Each role (mic input, personal output) keeps an ordered list of every device seen, in `state.devices.inputs` and `state.devices.outputs`. The order is the priority. A device that leaves stays in the list with `present: false` and its last known name and transport.
- `selection.micUid` and `selection.personalOutputUid` are derived: the first present device of the list, or null. The model recomputes them in `State::sync_devices` (device list changes) and in every device command, so every client sees the same result. The control thread calls it when the device worker's report arrives; if a selection changed it runs a refresh so the worker moves the bridges. HAL calls stay on the worker (ADR-0014).
- A present device becomes absent only after two consecutive worker reports lack it. A single short report (wake, the system listing late) would otherwise tear the bridges down and restore them a moment later. Reports come at least every 2 s and on device events; the model counts each report once. New and returning devices apply on the first report.
- A device seen for the first time is appended, so it never takes the role over. A manual choice (`selectDevice`) moves the device to the top. `moveDevice` reorders; `forgetDevice` drops an absent device.
- `selectDevice` no longer accepts a null uid: a role is empty only when no device is present.
- Virtual devices of other software are listed and take part in priority. Gainly's own devices stay hidden. `isVirtual` already meant third-party virtual or aggregate, because the core filters its own devices out first, so no new flag was added.
- The lists are stored in `state.json` (version 4). A file without them seeds each list with its selected device.

## Consequences

- AirPods and similar devices take the role back on reconnect with no action.
- On a first start the first non-virtual device found becomes active, where before nothing was selected.
- A version 4 `state.json` is not readable by older builds. After a downgrade the old build moves it to `state.json.corrupt` and falls back to the last version 3 backup, so changes made since are lost.
- A device saved only as a uid by an older file shows as "Unknown device" until it is seen once.
- Fast flapping of a device switches the bridges each time; the worker already coalesces topology changes.
- Rejected: switching only when the active device disappears. Reconnecting the preferred device would then need a manual pick.
