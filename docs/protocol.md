# Control protocol v1

Every client (web UI, Stream Deck plugin) talks to the core with this protocol (ADR-0007, ADR-0013). TypeScript types are generated from the Rust types with ts-rs into `packages/client/src/generated/` (`cargo test -p model` writes them, the directory is set by `TS_RS_EXPORT_DIR` in `.cargo/config.toml`) and exported by `@app/client`, which both clients import; this file describes them.

## Transport

- Base URL `http://127.0.0.1:<port>` (port from `branding.toml`, default 47811). The core binds `127.0.0.1` only.
- Requests with a `Host` other than `127.0.0.1:<port>` or `localhost:<port>` get 403. Requests with an `Origin` other than those hosts get 403 (requests without `Origin`, such as the Stream Deck plugin, are allowed if the token is valid).
- Token: random 32 bytes, hex, in `~/Library/Application Support/<support_dir_name>/token` (mode 0600), created on first start.
  - Web UI: `GET /` sets cookie `<code_name>_token` (`HttpOnly`, `SameSite=Strict`, `Path=/`).
  - Other clients: `Authorization: Bearer <token>` on HTTP, or `?token=<token>` on the WebSocket URL.
- For trial runs next to another core, `<CODE_NAME>_API_PORT` replaces the port and `<CODE_NAME>_SUPPORT_DIR` replaces the support folder (`code_name` is in `branding.toml`) (token and `state.json`).
- `GET /api/v1/state` returns the current `State`.
- `POST /api/v1/command` with a `Command` body returns `{ "ok": true }`, or `{ "ok": false, "error": "..." }` with status 400.
- `GET /api/v1/ws` upgrades to WebSocket. Messages are JSON text frames.
- `GET /icons/<bundleId>.png?size=32|64` returns the app's icon as a PNG of that many pixels square (default 32; use 64 for 2x screens). It works for running apps and for installed apps that are closed. It needs the token like the `/api/` routes, so the web UI's cookie lets `<img>` load it. `<bundleId>` must be reverse-DNS characters only (letters, digits, `-`, `_`, dot-separated). 404 when the ID is invalid or no app has it (clients show a fallback), 400 for another `size`. The response has `Cache-Control: private, max-age=3600`. Icons are cached on disk in `~/Library/Caches/<support_dir_name>/icons/` (under `<support dir override>/caches/icons/` when that is set) per bundle ID and size, and rendered again when the app's `CFBundleVersion` or `CFBundleShortVersionString` changes. `RunningApp.iconVersion` carries that version (read when the app first appears, not on every refresh): clients add it as `&v=<iconVersion>` (URL-encoded) so the browser cache drops the old icon after an update. The server ignores `v`.
- `GET /artwork/<id>` returns a cover image the core saved for the Now Playing page (see Now Playing below), as `image/jpeg` or `image/png`. It needs the token like `/icons/`. `<id>` is lowercase hex (up to 64 characters), with an optional `.jpg` or `.png`; 404 for any other value or an unknown cover. Same `Cache-Control` as icons. The files live in `~/Library/Caches/<support_dir_name>/artwork/` (under `<support dir override>/caches/artwork/` when that is set); the core keeps the newest 64.

## WebSocket messages

Server to client:

| `type` | Fields | When |
|---|---|---|
| `hello` | `protocol: 1`, `product: string` | first message |
| `state` | `state: State` | right after `hello`, then after every change |
| `meters` | `meters: Meters` | about 30 times per second |
| `result` | `id: string`, `ok: boolean`, `error?: string` | reply to a `command` |

Client to server:

| `type` | Fields |
|---|---|
| `command` | `id: string` (client-chosen), `command: Command` |

Every `state` message carries the full state with a `revision` that grows by one per change. Clients render only from the latest `state` and never change their display before it arrives. A client that reconnects gets a fresh `hello` and `state`. Both clients use `Connection` from `@app/client` (`packages/client/src/connection.ts`): it checks the `hello` protocol version, ignores a `state` older than the one it holds on the same connection, and reconnects with a growing delay.

`engine.message` is `audio system is not responding: <operation>` while the device worker has been in one system audio call for more than 5 s. After 90 s in the same call the core logs the reason and exits with code 70, and launchd starts it again (ADR-0028); clients reconnect as after any restart.

## State

