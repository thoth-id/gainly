# 0027. A fixed Alerts channel for the macOS alert sounds

- Status: Accepted, amended by ADR-0029 (Alerts no longer opens its tap while the driver publishes shared memory)
- Date: 2026-12-06

## Context

macOS plays alert and interface sounds on the system sounds device (`kAudioHardwarePropertyDefaultSystemOutputDevice`, "Play sound effects through"), which is separate from the default output. Gainly never touched it, so on this Mac the alerts went straight to the MacBook speakers, outside Gainly: not in the headphones with the rest, and not controllable. Sending them to Virtual Output with the other apps would put them into Chat and Stream, which the user does not want: an alert should be heard in Personal and stay out of a call or a stream.

## Decision

- The driver (ADR-0004) gets a fixed pair, like Virtual Output and its tap: Virtual Alerts (output, visible, `br.dev.thoth.gainly.device.alerts`) and Virtual Alerts Tap (input, hidden, `...alerts.tap`), sharing one ring and the driver clock. Names and UIDs come from `branding.toml` (ADR-0008). The set is now eight devices.
- Virtual Alerts has `CanBeDefault` false and `CanBeDefaultForSystemSounds` true. These are separate Core Audio properties (`kAudioDevicePropertyDeviceCanBeDefaultDevice` and `...CanBeDefaultSystemDevice`), so it does not appear as an output to pick for the default output, but it can be chosen for sound effects. It has no volume or mute control.
- A new fixed channel kind `alerts` (id `alerts`), one per state, never removed, name and icon fixed (bell), color editable, like System. It sits after System. Defaults: personal send on, chat and stream sends muted. State version 6 adds it to older files after System, with those defaults.
- The Alerts channel reads Virtual Alerts Tap on demand with the same gate as System (ADR-0019): it is open while some process has IO running on Virtual Alerts (`Source::VirtualAlerts`) and a send can be heard, with the 3 s hold. Engine slot 3, after the soundboard's.
- The core makes Virtual Alerts the system sounds device (on the device worker, ADR-0014): when the driver provides it, each time the worker applies a topology, which includes a change of the system sounds device (watched with a property listener) and a device list change. If something else holds the setting, including the user in Sound settings, the core sets it back. The first time it takes the setting it remembers the previous device and gives it back when the worker stops, so alerts are not lost with Gainly closed (not after a crash).
- The listeners on "running somewhere" (Virtual Chat, Virtual Stream, Virtual Output, Virtual Alerts) belong to the device worker, not to the control thread, and are made again whenever one of those devices gets a new ID (checked on every apply and poll). coreaudiod gives the driver's devices new IDs when it restarts, and a listener on an old ID never fires again. Alerts last about a second, shorter than the 2 s poll, so without the listener they were missed until Gainly restarted. System, the Mic's chat use and the stream use had the same flaw, hidden because their sounds last longer than a poll. A listener fire makes the worker look at its gates at once.
- Setting the system sounds device first reads the current one and stops when it is already Virtual Alerts, so a quiet check is two Core Audio calls instead of a dozen (each can wait for a timeout while coreaudiod restarts, which the stuck message counts as one long call). A failed change is not tried again for 5 s.
- Virtual Alerts and its tap stay out of `devices.inputs`, `devices.outputs` and `devices.own`, like the feeds and the Output Tap. No state field exposes the system sounds device.

## Consequences

- The driver must be installed again for the channel to work. With the old driver the Alerts channel stays idle and the system sounds device is left alone.
- Alerts follow the Personal mix, so they play on the headphones that are listening and respect the Personal master volume and mute. They can be sent to Chat or Stream by turning those sends on.
- Alerts are short. The gate opens when Virtual Alerts starts running, so the first moments of the first alert after a quiet period may be lost, as with System (ADR-0019). Not measured yet.
- Forcing the setting means the user cannot move the alert sounds to another device in Sound settings while Gainly runs. Changing it there is undone at once. Turning it off needs a setting, which is not built.
- A crash leaves the system sounds device on Virtual Alerts until Gainly runs again or the driver is removed.

## Update: Alerts through shared memory (ADR-0029)

With a driver that publishes shared memory, Alerts is read from it all the time and its tap is not opened, so the first moments of the first alert are heard. The gate still decides `capture`. The on-demand reading above is the fallback for an older driver or when the setup fails.
