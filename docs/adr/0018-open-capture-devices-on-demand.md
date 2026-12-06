# 0018. Open capture devices on demand

- Status: Accepted
- Date: 2026-12-05

## Context

Gainly kept the selected real mic open and the video pipeline (camera, screen and window captures, compositor) running whenever it was up. macOS showed the orange mic indicator and the camera light all day, even when nobody could hear or see anything. The user chose automatic opening plus a manual switch.

## Decision

- The real mic is opened only while someone can hear it, and only if the manual switch `mic.enabled` is on. Someone can hear it when:
  - an app other than Gainly has IO running on Virtual Chat and the Mic's chat send is on, or the same for Virtual Stream and the stream send; or
  - the Mic's personal send is on and a personal output is selected.
  A send is on when it is not muted, its volume is above zero and its mix is not muted and has volume.
- "An app uses the device" is `kAudioDevicePropertyDeviceIsRunningSomewhere` on the visible virtual devices (`MIC_UID`, `STREAM_UID`). Gainly only opens their hidden feed devices, which are separate Core Audio devices, so its own feed IO never counts. Checked on a real driver: the property flips when a client opens the device and stays false while only the feed is open. It sits behind `AudioDevices::is_running_somewhere` and `watch_running` so tests use a fake.
- The device worker decides, since HAL calls stay on it (ADR-0014). The control thread sends the Mic's sends as a `MicWish` in the topology. The worker reads the usage, applies a hold, and connects or releases the mic input. A property listener wakes the control thread for an immediate refresh; a 2 s poll covers devices that appear later (a driver restart) and missed events.
- Opening is immediate on the next refresh. Closing waits 3 s after the last need ends, so short gaps do not make the mic flap. Switching off closes at once.
- The video pipeline runs only while the output window is open or a client is polling the preview (`GET /api/v1/preview.jpg`, the existing "wanted" window of 2 s), and `video.enabled` is on. A virtual camera client would count too if the camera returns (ADR-0006). The same 3 s hold applies. When it stops, the engine drops every capture (the camera light and the screen recording indicator go off) and pauses its clock; the next need restarts it.
- State: `mic.enabled` and `video.enabled` are stored (default true, no schema bump: missing fields load as true, like `hidden` and `outputWindow.open`). `mic.active`, `mic.reasons`, `video.active` and `video.reasons` are runtime only. Commands: `setMicEnabled`, `setVideoEnabled`.

## Consequences

- The indicators are on only while the mic or camera is really in use. A sleeping setup costs nothing.
- Starting a call opens the mic one worker round trip plus the device open later (tens of milliseconds, longer for Bluetooth). The first words after launching a call can be missed on slow devices; the switch cannot fix that.
- With the default sends, the Mic's personal send is on, so a selected personal output keeps the mic open (hearing yourself). Mute that send to get the idle behavior.
- The first preview frame after opening the Video view waits for the camera to start (about a second).
- An open output window with the video switched off shows its last frame and nothing more.
- Rejected: always open with a manual switch only. It does not remove the indicator in normal use.
- Rejected: opening on a call app's launch. Apps launch long before they use the device.

## Update: System and app channels (ADR-0019)

The same rule now covers System and the app channels. See `0019-open-system-and-app-sources-on-demand.md`.