```ts
type MixId = "personal" | "chat" | "stream";
type Listen = "personal" | "chat" | "stream" | "none";
type HardwareVolume = "headphones" | "playingApp";

interface State {
  revision: number;
  product: string;
  engine: {
    running: boolean;
    driverInstalled: boolean;   // all the app's virtual devices found
    sampleRate: number;
    xruns: number;
    message: string | null;     // human-readable problem, e.g. "mic device not found"
  };
  devices: {
    inputs: Device[];           // priority list of every input ever seen, the app's devices excluded; see Device priority
    outputs: Device[];          // priority list of every output ever seen, the app's devices excluded
    own: OwnDevice[];           // the app's own user-facing devices, read-only; see Own devices. Runtime only
    info: { [uid: string]: DeviceInfo };  // what the system says about each device, the app's own included; see Device info. Runtime only
    icons: { [uid: string]: IconId };     // icon the user chose per device; see Device priority. Stored, default {}
  };
  selection: {
    micUid: string | null;      // derived: first present device of devices.inputs, or null
    personalOutputUid: string | null;  // derived: first present device of devices.outputs, or null
  };
  mic: {
    enabled: boolean;           // manual switch; false keeps the real mic closed. Stored, default true
    active: boolean;            // the real mic is open now. Runtime only
    reasons: ("chat" | "stream" | "personal")[];  // what wants it now: empty while idle, and while held open after the last need ended. Runtime only
  };
  channels: Channel[];          // order = display order
  mixes: Mix[];                 // always personal, chat, stream in that order
  overrides: AppOverride[];
  runningApps: RunningApp[];    // regular apps now running; updated within about 2 s of a launch or quit
  dialMix: MixId;               // mix the Stream Deck dials control; setListen moves it (see Listening to)
  listen: Listen;               // what the personal output device plays; see Listening to. Stored, default "personal"
  hardwareVolume: HardwareVolume; // what the Virtual Output volume and mute act on; see Volume keys. Stored, default "headphones"
  hardwareTarget: string | null;  // channel id they act on now, null for the headphones; runtime only
  video: VideoState;            // see Video below
  talk: Talk;                   // the talk in progress and "you're muted"; see Talk and Privacy below
  privacy: Privacy;             // see Talk and Privacy below
  sounds: Sound[];              // the soundboard, order = display order; see Soundboard below
  playing: string[];            // ids of the sounds playing now; runtime only
  mediaPause: MediaPause;       // what Pause media paused and skipped; runtime only; see Pause media below
  nowPlaying: NowPlaying;       // what plays now, read while a client watches; runtime only; see Now Playing below
  discord: Discord;             // the Discord app's voice settings over its local RPC; runtime only; see Discord below
}

interface Device { uid: string; name: string; transport: Transport; isVirtual: boolean; present: boolean }
type Transport = "builtin" | "usb" | "bluetooth" | "hdmi" | "displayport" | "airplay" | "virtual" | "aggregate"
  | "continuity" | "thunderbolt" | "pci" | "firewire" | "avb" | "other";   // Bluetooth covers Classic and LE, continuity an iPhone used as a mic (wired or wireless), other any type the core does not name
// isVirtual: a virtual or aggregate device of other software (BlackHole, Loopback). The app's own devices never appear in the priority lists.
// name and transport are the last known ones, kept while present is false.

interface OwnDevice { uid: string; name: string; direction: "input" | "output"; present: boolean }

### Device info

`devices.info` has one entry per device uid that the system gave facts about, for the priority lists and for the app's own devices. A device that left keeps its last entry (at most 64 absent ones), so a client can still show it; the map is empty after a restart until the first read. It is never stored. The core reads Core Audio on the device worker when a device appears or goes, and again every 30 s; it sends the state only when something in it changed.

```ts
interface DeviceInfo {
  manufacturer: string | null;
  modelUid: string | null;
  sampleRate: number | null;        // current rate in Hz
  sampleRates: number[];            // the usual rates the device accepts, in Hz
  bufferFrames: number | null;
  clockDomain: number;              // 0 when the device does not say
  input: DeviceSide | null;         // null when the device has no stream in that direction
  output: DeviceSide | null;
  creator: DeviceCreator | null;    // virtual devices whose plug-in could be told
  bluetooth: BluetoothInfo | null;  // Bluetooth devices only
}
interface DeviceSide {
  channels: number;
  latencyMs: number;                // device latency, safety offset and one buffer, to 0.1 ms
  volumeControl: boolean;
  muteControl: boolean;
  dataSource: string | null;        // "Headphones", "Internal Speakers"
}
interface DeviceCreator {
  driverBundleId: string;           // the audio plug-in's bundle ID
  driverName: string | null;
  appBundleId: string | null;       // the installed app it belongs to; GET /icons/{appBundleId}.png has its icon
  appName: string | null;
}
interface BluetoothInfo {
  address: string;                  // "0A:1B:2C:3D:4E:51"
  productId: string | null;         // "0x200F"
  vendorId: string | null;          // "0x004C"
  model: string | null;             // marketing name, only for product IDs the core knows (Apple's AirPods and Max); unknown IDs stay null
  firmware: string | null;
  kind: string | null;              // "Headphones", "Headset"
  connected: boolean;               // false when the system lists the device as paired only
  battery: { left: number | null; right: number | null; case: number | null; single: number | null };  // percent, as the system reports; all null when not connected
}
```

Core Audio gives no way to tell which plug-in owns a device. The core uses the icon a plug-in sets on its devices, which lives inside the plug-in's bundle, and finds the app from the bundle ID: the plug-in's ID with trailing parts removed, or an installed app of the same vendor namespace whose last part starts the plug-in's (`com.elgato.WaveLink3` for `com.elgato.WaveLink3VirtualAudio`). The app's own devices have no icon, so `creator` is null; clients know them from `devices.own`.

Bluetooth facts come from `system_profiler -json SPBluetoothDataType`, read in the background when a Bluetooth device appears or goes, and every 60 s; the last good read is kept when a read fails. A Bluetooth device's uid starts with its address (`0A-1B-2C-3D-4E-51:output`), which matches the report. Without a match the product ID still comes from the model UID (`2030 4c` is product 0x2030, vendor 0x4C).

### Connecting a paired device

`connectDevice` asks macOS to open a connection to a paired Bluetooth device that is listed with `present: false` and has `devices.info[uid].bluetooth`. It fails with "device not found" for an unknown uid, "device is connected" when present and "not a paired Bluetooth device" without Bluetooth info. The state does not change when it succeeds: the result goes out when the connection ends (a few seconds, a command times out after 10 s), and the device joins `devices` through the usual report once Core Audio lists it, after which priority and smart switch work as always. A failed attempt returns the system's error as the command result. The first attempt shows the system's Bluetooth permission prompt.

### Own devices

`devices.own` lists the devices the app creates for other apps: Virtual Chat and Virtual Stream (`direction: "input"`, apps record from them) and Virtual Output (`"output"`, apps play to it). Clients show them locked, after the priority list of their direction. `present` is false while the driver is not installed. The hidden feed devices, the Output Tap and the per-app tap devices never appear, and neither do Virtual Alerts and its tap: only the system sounds use them (ADR-0027).

They are not in `devices.inputs` or `devices.outputs`, take no part in priority and are never saved. `selectDevice`, `moveDevice` and `forgetDevice` with one of their uids fail with "`<uid>` is a <product> device and cannot be used as an input or output", because routing them back into the app would loop the audio.

### Capture on demand

The real mic, the apps' sound and the video pipeline are opened only while needed (ADR-0018, ADR-0019), so the system's mic, audio recording and camera indicators are off otherwise. System and Alerts are read from the driver's shared memory when the installed driver publishes it (ADR-0029): nothing is opened for them, so they are read all the time and cost no indicator. With an older driver, or when the setup fails (logged once, tried again after 5 s), they are read from their hidden tap devices on demand as the rest of this section describes. The same happens when the driver restarts (its nonce changes), or a source that runs has a shared ring that does not move for 3 s: the core reads the taps at once and sets the link up again.

- The mic opens when its sound can reach a listener and `mic.enabled` is true: `chat` when an app other than the app is using Virtual Chat and the Mic's chat send is on; `stream` the same for Virtual Stream; `personal` when the Mic's personal send is on and `selection.personalOutputUid` is set. A send is on when it is not muted, its volume is above 0 and its mix is neither muted nor at volume 0. The overlay of Talk and Privacy does not count (ADR-0030): a mix where the Mic's send has `pushToTalk` wants the mic while its virtual device is in use, though its effective send is silent, so the first word of a talk is not lost; the same holds during Privacy. A send muted by the user does not want it, except in a mix the talk in progress opens. It closes 3 s after the last reason ends (`active` stays true with empty `reasons` meanwhile), and at once when `enabled` becomes false.
- Without a mic device the Mic channel is idle and `active` is false.
- Every Mic, System, Alerts and app channel reports `capture: { active, reasons }` (`CaptureStatus`, runtime only, never stored; the soundboard's stays idle). `reasons` use the same values and the same send rule as the Mic's, and the Mic's `capture` mirrors `mic.active` and `mic.reasons`. A channel that opens a device is read only while its source makes sound and `reasons` is not empty, and it closes 3 s after that ends (`active` stays true with empty `reasons` meanwhile). System and Alerts read from shared memory are read all the time; for them `active` means the source is live under the same rule, and nothing is opened. There is no manual switch for System, Alerts or apps.
  - System: the source makes sound while some app has IO running on Virtual Output. On the fallback path the core reads Virtual Output's hidden tap device, a separate Core Audio device, so its own reading never counts.
  - Alerts: the same, with Virtual Alerts and its hidden tap (ADR-0027). The channel is the macOS alert and interface sounds, which play to Virtual Alerts because the core makes it the system sounds device (see below).
  - App channel: the source makes sound while one of the app's processes is playing sound (`kAudioProcessPropertyIsRunningOutput`). The app's process tap (which keeps the app silent outside the app) exists whenever the app runs and is routed here, so a muted channel stays silent; only the reading of it is on demand. `overrides[].active` means that tap exists. The first ~200 ms of sound after the app starts playing are not heard, because reading starts when the app does.
- Older `state.json` files have no `micEnabled`; it loads as true.

### System sounds device

macOS plays alert and interface sounds on the system sounds device (`kAudioHardwarePropertyDefaultSystemOutputDevice`, "Play sound effects through"), which is separate from the default output. While the driver provides Virtual Alerts, the core sets that device to Virtual Alerts when it starts and when the driver appears, and sets it again whenever something else changes it, including the user in Sound settings (it watches the property). When the core stops it gives the setting back to the device that had it before, if Virtual Alerts is still the system sounds device. An older driver without Virtual Alerts leaves the setting alone. Virtual Alerts is not offered as a default output or input, only as the system sounds device. `state` has no field for this.

### Listening to

`listen` chooses which mix plays in the personal output device (ADR-0020). Only that device changes: the chat and stream mixes keep going to Virtual Chat and Virtual Stream, and the Personal mix keeps being computed, so its meters stay live.

- `personal` (default; older `state.json` files have no `listen` and load as this): the Personal mix.
- `chat` or `stream`: that mix exactly as its own device gets it, at the Personal master volume as the headphone level. The Personal master mute silences the headphones. The Personal sends are not played. When the personal output device has its own volume, that volume is the Personal master and is not applied again here (see Volume keys).
- `none`: silence. The device stays open.

`setListen` with `personal`, `chat` or `stream` also sets `dialMix` to that mix, so the dials control what the headphones play. `none` leaves `dialMix` alone, and `setDialMix` never changes `listen`.

Changes ramp over one audio block. The `personal` capture reason (see above) follows `listen`: it holds when the send into the listened mix is on and a personal output is selected, and for `chat` and `stream` the Personal master must not be muted or at 0. With `none` no channel has the `personal` reason.

### Volume keys

Virtual Output has a volume and a mute control on its output scope (ADR-0024), so the Mac volume keys, the menu bar slider and the AirPods volume work with it as the default output. The driver does not scale the samples: apps that reach the app through process taps never pass through the device, so the core applies the level to the mixes. `hardwareVolume` chooses where it goes:

- `headphones` (default; older `state.json` files have no `hardwareVolume` and load as this): the Personal master volume and mute, which are the headphone level (ADR-0020). It is two-way: moving the Personal master in a client moves the slider, and the keys move the Personal master.
- `playingApp`: the Personal send (volume and mute) of the app channel whose app started playing last. "Playing" is `kAudioProcessPropertyIsRunningOutput` of one of the channel's processes, the same signal as the capture rule above, read for every routed app (also when its send is muted). `hardwareTarget` is that channel's id. While no routed app plays, `hardwareTarget` is null and the controls act as in `headphones`. When the target changes, the slider and mute jump to the new target's Personal send.

The personal output device's own volume is also the Personal master (ADR-0025), in both modes: when the selected personal output device has an output volume control (AirPods, the MacBook speakers), a change made on it (the AirPods volume swipe, the Sound menu) sets the Personal master volume, and a Personal master change is written to it, the same way as for Virtual Output. While it applies, the engine does not attenuate the Personal mix, or a Chat or Stream mix heard in the headphones, by the Personal master volume again, so those meters no longer move with it. The Personal mute stays a software mute and the device's own mute is left alone. A device without the control, or no personal output, keeps the software master. When the personal output changes, the model's volume is written to the new device. `state` has no field for this.

The slider value (Core Audio scalar, 0 to 1, already a perceptual curve) is stored as the channel volume unchanged, and the mute as the mute. The core reads `kAudioDevicePropertyVolumeScalar` and `kAudioDevicePropertyMute` of Virtual Output on the device worker (ADR-0014), on the output scope's main element, or on channels 1 and 2 when the device has no main element. A driver installed before the controls existed has none, and nothing happens. A change made on the device is taken into the model; a model change is written to the device once, and never while the model has not yet taken in a newer change made on the device, so dragging the slider is not fought. The device rounds the value it stores (96 steps), and the model keeps its own. After a driver restart the model's level is written to the new device.

### Device priority

The order of `devices.inputs` and `devices.outputs` is the priority. The core keeps `selection` equal to the first present device of each list (null if none; the mic skips Bluetooth devices, see below), and re-derives it whenever the device list or the order changes (ADR-0017):

- A device that disconnects stays in its list with `present: false`; the next present one becomes active. A device becomes absent only after two device reports in a row lack it (about 2 to 4 s), so a short glitch in the system's device list does not interrupt audio. New and returning devices count on the first report. When a higher-priority device reconnects it becomes active again.
- A device seen for the first time goes to the end of its list, so it never takes the role over. In the very first batch, non-virtual devices come before virtual ones, then by name.
- The mic never falls to a Bluetooth device (ADR-0023): opening a Bluetooth mic puts the headset in call mode, which lowers its audio quality and turns its stem press into mute. `micUid` is the first present device that is not Bluetooth (any Bluetooth transport, Classic or LE), or the Bluetooth device the user picked with `selectDevice`. That pick is runtime only: it is cleared when another mic is picked and when the device goes absent, so a reconnect does not take the mic back. If only Bluetooth mics are present, `micUid` is null until one is picked. Outputs are not affected.
- `selectDevice` moves a present device to the top. `moveDevice` places any device at an index. `forgetDevice` drops a device that is not present.
- Paired Bluetooth audio devices that are not connected are listed with `present: false` (ADR-0021), so they can be ordered before they ever connect. The audio types are Headphones, Headset, Hands-free, Car Audio (output and input) and Speaker, Loudspeaker, Portable Audio, HiFi Audio (output only), as `system_profiler` reports them; mice, phones and computers are skipped. Each entry uses the uid Core Audio gives the device once connected (`0A-1B-2C-3D-4E-51:output` or `:input`), so the connected device lands on the same entry, and `devices.info[uid].bluetooth` is filled with `connected: false`. A new one goes to the end of the list. An entry that was only ever seeded in this run is dropped when its device is unpaired, unless the paired list came back empty. A device that was connected once is an ordinary remembered device and stays after unpairing until it is forgotten. `forgetDevice` on a device that is still paired lists it again on the next report; unpair it in System Settings instead.
- A device whose transport is `airplay` is named after the receiver selected in the Sound menu (the output data source name) while it is present, and keeps "AirPlay" when the system gives no name. Core Audio exposes no list of receivers through public APIs, only the selected one.
- At most 64 devices are remembered per role; absent ones at the end of the list are dropped first.
- The lists are stored in `state.json` (version 4). A file without them seeds each list with its selected device.
- `devices.icons` maps a device uid to the icon the user chose with `setDeviceIcon` (ADR-0038); a device without an entry has the client's automatic icon. It is stored (`deviceIcons`, version 5; older files load with none) and only keeps uids of the two lists. An older build cannot read a version 5 file: it moves it to `state.json.corrupt` and falls back to the last version 4 backup (`state.json.bak`), losing changes made since.

interface Channel {
  id: string;                   // "mic", "system", "alerts", "soundboard", or a generated id for app channels
  name: string;
  kind: "mic" | "system" | "alerts" | "soundboard" | "app";
  muted: boolean;               // silences the channel in every mix and keeps the send mutes; ADR-0044. Stored, default false
  sends: Record<MixId, { volume: number; muted: boolean; pushToTalk: boolean }>;  // volume 0.0..1.0 (linear UI scale, mapped to dB in the engine)
  appearance: Appearance;
  effects: Effect[];            // the effect chain, first to last; see Effect chains below. Stored (state version 11), default []
}

interface Mix { id: MixId; name: string; volume: number; muted: boolean; destination: string; appearance: Appearance; hidden: boolean }
// Default names: "Personal" (personal), "Chat" (chat), "Stream" (stream). The core does not store names yet.
// A hidden mix keeps working (audio stays routed); clients leave it out of their strips and key pickers.

// A null icon or color means the client's default for the kind of channel or mix. Stored; a saved
// file without the field loads as { icon: null, color: null }.
interface Appearance { icon: IconId | null; color: ColorId | null }

type IconId =
  | "mic" | "headphones" | "speaker" | "music" | "globe" | "monitor" | "gamepad" | "message"
  | "phone" | "users" | "video" | "radio" | "waveform" | "bell" | "code" | "film"
  | "podcast" | "guitar" | "keyboard" | "tv" | "camera" | "book" | "star" | "heart"
  | "headset" | "laptop" | "smartphone" | "car" | "boombox";

type ColorId = "gray" | "red" | "orange" | "amber" | "yellow" | "green" | "teal" | "blue" | "purple" | "pink";

interface AppOverride { bundleId: string; appName: string; channelId: string; active: boolean }

interface RunningApp { bundleId: string; name: string; pid: number; iconVersion: string | null }   // iconVersion: build and short version of the installed app, null when unknown
```

