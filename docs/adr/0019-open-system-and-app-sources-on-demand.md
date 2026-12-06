# 0019. Open the System tap and app taps on demand

- Status: Accepted, amended by ADR-0029 (System no longer opens its tap while the driver publishes shared memory)
- Date: 2026-12-05

## Context

ADR-0018 opened the real mic only while someone can hear it. With the Mic idle, macOS still showed the orange microphone indicator for Gainly. The Control Center log (`com.apple.controlcenter:sensor-indicators`) lists two separate attributions for Gainly: `[mic]` while the System channel reads the driver's hidden input device (Virtual Output Tap), and `[aud]` while a process tap is being read. coreaudiod publishes a recording client (`SystemStatusWrapper::PublishRecordingClientInfo ... running: yes`) when the tap's aggregate device starts IO, not when the tap is created.

## Decision

- One rule and one hold serve the Mic, System and every app (`demand.rs`: `Wish`, `Source`, `Gate`). A channel's source is open while it makes sound and some send can be heard, with the 3 s hold before closing. A send can be heard under the same rule as the Mic: personal send on with a personal output selected, or chat or stream send on while an app uses Virtual Chat or Virtual Stream. A manual switch exists only for the Mic.
- System makes sound while another process has IO running on Virtual Output (`kAudioDevicePropertyDeviceIsRunningSomewhere` on `OUTPUT_UID`, watched with a listener). Gainly reads the separate hidden tap device, so its own reading does not count (same structure as the mic and stream feeds in ADR-0018). Checked on a real driver: Virtual Output reports running while the browser plays to it. The property cannot be separated from that player on a machine where one runs, so the independence rests on the device model and on the same check made for the Mic and Stream pairs.
- An app makes sound while one of its processes has `kAudioProcessPropertyIsRunningOutput` set. The platform follows that property on every audio process it has seen and wakes the control thread on a change, together with the process list listener.
- Taps are split in two. `CATapDescription.muteBehavior` was `MutedWhenTapped`, whose documented behavior is "sent to the audio hardware until the tap is read; muted while it is read". With on-demand reading that would let the app play at full volume past a muted or idle channel, and leak its first moments. The tap is now `Muted`: it exists whenever the app's processes exist and silences the app outside Gainly, and nothing is read. The aggregate device and its IO (the part that lights the indicator) are created only while the gate is open. A muted tap alone creates no recording client (checked with Control Center's log and `kAudioProcessPropertyIsRunningInput` of Gainly's own process, which stays 0 even while reading a tap, so the log is the evidence).
- Deviation from the first brief: the tap's existence does not depend on the sends. A channel whose sends cannot be heard keeps its app muted, which is what the user expects from a muted channel.
- Only the apps routed to a channel are followed for output changes (`follow_apps`, refreshed on every apply), and the platform scans the audio processes once per change of the process list instead of once per question. Bursts of wakes are folded into one refresh, and none is handled while the Mac sleeps.
- State: every channel has `capture: { active, reasons }` (`CaptureStatus`, runtime only; `MicReason` became `CaptureReason`, same wire values). `mic.active` and `mic.reasons` stay and mirror the Mic channel. `overrides[].active` means the tap exists. System and app strips show the LIVE or IDLE badge.

## Consequences

- An idle System gate holds no device, so it no longer reports a missing Output Tap device until sound plays to Virtual Output. A missing driver is still reported through the engine.
- The `[mic]` attribution is gone while nothing plays to Virtual Output or no send can be heard. The `[aud]` one is gone while an app is silent.
- First audio gap: reading starts when `IsRunningOutput` turns true. Measured with QuickTime Player: `capture()` takes 25 to 42 ms and the first non-silent block arrives about 205 ms after it starts. Those first moments are lost, not leaked, because the tap is already muting the app. Same trade-off as the Mic's first words (ADR-0018).
- Some apps keep output IO running while paused (QuickTime Player for about 8 s, browsers while a tab holds a stream), so their reading stays open as long as the property says so.
- A tapped app that plays to Virtual Output may keep System's tap open while its sound is muted; the System channel then reads silence.
- Rejected: dropping the app tap when no send can be heard. The app would play at full volume past its muted channel.
- Rejected: `MutedWhenTapped` with taps created on demand. Leaks the app's first moments unmuted.
- Rejected: pre-creating the aggregate device and only starting its IO. The IO start is most of the delay, and an extra device per app buys little.

## Update: System through shared memory (ADR-0029)

With a driver that publishes shared memory, System is read from it all the time and its tap is not opened, so the first moments of a sound are no longer lost and the `[mic]` attribution never appears. The gate still decides `capture`. The on-demand reading above is the fallback for an older driver or when the setup fails. App taps are unchanged.
