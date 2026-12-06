# 0021. Paired Bluetooth devices in the priority lists

- Status: Accepted
- Date: 2026-12-05

## Context

ADR-0017 lists every device Core Audio has shown. Bluetooth headphones that are paired but not connected have no Core Audio device, so they cannot be ordered until they connect once, and the user cannot bring them in from Gainly. Gainly already reads the paired list from `system_profiler` for device facts. Core Audio also shows one generic device named "AirPlay" while a receiver is selected in the Sound menu.

## Decision

- Paired Bluetooth audio devices are added to the priority lists as absent entries (`present: false`, transport `bluetooth`), at the end like any new device. Audio means the minor types Headphones, Headset, Hands-free, Car Audio, Speaker, Loudspeaker, Portable Audio and HiFi Audio. Every audio device gets an output entry; Headphones, Headset, Hands-free and Car Audio also get an input entry, because AirPods and similar report Headphones and have a microphone.
- The entry uses the uid Core Audio gives the device once connected (the address with dashes plus `:output` or `:input`), so a device that connects lands on its own entry. A uid already in the list is never added again.
- The Bluetooth report is read every 60 s and when a Bluetooth device comes or goes, whether or not one is connected.
- An entry added this way and never heard is dropped when the device is unpaired. The set of such entries is runtime only, so after a restart they are ordinary remembered devices. An empty paired list changes nothing, because it may be a failed or early read. No state schema change: the existing `Device` fields and `devices.info[uid].bluetooth` are enough.
- A new command `connectDevice { uid }` connects such a device with `IOBluetoothDevice.openConnection` (crate `objc2-io-bluetooth`). The call blocks, so it runs on its own thread, and the command's result is sent when it ends. The state does not change; the device arrives in the lists through the normal device report, and ADR-0017 takes over. The app declares `NSBluetoothAlwaysUsageDescription` and the Bluetooth entitlement of the hardened runtime.
- AirPlay receivers cannot be listed with public APIs. Only the active one is named: a device with transport `airplay` takes its name from the output data source name (`kAudioDevicePropertyDataSource`), falling back to "AirPlay". The data source list is written to the debug log when it changes, to find out later whether it names every receiver; nothing depends on it.

## Consequences

- The user can order paired headphones before they connect, and connect them from the Devices panel.
- Forgetting a device that is still paired lists it again at the end; unpairing removes it (for entries that were never connected in this run).
- The first connection attempt shows the system's Bluetooth permission prompt. `openConnection` may fail for a device that is out of range or off; the error is shown as the command's error.
- `system_profiler` runs once a minute even without Bluetooth audio, which costs about a second of CPU on a separate thread.
- Not possible with public APIs: choosing or listing AirPlay receivers from Gainly. The user still picks them in the Sound menu.
- Rejected: a new `seeded` or `paired` field in `Device`. It would need a state version bump to survive restarts, for little gain.