Defaults on first start: channels `mic` (Mic), `system` (System), `alerts` (Alerts) and `soundboard` (Soundboard); all sends at 1.0 unmuted, except `system` to `chat` muted (avoids sending the call back to itself) and `alerts` to `chat` and `stream` muted (alert sounds are for the headphones only; ADR-0027). A stored state without the soundboard channel gets it after `system` when it loads; one without `alerts` (version 5 and older) gets it right after `system`, with those defaults. `state.json` is version 12; an older build cannot read it and falls back to the last version 11 backup. The default Mic chain is a disabled noise suppression and a gain of 0 dB, so the limiter is on from the start (see Effect chains). `selection` starts as null for both roles: a channel or mix with no selected device is silent until a client selects one (the core never picks a device on its own, so a headset microphone is not switched to its call mode by surprise). Mix destinations: `personal` to the selected real output (empty string while none), `chat` to `Virtual Chat`, `stream` to `Virtual Stream`.

## Meters

```ts
interface Meters {
  channels: Record<string, [number, number]>;  // input peak L, R in dBFS, -inf as -120, before the faders
  mixes: Record<MixId, [number, number]>;      // after the mix fader and mute
  sends: Record<string, Record<MixId, [number, number]>>;  // per channel and mix, after the send fader
  sounds: Record<string, number>;              // playing sounds only: how far into the clip, 0.0 to 1.0
  effects: Record<string, EffectMeters>;       // per effect id of every chain; see Effect chains
}

interface EffectMeters {
  peak: [number, number];                      // peak L, R in dBFS right after the effect, before the next one
  limiterReductionDb?: number;                 // gain effects only: strongest reduction of the limiter in the window, in dB (0 when it did not act)
}
```

