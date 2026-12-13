use std::collections::BTreeMap;

use branding::{MIC_NAME, PRODUCT_NAME, STREAM_NAME};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::appearance::{Appearance, IconId};
use crate::effects::{Effect, default_mic_chain};
use crate::hardware::HardwareVolume;
use crate::media::MediaPause;
use crate::discord::Discord;
use crate::now_playing::NowPlaying;
use crate::sound::Sound;
use crate::talk::{Privacy, Talk, TalkTarget};
use crate::video::{VideoRuntime, VideoState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MixId {
    Personal,
    Chat,
    Stream,
}

impl MixId {
    pub const ALL: [MixId; 3] = [MixId::Personal, MixId::Chat, MixId::Stream];
}

/// Which mix plays in the personal output device (ADR-0020). Chat and Stream still go to their
/// own devices whatever is chosen here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Listen {
    #[default]
    Personal,
    Chat,
    Stream,
    None,
}

impl Listen {
    pub fn mix(self) -> Option<MixId> {
        match self {
            Listen::Personal => Some(MixId::Personal),
            Listen::Chat => Some(MixId::Chat),
            Listen::Stream => Some(MixId::Stream),
            Listen::None => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChannelKind {
    Mic,
    System,
    /// Fed by the macOS alert sounds through Virtual Alerts. One per state, never removed.
    Alerts,
    App,
    /// Fed by the soundboard's clips. One per state, never removed.
    Soundboard,
}

impl ChannelKind {
    pub fn is_fixed(self) -> bool {
        matches!(self, ChannelKind::System | ChannelKind::Alerts | ChannelKind::Soundboard)
    }
}

/// Volume and mute of one channel into one mix. Volume is the linear UI scale, 0.0 to 1.0.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Send {
    pub volume: f32,
    pub muted: bool,
    /// Silent unless a talk opens it (ADR-0043). Missing in files saved before version 12.
    #[serde(default)]
    pub push_to_talk: bool,
}

/// One `Send` per mix, keyed by mix id on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sends {
    pub personal: Send,
    pub chat: Send,
    pub stream: Send,
}

impl Sends {
    pub fn get(&self, mix: MixId) -> &Send {
        match mix {
            MixId::Personal => &self.personal,
            MixId::Chat => &self.chat,
            MixId::Stream => &self.stream,
        }
    }