A send level is the channel's input peak times the send's own gain: the send volume through the fader taper (0.5 is -30 dB) and 0 while the send is muted, so it is -120. For the Mic that gain is the effective one (see Talk and Privacy): a push-to-talk mix, Privacy or a talk's `close` shows -120 even when the send is not muted. The mix fader is not part of it. A channel without an engine slot has no entry in `sends`; clients treat it as -120. `channels` stays the raw input of the channel, before its effect chain; each entry of `effects` is the same peak window taken after that effect. Clients that ignore `sends`, `sounds` or `effects` keep working.

## Commands

```ts
type Command =
  | { type: "setVolume"; channel: string; mix: MixId; volume: number }
  | { type: "adjustVolume"; channel: string; mix: MixId; delta: number }   // dials; result clamped to 0..1
  | { type: "setMute"; channel: string; mix: MixId; muted: boolean }
  | { type: "setChannelMute"; channel: string; muted: boolean }          // all mixes at once, send mutes untouched; errors for an unknown channel
  | { type: "setMixVolume"; mix: MixId; volume: number }
  | { type: "setMixMute"; mix: MixId; muted: boolean }
  | { type: "setMixHidden"; mix: MixId; hidden: boolean }               // at least one mix must stay visible
  | { type: "setMicEnabled"; enabled: boolean }                           // manual switch of the real mic; off keeps it closed whatever the sends say
  | { type: "selectDevice"; role: "mic" | "personalOutput"; uid: string }    // moves a present device to the top of the role's list; errors if not present. A Bluetooth mic becomes active only this way
  | { type: "moveDevice"; role: "mic" | "personalOutput"; uid: string; index: number }  // index in the whole list; errors if uid unknown or index out of range
  | { type: "forgetDevice"; role: "mic" | "personalOutput"; uid: string }    // errors while the device is present
  | { type: "connectDevice"; uid: string }                                // connects a paired Bluetooth device that is listed but not present; see below
  | { type: "setDeviceIcon"; uid: string; icon: IconId | null }          // icon override for a device of the lists, null = automatic; errors for an unknown uid, the app's own device or unknown icon (ADR-0038)
  | { type: "addChannel"; name: string }
  | { type: "renameChannel"; channel: string; name: string }   // System, Alerts and Soundboard keep their name: rejected
  | { type: "removeChannel"; channel: string }                    // only kind "app"; its overrides are removed too
  | { type: "moveChannel"; channel: string; index: number }
  | { type: "setOverride"; bundleId: string; appName: string; channel: string | null }  // null removes it
  | { type: "setDialMix"; mix: MixId }
  | { type: "setListen"; listen: Listen }                                 // what the personal output plays; see Listening to
  | { type: "setHardwareVolume"; hardwareVolume: HardwareVolume }         // what the Virtual Output volume and mute act on; see Volume keys
  | { type: "setChannelAppearance"; channel: string; appearance: Appearance }   // any channel; System, Alerts and Soundboard only change color; unknown icon or color ids are rejected
  | { type: "setMixAppearance"; mix: MixId; appearance: Appearance }
  | SoundCommand                                                    // see Soundboard below
  | { type: "talk"; open: MixId[]; close: MixId[]; latched?: boolean; target?: TalkTarget }  // starts a talk; see Talk and Privacy below
  | { type: "stopTalk" }
  | { type: "setPushToTalk"; mix: MixId; enabled: boolean; channel?: string }  // channel defaults to the Mic
  | { type: "setPrivacy"; enabled: boolean }
  | { type: "setPrivacyScene"; sceneId: string | null }              // errors for an unknown scene
  | { type: "addEffect"; channel: string; kind: EffectKind; index?: number }  // see Effect chains below
  | { type: "removeEffect"; effect: string }
  | { type: "moveEffect"; effect: string; channel?: string; index: number }
  | { type: "setEffect"; effect: string; enabled?: boolean; params?: EffectParams }
  | { type: "setNoiseSuppression"; enabled?: boolean; strength?: number } // alias for the Mic chain; see Effect chains below
  | { type: "setMicGain"; db?: number; enabled?: boolean }  // alias for the Mic chain; see Effect chains below
  | { type: "pauseMedia" }                                           // see Pause media below
  | { type: "resumeMedia" }
  | { type: "watchNowPlaying"; enabled: boolean }                    // see Now Playing below
  | { type: "allowMediaAccess"; bundleId: string }                   // shows the Automation prompt for an app listed with hint "notAsked"
  | { type: "mediaControl"; player: string; action: "play" | "pause" | "next" | "previous" | "seek"; position?: number }
  | { type: "setDiscordApp"; clientId: string; clientSecret: string } // see Discord below
  | { type: "connectDiscord" }
  | { type: "setDiscordDevices"; input?: string; output?: string }
  | { type: "setDiscordMute"; muted: boolean }
  | { type: "setDiscordDeaf"; deafened: boolean }
  | VideoCommand;                                                   // see Video below
```

All commands are idempotent except `adjustVolume`, and `playSound` in modes `play` and `toggle`. Errors: unknown channel, mix or effect, value out of range, device not found, the app's own device, and the effect rules below.

## Talk and Privacy

Push-to-talk and push-to-mute are a runtime overlay on the sends of the channels a talk targets (ADR-0030, ADR-0043); Privacy is the same overlay on the Mic only. They never change the stored mutes.

```ts
interface Talk {
  active: ActiveTalk | null;    // the talk in progress. Runtime only
  mutedSpeech: boolean;         // the mic hears speech that nobody in the call gets. Runtime only
}
interface ActiveTalk { open: MixId[]; close: MixId[]; target: TalkTarget; latched: boolean }  // target is the Mic when the command named none
type TalkTarget = { channel: string } | "allPushToTalk";   // one channel by id, or the Mic plus every channel with push-to-talk in at least one mix
// Push-to-talk is stored on each send: channel.sends[mix].pushToTalk (boolean, default false; state version 12)
interface Privacy {
  enabled: boolean;             // runtime only: a restart starts with Privacy off
  sceneId: string | null;       // the scene Privacy switches to. Stored; a file older than version 7 gets "brb" when that scene exists, a new state too
}
```

- Effective send of a channel in a mix, first rule that applies: the channel's `muted` silences it, even during a talk; Privacy silences it (Mic only); when the talk in progress or its release hold targets the channel, a `close` silences it and an `open` plays it even when the send is muted (with `allPushToTalk`, only a send that has `pushToTalk` in that mix); the send's `pushToTalk` silences it; the send's stored mute silences it; otherwise it plays at the send's volume. The mix's own mute still applies. The send meters follow the effective gain. With `allPushToTalk` the target is read each time the gains are set, so a channel that gets push-to-talk during the talk joins it, and removing the channel a talk targets (a single `channel` target) ends that talk and its release hold; an `allPushToTalk` talk goes on without it.
- With `allPushToTalk`, an `open` of a mix only plays the sends that have `pushToTalk` in that mix (the Mic's included) and leaves the stored mute of every other send alone. A talk for one channel, or with no `target`, still plays a muted send in an `open` mix.
- With `allPushToTalk`, a `close` of a mix silences every reached channel in that mix, even one that has push-to-talk only in other mixes; an `open` plays them all there.
- `talk { open, close, latched, target? }` starts a talk and replaces the one in progress. `target` is `{ "channel": "<id>" }` or `"allPushToTalk"`; absent it is the Mic, so older clients keep working, and `active.target` always shows the resolved value. `latched` (default false) is set by a client whose short press latched the talk, and is only for display; the client decides tap or hold. `stopTalk` ends it: the `open` mixes stay open for 200 ms more (the release hold, so the end of a word is not cut) and the `close` mixes reopen at once. A new talk during the hold cancels the release. Neither is stored.
- A talk started over a WebSocket belongs to that connection: when it closes, the core ends the talk as `stopTalk` does. A talk started over HTTP has no owner, and a talk that another connection replaces belongs to that connection. Any client can end any talk.
- Changes to the sends of a channel with push-to-talk or a talk target, and to the Mic's, ramp over 15 ms (time based, not a device block), so opening and closing never click.
- `setPushToTalk { mix, enabled, channel? }` sets `pushToTalk` on the channel's send in the mix; `channel` defaults to the Mic. It is the rest state of "PTT on Call": set once, so a talk key never changes stored state. A removed channel takes its push-to-talk with it.
- Privacy, `mutedSpeech` and the on-demand rule of the mic stay Mic only. A send in push-to-talk still counts as wanting its source, and an `open` of a muted send wants it too.
- `mutedSpeech` turns true when the mic's input peak stays above -40 dBFS for 300 ms while an app uses Virtual Chat and the mic is silent in the chat mix (push-to-talk, Privacy, a `close`, or a stored mute while the mic is open for another mix), and turns false 1 s after the peak falls below. It only works while the mic is open. It is runtime only: changing it does not save the state.
- `setPrivacy { enabled: true }` ends the talk in progress (and its release hold), remembers the active scene, switches to `privacy.sceneId` when it is set and exists, and silences the mic in every mix; a `talk` sent during Privacy does not open the mic. `enabled: false` goes back to the remembered scene if it still exists and lifts the mute. A scene chosen with `setActiveScene` during Privacy stays when it ends. If the remembered scene is removed, the scene that takes its place is restored (none when that is the privacy scene). `state.json` keeps the remembered scene as the active one while Privacy is on. `setPrivacyScene` changes the stored scene (null for none); removing that scene sets it to null.
- When the call ends (no app uses Virtual Chat any more, 3 s after the last use like the mic's hold), the core ends any talk. Privacy stays on until a client turns it off.
- `mutedSpeech` is not computed while a talk runs or its release hold lasts.
- A channel with `muted` does not keep its source open for its sends, like a channel whose sends are all muted. A muted Mic counts as silent in Chat for `mutedSpeech`. It is separate from `mic.enabled`, which closes the device.
- Errors: `setPrivacyScene` with an unknown scene; `setPushToTalk` or `talk` naming an unknown channel.
- Versions: a file older than version 12 has its `pushToTalk` mix list moved to the Mic's sends; the old top-level field is no longer written.

## Effect chains

Every channel has an ordered chain of effects, `channel.effects`, that runs right after the channel's input is read and before its meters and sends (ADR-0042, which replaces the Mic-only noise suppression and mic gain of ADR-0040 and ADR-0041). Every mix gets the processed signal. The raw channel meter (`meters.channels`) and the "you're muted" check keep reading the raw input. A channel with no effects adds no latency.

```ts
type EffectKind = "noiseSuppression" | "gain";
type EffectParams = { strength: number } | { db: number };   // strength 0..1 for noiseSuppression, db 0..20 for gain

interface Effect {
  id: string;                   // created by the core, stable across moves
  kind: EffectKind;
  enabled: boolean;             // stored
  params: EffectParams;         // must match the kind. Stored
  status?: {                    // noiseSuppression only. Runtime only: never stored
    state: "off" | "loading" | "active" | "failed";
    latencyMs: number;          // delay the channel has now through this effect; 0 unless active
    misses: number;             // frames played uncleaned because the worker was late, since the app started
  };
}
```

- A channel holds at most one effect of each kind. `addEffect` of a kind the channel already has, or `moveEffect` to another channel that has that kind, fails with the error "the channel already has an effect of this kind" and changes nothing; moving within a channel is fine. A stored file with duplicates still loads (no migration) and keeps them until they are removed. `setNoiseSuppression` and `setMicGain` act on the first effect of their kind.
- A chain holds at most 4 effects and at most 3 `noiseSuppression` effects exist across all channels, because each one runs its own worker thread. Defaults of a new effect: enabled, `strength` 0.7, `db` 0. The chain is stored in `state.json` (state version 11) as part of each channel.
- `addEffect { channel, kind, index? }` inserts at `index` (default the end; an index past the end is an error). `removeEffect { effect }` drops it. `moveEffect { effect, channel?, index }` moves it inside its chain, or to `channel`, and `index` is its place in the chain after the move; the id stays. `setEffect { effect, enabled?, params? }` changes the fields sent and keeps the others; `params` must match the kind and be in range. A failed command changes nothing. Moving to or adding in a full chain is `too many effects on the channel (limit 4)`; a fourth noise suppression is `too many noise suppression effects (limit 3)`; the other errors are `unknown channel`, `unknown effect`, `params do not match the kind of the effect` and `strength is out of range` or `db is out of range`.
- `noiseSuppression` cleans in mono: a stereo channel is downmixed and the cleaned signal goes to both sides. It is meant for voice. `strength` goes from 0 (light) to 1 (strongest). Turning it on loads the model in the background: `status.state` is `loading` until the first cleaned audio plays, then `active`. It is also `loading` while the channel's input is closed, because the engine only runs while the input is open (ADR-0018). `failed` means the model could not load; `enabled` stays true, and turning it off and on again tries again. While `active` the channel reaches every mix `status.latencyMs` later (about 41 ms on top of the engine block). Off adds no delay. Status changes at most four times a second, `misses` at most every 2 s, and nothing is published while they stay the same.
- `gain` is a makeup gain from 0 to 20 dB with an always-on limiter: a stereo-linked peak limiter with a ceiling of -1 dBFS, about 1 ms of lookahead and a release of about 100 ms. Nothing leaves a gain effect above -1 dBFS, at any gain, and the limiter also acts at 0 dB on a signal hotter than the ceiling. With `enabled` false the gain is 0 dB and `params.db` is kept for when it is switched on again; the limiter stays on. The lookahead delays the channel by 1 ms. Changes of the value are smoothed, so there is no click.
- The order is the user's: a gain before noise suppression is allowed, though it lifts the noise the model has to remove. Adding, removing or moving an effect fades the channel out and in over a few milliseconds, so it does not click; switching an effect on or off is smoothed by the effect.
- Meters: each effect publishes `meters.effects[effect.id]` (see Meters), the peak after it and, for a gain, `limiterReductionDb`. The peak of the last effect is what the sends read. An entry can be missing, or read -120, for a moment while a layout change fades the channel, and always for a channel without an engine slot.
- `setNoiseSuppression { enabled?, strength? }` and `setMicGain { db?, enabled? }` stay as aliases for older clients, such as the Stream Deck plugin. Each acts on the first effect of its kind in the Mic chain, with fields left out keeping their value, and adds the effect when the chain has none: noise suppression at the start, gain at the end. An added effect is switched off unless `enabled: true` is sent, so `{ strength }` or `{ db }` alone keep their old meaning of a stored setting. Turning noise suppression or the gain off when the Mic has none changes nothing, and so does either alias when there is no Mic channel. The same errors apply, so `db` outside 0 to 20 or `strength` outside 0 to 1 fails and changes nothing (the switch too), and a full chain or the noise suppression limit fails the add.
- Versions: a file older than version 11 gets the Mic chain `[noiseSuppression, gain]` from the values it stored (noise suppression off at strength 0.7 before version 8, gain 0 dB before version 9, gain on before version 10); other channels start empty. Stored values out of range are clamped, and a stored chain over the limits or with params that do not match the kind is cut down on load. The old `noiseSuppression` state field, `mic.gainDb`, `mic.gainEnabled`, `meters.micDenoised`, `meters.micProcessed` and `meters.micLimiterReductionDb` are gone.

## Pause media

One command pauses what plays in music apps and browsers, and a second resumes only what the first paused (ADR-0026). The core sends Apple Events, so macOS asks the user once per app (Automation).

```ts
interface MediaPause {
  paused: { bundleId: string; name: string; how: "paused" | "muted" }[];
  skipped: { bundleId: string; name: string; reason: "javascriptOff" | "notAllowed" | "notRouted" | "failed" }[];
}
```

- `pauseMedia` pauses Spotify and Music (when playing), and every `video` and `audio` element in every tab of Safari, Safari Technology Preview, Orion, Chrome (and Canary), Brave, Edge, Arc and Vivaldi. Only apps that are already running are asked. It returns at once; `mediaPause` changes when the apps have answered (up to about 3 s each, longer while the user answers a first-use permission prompt). While `paused` is not empty, a second `pauseMedia` adds what is playing now.
- An app that plays sound but cannot be paused (Firefox, or a browser whose page scripts are off) is silenced by muting the sends of its app channel that were open, and listed with `how: "muted"`. `resumeMedia` unmutes only those sends, and only if they are still muted. An app on no app channel is listed in `skipped` with `notRouted`.
- `skipped` is the result of the last `pauseMedia`. `javascriptOff`: the browser's "Allow JavaScript from Apple Events" is off (Safari and Orion: Develop menu; Chrome family: View > Developer). `notAllowed`: the user denied Automation for that app. `failed`: no answer in time or another error. A scriptable app that makes no sound is not listed.
- `resumeMedia` unmutes what was muted at once and clears the lists as the apps answer. An app that fails to resume stays in `paused` and also appears in `skipped` with the reason, so a client can offer to retry. With nothing paused it does nothing. Neither command fails when no app can be reached. Each tab is asked with a 1 s timeout, so a hung page is skipped, not waited for; a browser script has 6 s in all (a player 3 s).

## Now Playing

A page that lists everything playing, with artwork and controls (ADR-0031). The data comes from Apple Events (the same Automation permission as Pause media), so there is no private API.

```ts
interface NowPlaying {
  watching: boolean;            // a client has the page open, so the core is reading
  players: Player[];            // empty while nobody watches
  updatedAt: number;            // when the players were read, ms since the Unix epoch; 0 while nobody watches
}

interface Player {
  id: string;                   // the handle for mediaControl; see below
  source: "music" | "spotify" | "browser" | "app";
  bundleId: string;             // GET /icons/{bundleId}.png has the app's icon
  appName: string;
  title: string | null;         // the track; for a browser tab the media session title, else the page title
  artist: string | null;
  album: string | null;
  host: string | null;          // the page's host, for a browser tab
  artworkUrl: string | null;    // "/artwork/<id>" served by the core, or an https address the client loads itself
  state: "playing" | "paused";
  position: number;             // seconds into the track at the reading's updatedAt
  duration: number | null;      // seconds; null for a live stream or when unknown
  rate: number;                 // 1 is normal speed
  channel: string | null;       // the mixer channel the app is routed to (an override), or null
  volume: number | null;   // the player's own volume, 0 to 1, when it can be read (a browser tab)
  muted: boolean | null;
  capabilities: { play: boolean; pause: boolean; next: boolean; previous: boolean; seek: boolean; volume: boolean; mute: boolean; skip: boolean; rate: boolean };
  hint: "javascriptOff" | "notAllowed" | "notAsked" | null;  // this entry stands for a whole app the core could not ask
}
```

- `watchNowPlaying { enabled }` belongs to the WebSocket connection, like a talk: the core reads while at least one connection has it on, and a closed connection stops watching. Over HTTP it is an error (there is no connection to own it). Nothing runs, prompts or costs anything while nobody watches.
- While watched, a worker thread reads about every 1.5 s, never on the control or audio thread. `updatedAt` is when a reading started (the apps answer after that), on the Mac's clock. `nowPlaying` is published only when a reading differs from what is shown, and steady playback does not count: when the players and their fields are the same and each `position` is within 1.5 s of `position + rate * elapsed` (0.5 s for a paused player), the old reading, with its old `updatedAt`, stays. So clients move the progress bar themselves while `state` is `playing`: position now = `position + rate * (now - receivedAt)`, clamped to `duration`, where `receivedAt` is the time on the client's own clock when it first saw that `updatedAt`. Do not subtract `updatedAt` from the client's clock; use it only to tell readings apart.
- Sources: Music and Spotify (title, artist, album, artwork, state, position, duration); one entry per tab of Safari, Safari Technology Preview, Orion and the Chromium browsers that has a `video` or `audio` element that has played (a muted element without media session data is skipped), with the page's `navigator.mediaSession` metadata when the site sets it; and every other app making sound (the signal of `playingApp`), as an entry with `source: "app"`, no title and no progress.
- Ids: Music and Spotify use their bundle ID. A browser tab is `<bundleId>:<windowId>:<tab>`; `<tab>` is the tab's id in the Chromium browsers and its position in the window in Safari, Safari Technology Preview and Orion (which give tabs no id), so a Safari-style id changes when tabs in front of it are closed or moved; it ends with the page's host and the time the page loaded (`<bundleId>:<windowId>:<position>:<host>:<loadedAtMs>`) so an action never reaches another page, not even another tab of the same site. Players are listed by window and tab, not in the order the browser lists its windows (front to back). A browser that could not be asked is one entry with its bundle ID as id; an app making sound is `app:<bundleId>`.
- Only apps that are already running are asked, and the readings never show the Automation prompt. An app that refuses is one entry with `hint`: `javascriptOff` (Safari and Orion: Develop menu, "Allow JavaScript from Apple Events"; Chrome family: View > Developer), `notAllowed` (the user denied it: System Settings > Privacy & Security > Automation) or `notAsked` (macOS was never asked for this app, so the core cannot read it yet). An entry with a hint is listed only while the app makes sound, or always while it runs for Safari and Safari Technology Preview, whose sound is attributed to WebKit helpers and so is never seen.
- `allowMediaAccess { bundleId }` is the user's own action for a `notAsked` entry: the worker shows macOS's Automation prompt for that app (it waits for the answer, and nothing else is read meanwhile), then reads again. An error when `nowPlaying.players` has no entry for that app with the hint `notAsked`. The answer shows as the hint going away, or becoming `notAllowed` when the user says no.
- A browser whose script fails or times out is not "playing nothing": its last players are kept for up to 2 polls in a row and, while that lasts, it is never turned into a plain `app` entry (even when nothing was known yet). Only a script that ran and found no media tab leaves the browser as an `app` entry while it makes sound; after the 2 polls of failures it does too.
- `mediaControl { player, action, position?, volume?, muted?, seconds?, rate? }` acts on one entry of `nowPlaying.players`: errors for an unknown `player`, an `action` its `capabilities` do not allow, or a `seek` without a `position` of 0 or more (seconds). Music and Spotify support all five actions; a tab supports `play`, `pause`, `setVolume` (`volume` 0 to 1, the element's own volume, attenuation only), `setMuted` (`muted`), `setRate` (`rate` 0.25 to 4) and, with a known duration, `seek` and `skip` (`seconds`, negative goes back, at most 3600), acting on the first media element that has played; `next` and `previous` exist only on YouTube and YouTube Music (the list is `SITE_BUTTONS` in the macOS platform crate), by clicking the site's own button, and only while the page shows it enabled; Music and Spotify support `skip` too and no volume, mute or speed, and only if the tab is still the listed one (a Safari-style id carries the host and the load time, and the action fails when the tab at that position is another page); an `app` or hint entry supports none. The command returns once accepted; the action runs on the worker and the players are read again about 150 ms later. Actions that queue up run in order in one batch with a single reading after them, and a `seek` followed by another `seek` for the same player is dropped. Each tab is asked with a 1 s timeout inside the script, so a hung page costs about a second and is skipped; the tab is then left out of the polls for 60 s (keyed by window and tab, for Safari-style browsers window and position, so after tabs move another tab may be skipped until the minute is over). The whole browser script has 8 s; if it still times out, that browser's last players are kept for up to 2 polls in a row. A site may refuse `play` without a user gesture.
- `channel` follows `overrides`, so a client can show and change the app's send with the usual volume and mute commands. An app routed to no override shows `null`.
- Music's cover is saved by the core under a content hash and served at `/artwork/<id>`; Spotify and sites give an https address (other schemes are dropped).

## Discord

The core talks to the Discord desktop app over its local RPC (ADR-0035) so a client can set Discord's input and output devices and its mute and deafen. It runs on its own worker thread and keeps nothing in `state.json`.

```ts
type DiscordStatus = "off" | "connecting" | "needsAuthorization" | "connected" | "error";
interface DiscordDevice { id: string; name: string }              // id is Discord's own
interface Discord {
  status: DiscordStatus;
  message: string | null;     // why it is in `error`, or what `connecting` and `needsAuthorization` wait for
  configured: boolean;        // a client ID and secret are stored
  inputId: string | null;     // the devices Discord uses now, ids from the lists below
  outputId: string | null;
  inputDevices: DiscordDevice[];
  outputDevices: DiscordDevice[];
  mute: boolean;              // Discord's own mute and deafen, kept current by its VOICE_SETTINGS_UPDATE events
  deaf: boolean;
}
```

- Setup, once: create an application at https://discord.com/developers/applications, add yourself as an App Tester (Discord's RPC works for an unapproved application only for its testers), open OAuth2, copy the Client ID and the Client Secret, and add `http://localhost` under Redirects. Then send `setDiscordApp { clientId, clientSecret }` and `connectDiscord`. Discord shows its own consent prompt once; after that the core refreshes the access without a prompt.
- The redirect: the core's code exchange sends `redirect_uri=http://localhost`, which Discord checks against the application's list. This is from the RPC libraries' usage and has not been confirmed against Discord; if the token call is refused, `message` carries Discord's reason.
- `setDiscordApp` with an empty `clientId` clears the application, deletes the stored tokens and sets `status` to `off`. With a `clientId` the `clientSecret` is required. A changed application drops the tokens and sets `needsAuthorization`.
- `connectDiscord` is the user's action: it is the only thing that sends `AUTHORIZE`, which shows Discord's prompt (`message` is "Waiting for approval in Discord" meanwhile; `setDiscordApp` cancels the wait). It stays in force for 5 minutes, so if Discord is closed the prompt does not appear hours later; the code Discord gives is kept until the token call works, so a network failure after approval does not ask again. Only an `invalid_grant` answer to the refresh call drops the stored tokens; rate limits, timeouts and other errors keep them and retry. An error when no application is set. The stored tokens connect on their own at startup and after Discord restarts; while Discord is not running or the socket closes, the core retries about every 5 s with `status` `connecting`. When Discord refuses the access token the core tries the refresh token once, then goes to `needsAuthorization` and waits for `connectDiscord`.
- `setDiscordDevices { input?, output? }` needs at least one value. A value is a Discord device id from the lists, a device name Discord lists (exact, then ignoring case), or the uid or name of one of the app's own devices (`devices.own`, such as Virtual Chat), which is matched to Discord's device by name. An error when Discord is not `connected` or lists no such device. The choice is stored in `discord.json` and applied again after each reconnect, since Discord puts its settings back when an RPC client leaves.
- `setDiscordMute { muted }` and `setDiscordDeaf { deafened }` set Discord's `mute` and `deaf`, with an error unless `connected`. Commands return once accepted; the result shows in `discord` when Discord answers. A refusal or timeout keeps `status` `connected` and puts the reason in `message` until the next successful change or voice update; the other commands keep working. Devices are stored only after Discord accepts them, and a stored device Discord no longer takes (unplugged headphones) is skipped on reconnect without blocking it.
- Discord lets one RPC client change voice settings at a time, so the Elgato Discord plugin cannot while this is connected.
- The client ID, secret and tokens are stored in `discord.json` in the support folder, mode 0600. They never appear in `state` or in logs. The two token calls (code exchange and refresh) run through `/usr/bin/curl` with the form on stdin.

## Soundboard

Clips the user uploads are decoded into memory and played by the engine into the `soundboard` channel, which is routed to the mixes like any channel (ADR-0015).

```ts
interface Sound {
  id: string;
  name: string;
  emoji: string | null;         // one emoji, or null
  category: string | null;      // free text, at most 32 characters; null = "No category" in clients
  volume: number;               // linear clip gain, 0.0..1.0 (not the fader taper)
  mode: "play" | "restart" | "toggle";
  durationMs: number;
  file: string;                 // file name in the sounds folder
}

type SoundCommand =
  | { type: "playSound"; sound: string }
  | { type: "stopSound"; sound: string }
  | { type: "stopAllSounds" }
  | { type: "updateSound"; sound: string; name?: string; emoji?: string; category?: string; volume?: number; mode?: Sound["mode"] }  // "" clears emoji or category
  | { type: "removeSound"; sound: string }                        // also deletes the file
  | { type: "moveSound"; sound: string; index: number };
```

Modes: `play` starts a new voice on every press (up to 8 sounds at once, the oldest fades out when a ninth starts), `restart` stops the sound's voices and starts it again, `toggle` stops it when it is playing. `playing` lists the ids that sound now; `meters.sounds` gives each one's progress. `emoji` must be a single emoji. Errors: unknown sound, invalid emoji, volume out of range, the sound is not loaded yet (right after startup), the audio engine is not running.

HTTP: `POST /api/v1/sounds?name=<name>` with the raw audio bytes as the body returns `{ ok: true, sound: Sound }`. It checks the token, `Host` and `Origin` like every route. `Content-Type` must be `audio/wav`, `audio/x-wav`, `audio/aiff`, `audio/mpeg`, `audio/mp4`, `audio/x-m4a`, `audio/aac` or `audio/x-caf`, and the first bytes must show the same format (RIFF/WAVE, FORM/AIFF, ID3 or an MPEG frame, ftyp, an ADTS frame, caff); otherwise 415. Over 20 MB is 413. A file the system cannot decode, or one longer than 60 s, is 400 with the reason. At most 64 sounds. Files live in `<support>/sounds/` and files the state does not list are deleted at startup.

## Video

Scenes are composited at the canvas size and shown in the output window and the preview (ADR-0010, ADR-0011). Coordinates are normalized to the canvas: `x`, `y`, `w`, `h` in 0..1, origin top left.

```ts
interface VideoState {
  enabled: boolean;              // manual switch of the capture and compositing pipeline. Stored, default true
  active: boolean;               // captures and compositor run now. Runtime only
  reasons: ("outputWindow" | "preview")[];  // what wants them now: empty while idle, and while held after the last need ended. Runtime only
  canvas: { width: number; height: number; fps: number };       // default 1920x1080 at 30
  outputWindow: { open: boolean };  // the window that shows the output and can be shared as a screen (ADR-0011); stored
  activeSceneId: string;
  scenes: Scene[];               // order = display order
  sources: Source[];
  cameras: VideoDevice[];        // capture devices
  displays: DisplayInfo[];
  windows: WindowInfo[];         // on-screen app windows that can be captured, without the app's own; refreshed every few seconds
  images: ImageInfo[];           // uploaded images
  permissions: { camera: Permission; screen: Permission };
}

type Permission = "granted" | "denied" | "notDetermined";

interface Scene { id: string; name: string; layers: Layer[] }   // layers[0] is drawn first (bottom)

interface Layer {
  id: string;
  sourceId: string;
  rect: { x: number; y: number; w: number; h: number };
  crop: { left: number; top: number; right: number; bottom: number };  // fraction of the source cut from each side
  fit: "cover" | "contain" | "stretch";
  opacity: number;               // 0..1
  visible: boolean;
}

type Source =
  | SourceBase & { kind: "camera"; settings: { deviceUid: string | null } }      // null = first real camera
  | SourceBase & { kind: "display"; settings: { displayId: number | null } }     // null = main display
  | SourceBase & { kind: "window"; settings: WindowSettings }                    // one app window, like OBS Window Capture
  | SourceBase & { kind: "image"; settings: { imageId: string | null } }
  | SourceBase & { kind: "color"; settings: { color: string } };                // "#rrggbb"

interface SourceBase {
  id: string;
  name: string;
  status: "idle" | "starting" | "running" | "error";   // idle = not used by the active scene
  message: string | null;
  width: number | null;          // native size once known
  height: number | null;
}

interface VideoDevice { uid: string; name: string; isVirtual: boolean }
interface DisplayInfo { id: number; name: string; width: number; height: number; isMain: boolean }
interface WindowInfo { windowId: number; bundleId: string | null; appName: string; title: string; width: number; height: number }
// Window ids change on every launch, so a source stores the app and the title instead.
interface WindowSettings { bundleId: string | null; appName: string; title: string | null }   // null title = the app's largest window
interface ImageInfo { id: string; name: string; width: number; height: number }

type VideoCommand =
  | { type: "setActiveScene"; scene: string }
  | { type: "setVideoEnabled"; enabled: boolean }                       // off stops every capture and the compositor, whatever shows the output
  | { type: "setOutputWindow"; open: boolean }                        // the app sends the same change when the user closes the window
  | { type: "requestPermission"; kind: "camera" | "screen" }
  | { type: "addScene"; name: string }
  | { type: "duplicateScene"; scene: string; name: string }
  | { type: "renameScene"; scene: string; name: string }
  | { type: "removeScene"; scene: string }                           // not the last one
  | { type: "moveScene"; scene: string; index: number }
  | { type: "addSource"; source: NewSource }
  | { type: "updateSource"; source: string; name?: string; settings?: Source["settings"] }
  | { type: "removeSource"; source: string }                         // also removes its layers
  | { type: "addLayer"; scene: string; source: string }              // full canvas, cover, on top
  | { type: "updateLayer"; scene: string; layer: string; rect?: Layer["rect"]; crop?: Layer["crop"]; fit?: Layer["fit"]; opacity?: number; visible?: boolean }
  | { type: "removeLayer"; scene: string; layer: string }
  | { type: "moveLayer"; scene: string; layer: string; index: number }
  | { type: "removeImage"; image: string };                          // fails while a source uses it

type NewSource =
  | { kind: "camera"; name: string; settings: { deviceUid: string | null } }
  | { kind: "display"; name: string; settings: { displayId: number | null } }
  | { kind: "window"; name: string; settings: WindowSettings }
  | { kind: "image"; name: string; settings: { imageId: string | null } }
  | { kind: "color"; name: string; settings: { color: string } };
```

Defaults on first start: sources `Camera` (camera, null), `Screen` (display, null), `Be right back` (image, the bundled default image); scenes `Cam` (Camera full canvas, cover), `Screen + Cam` (Screen full canvas, contain; Camera at x 0.72, y 0.70, w 0.26, h 0.26, cover), `Be right back` (the image, contain). Active scene `Cam`.

The pipeline runs only while something shows it (ADR-0018): the output window is open (`outputWindow`) or a client polled `GET /api/v1/preview.jpg` in the last 2 s (`preview`), and `enabled` is true. It stops 3 s after the last reason ends and when `enabled` becomes false: captures close (camera light and screen recording indicator off), sources report `idle` and the preview answers 204. The next need starts it again, which takes about a second for a camera. Older `state.json` files have no `video.enabled`; it loads as true.

Only sources used by the active scene run; switching scenes starts the new scene's sources and cuts once each delivered a first frame (or after 1 s), so cameras don't show a black frame. A source that fails to start reports `status: "error"` with a `message` and is tried again every few seconds.

The output window (`outputWindow.open`) is a resizable window titled "<product> Output" that keeps the canvas aspect ratio and shows the composited output, so other apps can share it as a screen. It is excluded from the app's own display capture. Closing it with its button sets `open` to false.

HTTP additions:

- `POST /api/v1/images?name=<name>` with the raw PNG or JPEG bytes as the body (`Content-Type: image/png` or `image/jpeg`, at most 20 MB) returns `{ ok: true, image: ImageInfo }`.
- `GET /api/v1/images/<id>` returns the image (for thumbnails).
- `GET /api/v1/preview.jpg` returns the latest composited frame as JPEG (about 640 px wide). The core renders preview frames only while this endpoint was requested in the last 2 s, so clients poll it (about 5 per second) only while visible.

A window source finds its window each time it starts: the app's window (same `bundleId`, or the same `appName` when it is null) with exactly the saved `title`, else one whose title contains it, else the app's largest window. When the app has no window, the source reports `error` with the message `window not found: <app> - <title>` and is tried again, so it comes back when the window opens. The list only has normal, on-screen windows with a title, at least 64x64, and leaves out the app's own windows and system surfaces (Window Server, Dock, Control Center, Notification Center). A window that closes stops its capture and the source reports `error` the same way. Window capture needs the Screen Recording permission. The capture size is fixed when the source starts; ScreenCaptureKit scales the picture if the window is resized.