    pub fn get_mut(&mut self, mix: MixId) -> &mut Send {
        match mix {
            MixId::Personal => &mut self.personal,
            MixId::Chat => &mut self.chat,
            MixId::Stream => &mut self.stream,
        }
    }
}

impl Sends {
    pub fn has_push_to_talk(&self) -> bool {
        self.personal.push_to_talk || self.chat.push_to_talk || self.stream.push_to_talk
    }
}

impl Default for Sends {
    fn default() -> Sends {
        let open = Send { volume: 1.0, muted: false, push_to_talk: false };
        Sends { personal: open, chat: open, stream: open }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    pub sends: Sends,
    /// Silences the channel in every mix without touching the send mutes (ADR-0044).
    /// Missing in files saved before channel mutes existed.
    #[serde(default)]
    pub muted: bool,
    /// Missing in files saved before icons existed.
    #[serde(default)]
    pub appearance: Appearance,
    /// Runtime only: never stored. Soundboard channels are never captured.
    #[serde(default)]
    pub capture: CaptureStatus,
    /// The effect chain, first to last, applied right after the input is read (ADR-0042).
    /// Missing in files saved before effects existed.
    #[serde(default)]
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Mix {
    pub id: MixId,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub destination: String,
    #[serde(default)]
    pub appearance: Appearance,
    /// A hidden mix keeps its routing; clients just do not show it.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Device {
    pub uid: String,
    pub name: String,
    pub transport: String,
    pub is_virtual: bool,
    pub present: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Devices {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    /// The app's own user-facing devices, shown locked. Runtime only: never in the priority lists.
    #[serde(default)]
    pub own: Vec<OwnDevice>,
    /// What the system says about each device, by uid, also for devices that are gone now (their
    /// last known facts). Runtime only: never stored, and empty after a restart until read.
    #[serde(default)]
    pub info: BTreeMap<String, DeviceInfo>,
    /// The icon the user chose for a device, by uid. A device without an entry gets the client's
    /// automatic icon. Stored; only uids of the priority lists are kept (ADR-0038).
    #[serde(default)]
    pub icons: BTreeMap<String, IconId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceSide {
    pub channels: u32,
    /// Device latency, safety offset and one buffer, in milliseconds.
    pub latency_ms: f32,
    pub volume_control: bool,
    pub mute_control: bool,
    pub data_source: Option<String>,
}

/// The audio plug-in behind a virtual device, and the app it belongs to when one is installed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceCreator {
    pub driver_bundle_id: String,
    pub driver_name: Option<String>,
    pub app_bundle_id: Option<String>,
    pub app_name: Option<String>,
}

/// Battery levels in percent. Parts a device does not report are left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BluetoothBattery {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    /// For devices with one battery.
    pub single: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BluetoothInfo {
    /// Colon separated, upper case.
    pub address: String,
    /// "0x200F".
    pub product_id: Option<String>,
    /// "0x004C".
    pub vendor_id: Option<String>,
    /// The marketing name when the product ID is a known one, for example "AirPods Pro (2nd generation)".
    pub model: Option<String>,
    pub firmware: Option<String>,
    /// "Headphones", "Headset" and so on.
    pub kind: Option<String>,
    /// False when the system lists the device as paired only.
    pub connected: bool,
    pub battery: BluetoothBattery,
}

/// Facts about a device from Core Audio, and from the system's Bluetooth report for Bluetooth
/// devices. Fields the system does not give are left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceInfo {
    pub manufacturer: Option<String>,
    pub model_uid: Option<String>,
    /// Current rate in Hz.
    pub sample_rate: Option<u32>,
    /// The usual rates the device accepts, in Hz.
    pub sample_rates: Vec<u32>,
    pub buffer_frames: Option<u32>,
    pub clock_domain: u32,
    pub input: Option<DeviceSide>,
    pub output: Option<DeviceSide>,
    pub creator: Option<DeviceCreator>,
    pub bluetooth: Option<BluetoothInfo>,
}

/// Which side of the device other apps use: an input is something they record from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceDirection {
    Input,
    Output,
}

/// One of the virtual devices the app creates for other apps. It can never be the Mic input or the
/// Personal output, because that would feed the app's audio back into itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OwnDevice {
    pub uid: String,
    pub name: String,
    pub direction: DeviceDirection,
    pub present: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Selection {
    pub mic_uid: Option<String>,
    pub personal_output_uid: Option<String>,
}

/// Why the mic is open: someone can hear it through this mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CaptureReason {
    Chat,
    Stream,
    Personal,
}

/// Whether the channel's source is being read, and why (ADR-0018, ADR-0019). The Mic, System, Alerts
/// and app channels open their source only while it makes sound and the sound can reach a listener.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CaptureStatus {
    /// True while the source is open. Runtime only: never stored.
    pub active: bool,
    /// Who can hear the channel now. Empty while idle, and while the source is held open after the last need ended.
    pub reasons: Vec<CaptureReason>,
}

/// The real mic is opened only when someone can hear it (ADR-0018).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MicStatus {
    /// The manual switch. Off keeps the mic closed whatever the sends say. Stored.
    pub enabled: bool,
    /// True while the real mic is open. Runtime only: never stored.
    #[serde(default)]
    pub active: bool,
    /// What wants the mic now. Empty while idle, and while the mic is held open after the last need ended. Runtime only.
    #[serde(default)]
    pub reasons: Vec<CaptureReason>,
}

impl Default for MicStatus {
    fn default() -> MicStatus {
        MicStatus { enabled: true, active: false, reasons: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppOverride {
    pub bundle_id: String,
    pub app_name: String,
    pub channel_id: String,
    /// True while a tap for the app is running. Runtime only: never stored.
    #[serde(default)]
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RunningApp {
    pub bundle_id: String,
    pub name: String,
    pub pid: u32,
    /// Build and short version of the installed app. Clients add it to the icon URL so an app
    /// update fetches a fresh icon.
    pub icon_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineStatus {
    pub running: bool,
    pub driver_installed: bool,
    pub sample_rate: u32,
    #[ts(type = "number")]
    pub xruns: u64,
    /// Human-readable problem, for example "mic device not found".
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct State {
    #[ts(type = "number")]
    pub revision: u64,
    pub product: String,
    pub engine: EngineStatus,
    pub devices: Devices,
    pub selection: Selection,
    pub mic: MicStatus,
    pub channels: Vec<Channel>,
    pub mixes: Vec<Mix>,
    pub overrides: Vec<AppOverride>,
    pub running_apps: Vec<RunningApp>,
    pub dial_mix: MixId,
    /// What the personal output plays. Missing in files saved before it existed: Personal.
    #[serde(default)]
    pub listen: Listen,
    /// What the Virtual Output volume and mute act on (ADR-0024). Missing in files saved before it existed: Headphones.
    #[serde(default)]
    pub hardware_volume: HardwareVolume,
    /// The channel they act on now: the app channel that started playing last in the PlayingApp
    /// mode, none for the headphones. Runtime only: never stored.
    #[serde(default)]
    pub hardware_target: Option<String>,
    pub video: VideoState,
    /// Push-to-talk mixes (stored), the talk in progress and the "you're muted" flag (ADR-0030).
    #[serde(default)]
    pub talk: Talk,
    #[serde(default)]
    pub privacy: Privacy,
    pub sounds: Vec<Sound>,
    /// Ids of the sounds playing now. Runtime only: never stored.
    #[serde(default)]
    pub playing: Vec<String>,
    /// What "Pause media" paused and skipped. Runtime only: never stored.
    #[serde(default)]
    pub media_pause: MediaPause,
    /// What plays now, read while a client watches (ADR-0031). Runtime only: never stored.
    #[serde(default)]
    pub now_playing: NowPlaying,
    /// The Discord app's voice settings (ADR-0035). Runtime only: never stored.
    #[serde(default)]
    pub discord: Discord,
    /// Consecutive reports that lacked each present device, per role (inputs, outputs). Runtime only.
    #[serde(skip)]
    #[ts(skip)]
    pub(crate) missed: [std::collections::HashMap<String, u8>; 2],
    /// Entries added from the paired Bluetooth list and not heard since, per role. Runtime only.
    #[serde(skip)]
    #[ts(skip)]
    pub(crate) seeded: [std::collections::HashSet<String>; 2],
    /// The Bluetooth mic the user picked by hand (ADR-0023). Runtime only: cleared when another mic
    /// is picked or this one goes absent.
    #[serde(skip)]
    #[ts(skip)]
    pub(crate) manual_bluetooth_mic: Option<String>,
}

pub const MIC_CHANNEL_ID: &str = "mic";
pub const SYSTEM_CHANNEL_ID: &str = "system";
pub const ALERTS_CHANNEL_ID: &str = "alerts";
pub const SOUNDBOARD_CHANNEL_ID: &str = "soundboard";

impl State {
    /// State of a first start (docs/protocol.md): `mic`, `system`, `alerts` and `soundboard` channels,
    /// every send open except system into chat, which would send the call back to itself, and
    /// alerts into chat and stream, which are kept private.
    pub fn new() -> State {
        let mic = Channel {
            id: MIC_CHANNEL_ID.to_string(),
            name: "Mic".to_string(),
            kind: ChannelKind::Mic,
            sends: Sends::default(),
            muted: false,
            appearance: Appearance::default(),
            capture: CaptureStatus::default(),
            effects: default_mic_chain(),
        };
        let mut system = Channel {
            id: SYSTEM_CHANNEL_ID.to_string(),
            name: "System".to_string(),
            kind: ChannelKind::System,
            sends: Sends::default(),
            muted: false,
            appearance: Appearance::default(),
            capture: CaptureStatus::default(),
            effects: Vec::new(),
        };
        system.sends.chat.muted = true;
        let soundboard = State::default_soundboard_channel();
        let mix = |id, name: &str| Mix { id, name: name.to_string(), volume: 1.0, muted: false, destination: String::new(), appearance: Appearance::default(), hidden: false };
        let mut state = State {
            revision: 0,
            product: PRODUCT_NAME.to_string(),
            engine: EngineStatus {
                running: false,
                driver_installed: false,
                sample_rate: 48_000,
                xruns: 0,
                message: None,
            },
            devices: Devices::default(),
            selection: Selection::default(),
            mic: MicStatus::default(),
            channels: vec![mic, system, State::default_alerts_channel(), soundboard],
            mixes: vec![mix(MixId::Personal, "Personal"), mix(MixId::Chat, "Chat"), mix(MixId::Stream, "Stream")],
            overrides: Vec::new(),
            running_apps: Vec::new(),
            dial_mix: MixId::Personal,
            listen: Listen::Personal,
            hardware_volume: HardwareVolume::default(),
            hardware_target: None,
            video: VideoState::default(),
            talk: Talk::default(),
            privacy: Privacy::default(),
            sounds: Vec::new(),
            playing: Vec::new(),
            media_pause: MediaPause::default(),
            now_playing: NowPlaying::default(),
            discord: Discord::default(),
            missed: Default::default(),
            seeded: Default::default(),
            manual_bluetooth_mic: None,
        };
        state.privacy.scene_id = state.default_privacy_scene();
        state.refresh_destinations();
        state
    }

    /// The scene Privacy switches to when none was chosen: Be right back, when it exists.
    pub(crate) fn default_privacy_scene(&self) -> Option<String> {
        self.video.scenes.iter().find(|s| s.id == "brb").map(|s| s.id.clone())
    }

    /// Turns Privacy on or off. On remembers the active scene and switches to the privacy scene;
    /// off goes back to the remembered scene if it still exists. The mic mute is the caller's
    /// business (`mic_silent_in`).
    pub(crate) fn set_privacy(&mut self, enabled: bool) {
        if enabled == self.privacy.enabled {
            return;
        }
        self.privacy.enabled = enabled;
        if enabled {
            self.talk.stops();
            self.talk.clear_held();
            self.privacy.restore_scene = Some(self.video.active_scene_id.clone());
            if let Some(id) = self.privacy.scene_id.clone().filter(|id| self.video.scenes.iter().any(|s| &s.id == id)) {
                self.video.active_scene_id = id;
            }
        } else if let Some(id) = self.privacy.restore_scene.take().filter(|id| self.video.scenes.iter().any(|s| &s.id == id)) {
            self.video.active_scene_id = id;
        }
    }

    /// Whether the channel is on the target of the talk in progress or being held.
    pub fn talk_reaches(&self, channel: &Channel) -> bool {
        match self.talk.target() {
            Some(TalkTarget::Channel(id)) => *id == channel.id,
            Some(TalkTarget::AllPushToTalk) => channel.kind == ChannelKind::Mic || channel.sends.has_push_to_talk(),
            None => false,
        }
    }

    /// Whether the talk plays the channel's send into the mix even when it is muted. A talk for
    /// one channel opens any send of it; `allPushToTalk` only opens sends that have push-to-talk,
    /// so it never overrides the stored mute of another send (ADR-0043).
    pub fn talk_opens(&self, channel: &Channel, mix: MixId) -> bool {
        self.talk_reaches(channel)
            && self.talk.opens(mix)
            && (!matches!(self.talk.target(), Some(TalkTarget::AllPushToTalk)) || channel.sends.get(mix).push_to_talk)
    }

    /// Whether the channel's send into the mix is silent, given Privacy, the talk, push-to-talk
    /// and the stored mute. The order is the one of ADR-0043: the channel mute (ADR-0044) and
    /// Privacy (Mic only) win, then a
    /// close, then an open, then push-to-talk, then the stored mute.
    pub fn send_silent(&self, channel: &Channel, mix: MixId) -> bool {
        if channel.muted || self.privacy.enabled && channel.kind == ChannelKind::Mic {
            return true;
        }
        if self.talk_reaches(channel) && self.talk.closes(mix) {
            return true;
        }
        if self.talk_opens(channel, mix) {
            return false;
        }
        let send = channel.sends.get(mix);
        send.push_to_talk || send.muted
    }

    /// Whether the talk in progress or being held reaches the Mic channel.
    pub fn talk_reaches_mic(&self) -> bool {
        self.channels.iter().find(|c| c.kind == ChannelKind::Mic).is_some_and(|mic| self.talk_reaches(mic))
    }

    /// `send_silent` for the Mic channel.
    pub fn mic_silent_in(&self, mix: MixId) -> bool {
        self.channels.iter().find(|c| c.kind == ChannelKind::Mic).is_some_and(|mic| self.send_silent(mic, mix))
    }

    pub(crate) fn default_alerts_channel() -> Channel {
        let mut alerts = Channel {
            id: ALERTS_CHANNEL_ID.to_string(),
            name: "Alerts".to_string(),
            kind: ChannelKind::Alerts,
            sends: Sends::default(),
            muted: false,
            appearance: Appearance::default(),
            capture: CaptureStatus::default(),
            effects: Vec::new(),
        };
        alerts.sends.chat.muted = true;
        alerts.sends.stream.muted = true;
        alerts
    }

    pub(crate) fn default_soundboard_channel() -> Channel {
        Channel {
            id: SOUNDBOARD_CHANNEL_ID.to_string(),
            name: "Soundboard".to_string(),
            kind: ChannelKind::Soundboard,
            sends: Sends::default(),
            muted: false,
            appearance: Appearance::default(),
            capture: CaptureStatus::default(),
            effects: Vec::new(),
        }
    }

    pub fn set_video_runtime(&mut self, runtime: VideoRuntime) {
        self.video.set_runtime(runtime);
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn mix(&self, id: MixId) -> &Mix {
        self.mixes.iter().find(|m| m.id == id).unwrap_or(&self.mixes[0])
    }

    /// Display names of where each mix goes: the chosen real output, the virtual mic, the stream device.
    pub fn refresh_destinations(&mut self) {
        let personal = self
            .selection
            .personal_output_uid
            .as_deref()
            .and_then(|uid| self.devices.outputs.iter().find(|d| d.uid == uid))
            .map(|d| d.name.clone())
            .unwrap_or_default();
        for mix in &mut self.mixes {
            mix.destination = match mix.id {
                MixId::Personal => personal.clone(),
                MixId::Chat => MIC_NAME.to_string(),
                MixId::Stream => STREAM_NAME.to_string(),
            };
        }
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}
