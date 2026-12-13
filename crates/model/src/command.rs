use serde::{Deserialize, Serialize};
use branding::PRODUCT_NAME;
use thiserror::Error;
use ts_rs::TS;

use crate::appearance::{Appearance, IconId};
use crate::effects::{self, EffectKind, EffectParams, MAX_EFFECTS_PER_CHANNEL, MAX_NOISE_SUPPRESSION};
use crate::hardware::HardwareVolume;
use crate::now_playing::{MediaAction, PlayerHint};
use crate::sound::{MAX_SOUNDS, SoundMode, checked_category, checked_emoji};
use crate::state::{AppOverride, CaptureStatus, Channel, ChannelKind, Listen, MIC_CHANNEL_ID, MixId, Sends, State};
use crate::talk::TalkTarget;
use crate::video::MAX_IMAGES;
use crate::video_command::{VideoCommand, apply_video};

/// Channel slots the audio engine has. The core checks it matches the engine's.
pub const MAX_CHANNELS: usize = 16;
const MAX_NAME_CHARS: usize = 64;
const MAX_DISCORD_CHARS: usize = 256;
const MAX_SKIP_SECS: f64 = 3600.0;
const MIN_RATE: f64 = 0.25;
const MAX_RATE: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceRole {
    Mic,
    PersonalOutput,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum Command {
    SetVolume { channel: String, mix: MixId, volume: f32 },
    /// Dials. The result is clamped to 0..1.
    AdjustVolume { channel: String, mix: MixId, delta: f32 },
    SetMute { channel: String, mix: MixId, muted: bool },
    /// Silences the channel in every mix, whatever its send mutes say, and restores them when
    /// turned off (ADR-0044).
    SetChannelMute { channel: String, muted: bool },
    SetMixVolume { mix: MixId, volume: f32 },
    SetMixMute { mix: MixId, muted: bool },
    /// Hides a mix from clients. At least one mix must stay visible.
    SetMixHidden { mix: MixId, hidden: bool },
    /// The manual switch of the real mic. Off keeps it closed even when someone could hear it.
    SetMicEnabled { enabled: bool },
    /// Moves a present device to the top of its role's priority list, which makes it active.
    SelectDevice { role: DeviceRole, uid: String },
    /// Places a device in the priority list. The first present device of the list is active.
    MoveDevice { role: DeviceRole, uid: String, index: usize },
    /// Drops a remembered device. Only while it is not present.
    ForgetDevice { role: DeviceRole, uid: String },
    /// Connects a paired Bluetooth device that is not connected. The state does not change; the
    /// device joins the lists through the usual device report once it connects.
    ConnectDevice { uid: String },
    /// Sets the icon shown for a device in the lists, or a null icon to go back to the automatic one.
    SetDeviceIcon { uid: String, icon: Option<IconId> },
    AddChannel { name: String },
    RenameChannel { channel: String, name: String },
    /// Only app channels. Their overrides go with them.
    RemoveChannel { channel: String },
    MoveChannel { channel: String, index: usize },
    /// A null channel removes the override.
    SetOverride { bundle_id: String, app_name: String, channel: Option<String> },
    SetDialMix { mix: MixId },
    SetListen { listen: Listen },
    SetHardwareVolume { hardware_volume: HardwareVolume },
    SetChannelAppearance { channel: String, appearance: Appearance },
    SetMixAppearance { mix: MixId, appearance: Appearance },
    PlaySound { sound: String },
    StopSound { sound: String },
    StopAllSounds,
    /// Pauses what plays in music apps and browsers; merges with what is already paused.
    PauseMedia,
    /// Resumes only what `PauseMedia` paused and clears the lists.
    ResumeMedia,
    /// Starts or stops the Now Playing readings for this WebSocket connection (ADR-0031). The core
    /// reads while at least one connection watches; a closed connection stops watching.
    WatchNowPlaying { enabled: bool },
    /// Shows macOS's Automation prompt for an app that `nowPlaying.players` lists with the hint
    /// `notAsked`, then reads again. The answer comes back as the hint changing or going away.
    AllowMediaAccess { bundle_id: String },
    /// Acts on one player of `nowPlaying.players`. `seek` needs `position` (seconds), `setVolume`
    /// `volume` (0 to 1), `setMuted` `muted`, `skip` `seconds` (negative goes back) and `setRate` `rate`.
    MediaControl {
        player: String,
        action: MediaAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        position: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        volume: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        muted: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        seconds: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rate: Option<f64>,
    },
    /// Sets the Discord application (ADR-0035). An empty `clientId` clears it and drops the
    /// tokens; otherwise both are needed. The secret is stored on disk and never shown in the state.
    SetDiscordApp { client_id: String, client_secret: String },
    /// The user's action that may show Discord's own consent prompt. Needs an application set.
    ConnectDiscord,
    /// Sets the devices Discord uses. A value is a Discord device id, one of the device names
    /// Discord lists, or the uid or name of one of the app's own devices. At least one is needed.
    SetDiscordDevices {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        input: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        output: Option<String>,
    },
    SetDiscordMute { muted: bool },
    SetDiscordDeaf { deafened: bool },
    /// Starts a talk (ADR-0030, ADR-0043): the target plays in the `open` mixes even when muted
    /// and is silent in the `close` mixes. Replaces the talk in progress. `latched` only marks it
    /// for display. Without a `target` it is the Mic channel.
    Talk {
        open: Vec<MixId>,
        close: Vec<MixId>,
        #[serde(default)]
        latched: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        target: Option<TalkTarget>,
    },
    /// Ends the talk. The `open` mixes stay open for a short release hold.
    StopTalk,
    /// In a push-to-talk mix the channel's send is silent unless a talk opens it (ADR-0043).
    /// Without a `channel` it is the Mic.
    SetPushToTalk {
        mix: MixId,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        channel: Option<String>,
    },
    /// Mutes the mic in every mix and switches to the privacy scene, until turned off.
    SetPrivacy { enabled: bool },
    /// The scene Privacy switches to, or null for none.
    SetPrivacyScene { scene_id: Option<String> },
    /// Adds an effect with its default settings to a channel's chain, at `index` or at the end
    /// (ADR-0042).
    AddEffect {
        channel: String,
        kind: EffectKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        index: Option<usize>,
    },
    RemoveEffect { effect: String },
    /// Moves an effect inside its chain, or to `channel` when given. `index` is its place in the
    /// chain after the move.
    MoveEffect {
        effect: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        channel: Option<String>,
        index: usize,
    },
    /// Fields left out keep their value. `params` must match the kind of the effect.
    SetEffect {
        effect: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        params: Option<EffectParams>,
    },
    /// Alias for the first noise suppression effect of the Mic chain, added at the start when
    /// there is none (ADR-0042). Turns it on or off and sets its strength, 0 to 1. Fields left
    /// out keep their value.
    SetNoiseSuppression {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        strength: Option<f32>,
    },
    /// Alias for the first gain effect of the Mic chain, added at the end when there is none
    /// (ADR-0042). Sets the gain in dB, 0 to 20, and switches it on or off. Fields left out keep
    /// their value.
    SetMicGain {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        db: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        enabled: Option<bool>,
    },
    /// An empty emoji or category clears it.
    UpdateSound {
        sound: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        emoji: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        category: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        volume: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        mode: Option<SoundMode>,
    },
    /// Deletes the clip's file too.
    RemoveSound { sound: String },
    MoveSound { sound: String, index: usize },
    #[serde(untagged)]
    Video(VideoCommand),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommandError {
    #[error("unknown channel: {0}")]
    UnknownChannel(String),
    #[error("{0} is out of range")]
    OutOfRange(&'static str),
    #[error("device not found: {0}")]
    DeviceNotFound(String),
    #[error("{0} is a {PRODUCT_NAME} device and cannot be used as an input or output")]
    OwnDevice(String),
    #[error("device is connected: {0}")]
    DevicePresent(String),
    #[error("not a paired Bluetooth device: {0}")]
    NotBluetooth(String),
    #[error("at least one mix must stay visible")]
    LastVisibleMix,
    #[error("invalid name")]
    InvalidName,
    #[error("only app channels can be removed")]
    NotAppChannel,
    #[error("the System and Soundboard channels keep their name and icon")]
    FixedChannel,
    #[error("override target must be an app channel")]
    OverrideTarget,
    #[error("invalid bundle id")]
    InvalidBundleId,
    #[error("too many channels (limit {MAX_CHANNELS})")]
    TooManyChannels,
    #[error("unknown scene: {0}")]
    UnknownScene(String),
    #[error("unknown source: {0}")]
    UnknownSource(String),
    #[error("unknown layer: {0}")]
    UnknownLayer(String),
    #[error("unknown image: {0}")]
    UnknownImage(String),
    #[error("the last scene cannot be removed")]
    LastScene,
    #[error("image is used by a source: {0}")]
    ImageInUse(String),
    #[error("the built-in image cannot be removed")]
    BuiltinImage,
    #[error("color must be #rrggbb")]
    InvalidColor,
    #[error("settings do not match the kind of the source")]
    SettingsKindMismatch,
    #[error("invalid image")]
    InvalidImage,
    #[error("too many images (limit {MAX_IMAGES})")]
    TooManyImages,
    #[error("unknown effect: {0}")]
    UnknownEffect(String),
    #[error("too many effects on the channel (limit {MAX_EFFECTS_PER_CHANNEL})")]
    TooManyEffects,
    #[error("the channel already has an effect of this kind")]
    EffectKindTaken,
    #[error("too many noise suppression effects (limit {MAX_NOISE_SUPPRESSION})")]
    TooManyNoiseSuppression,
    #[error("params do not match the kind of the effect")]
    EffectKindMismatch,
    #[error("unknown sound: {0}")]
    UnknownSound(String),
    #[error("too many sounds (limit {MAX_SOUNDS})")]
    TooManySounds,
    #[error("invalid sound")]
    InvalidSound,
    #[error("the emoji must be a single emoji")]
    InvalidEmoji,
    #[error("unknown player: {0}")]
    UnknownPlayer(String),
    #[error("this player cannot {0}")]
    UnsupportedAction(&'static str),
}

fn channel_mut<'a>(state: &'a mut State, id: &str) -> Result<&'a mut Channel, CommandError> {
    state.channels.iter_mut().find(|c| c.id == id).ok_or_else(|| CommandError::UnknownChannel(id.to_string()))
}

fn sound_index(state: &State, id: &str) -> Result<usize, CommandError> {
    state.sounds.iter().position(|s| s.id == id).ok_or_else(|| CommandError::UnknownSound(id.to_string()))
}

fn checked_volume(volume: f32) -> Result<f32, CommandError> {
    if volume.is_finite() && (0.0..=1.0).contains(&volume) {
        Ok(volume)
    } else {
        Err(CommandError::OutOfRange("volume"))
    }
}

pub(crate) fn checked_name(name: &str) -> Result<String, CommandError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(CommandError::InvalidName);
    }
    Ok(name.to_string())
}

/// Applies one command. On error the state is unchanged. The revision is not touched: the
/// caller bumps it once per change, after it has also refreshed the runtime fields.
pub fn apply(state: &mut State, command: Command) -> Result<(), CommandError> {
    match command {
        Command::SetVolume { channel, mix, volume } => {
            let volume = checked_volume(volume)?;
            channel_mut(state, &channel)?.sends.get_mut(mix).volume = volume;
        }
        Command::AdjustVolume { channel, mix, delta } => {
            if !delta.is_finite() {
                return Err(CommandError::OutOfRange("delta"));
            }
            let send = channel_mut(state, &channel)?.sends.get_mut(mix);
            send.volume = (send.volume + delta).clamp(0.0, 1.0);
        }
        Command::SetMute { channel, mix, muted } => {
            channel_mut(state, &channel)?.sends.get_mut(mix).muted = muted;
        }
        Command::SetChannelMute { channel, muted } => {
            channel_mut(state, &channel)?.muted = muted;
        }
        Command::SetMixVolume { mix, volume } => {
            let volume = checked_volume(volume)?;
            mix_mut(state, mix).volume = volume;
        }
        Command::SetMixMute { mix, muted } => mix_mut(state, mix).muted = muted,
        Command::SetMixHidden { mix, hidden } => {
            let visible = state.mixes.iter().filter(|m| !m.hidden && m.id != mix).count();
            if hidden && visible == 0 {
                return Err(CommandError::LastVisibleMix);
            }
            mix_mut(state, mix).hidden = hidden;
        }
        Command::SetMicEnabled { enabled } => state.mic.enabled = enabled,
        Command::SelectDevice { role, uid } => state.use_device(role, &uid)?,
        Command::MoveDevice { role, uid, index } => state.move_device(role, &uid, index)?,
        Command::ForgetDevice { role, uid } => state.forget_device(role, &uid)?,
        Command::ConnectDevice { uid } => state.check_connectable(&uid)?,
        Command::SetDeviceIcon { uid, icon } => state.set_device_icon(&uid, icon)?,
        Command::AddChannel { name } => {
            let name = checked_name(&name)?;
            if state.channels.len() >= MAX_CHANNELS {
                return Err(CommandError::TooManyChannels);
            }
            state.channels.push(Channel {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name,
                kind: ChannelKind::App,
                sends: Sends::default(),
                muted: false,
                appearance: Appearance::default(),
                capture: CaptureStatus::default(),
                effects: Vec::new(),
            });
        }
        Command::RenameChannel { channel, name } => {
            let name = checked_name(&name)?;
            let channel = channel_mut(state, &channel)?;
            if channel.kind.is_fixed() {
                return Err(CommandError::FixedChannel);
            }
            channel.name = name;
        }
        Command::RemoveChannel { channel } => {
            if channel_mut(state, &channel)?.kind != ChannelKind::App {
                return Err(CommandError::NotAppChannel);
            }
            state.channels.retain(|c| c.id != channel);
            state.talk.drops(&channel);
            state.overrides.retain(|o| o.channel_id != channel);
        }
        Command::MoveChannel { channel, index } => {
            let from = state
                .channels
                .iter()
                .position(|c| c.id == channel)
                .ok_or(CommandError::UnknownChannel(channel))?;
            if index >= state.channels.len() {
                return Err(CommandError::OutOfRange("index"));
            }
            let moved = state.channels.remove(from);
            state.channels.insert(index, moved);
        }
        Command::SetOverride { bundle_id, app_name, channel } => {
            let bundle_id = bundle_id.trim().to_string();
            if bundle_id.is_empty() {
                return Err(CommandError::InvalidBundleId);
            }
            match channel {
                None => state.overrides.retain(|o| o.bundle_id != bundle_id),
                Some(channel) => {
                    if channel_mut(state, &channel)?.kind != ChannelKind::App {
                        return Err(CommandError::OverrideTarget);
                    }
                    match state.overrides.iter_mut().find(|o| o.bundle_id == bundle_id) {
                        Some(existing) => {
                            existing.app_name = app_name;
                            existing.channel_id = channel;
                        }
                        None => state.overrides.push(AppOverride { bundle_id, app_name, channel_id: channel, active: false }),
                    }
                }
            }
        }
        Command::SetDialMix { mix } => state.dial_mix = mix,
        Command::SetListen { listen } => {
            state.listen = listen;
            if let Some(mix) = listen.mix() {
                state.dial_mix = mix;
            }
        }
        Command::SetHardwareVolume { hardware_volume } => {
            state.hardware_volume = hardware_volume;
            if hardware_volume == HardwareVolume::Headphones {
                state.hardware_target = None;
            }
        }
        Command::SetChannelAppearance { channel, appearance } => {
            let channel = channel_mut(state, &channel)?;
            if channel.kind.is_fixed() && appearance.icon != channel.appearance.icon {
                return Err(CommandError::FixedChannel);
            }
            channel.appearance = appearance;
        }
        Command::SetMixAppearance { mix, appearance } => mix_mut(state, mix).appearance = appearance,
        Command::PlaySound { sound } | Command::StopSound { sound } => {
            sound_index(state, &sound)?;
            return Ok(());
        }
        Command::StopAllSounds | Command::PauseMedia | Command::ResumeMedia | Command::WatchNowPlaying { .. } => return Ok(()),
        Command::SetDiscordApp { client_id, client_secret } => {
            let (id, secret) = (client_id.trim(), client_secret.trim());
            if id.chars().count() > MAX_DISCORD_CHARS || secret.chars().count() > MAX_DISCORD_CHARS {
                return Err(CommandError::OutOfRange("discord application"));
            }
            return if id.is_empty() || !secret.is_empty() { Ok(()) } else { Err(CommandError::OutOfRange("clientSecret")) };
        }
        Command::ConnectDiscord | Command::SetDiscordMute { .. } | Command::SetDiscordDeaf { .. } => return Ok(()),
        Command::SetDiscordDevices { input, output } => {
            let blank = |value: &Option<String>| value.as_deref().is_none_or(|v| v.trim().is_empty());
            if blank(&input) && blank(&output) {
                return Err(CommandError::OutOfRange("discord devices"));
            }
            if [&input, &output].into_iter().flatten().any(|v| v.chars().count() > MAX_DISCORD_CHARS) {
                return Err(CommandError::OutOfRange("discord device"));
            }
            return Ok(());
        }
        Command::AllowMediaAccess { bundle_id } => {
            let asked = state.now_playing.players.iter().any(|p| p.bundle_id == bundle_id && p.hint == Some(PlayerHint::NotAsked));
            return if asked { Ok(()) } else { Err(CommandError::UnknownPlayer(bundle_id)) };
        }
        Command::MediaControl { player, action, position, volume, muted, seconds, rate } => {
            let found = state.now_playing.players.iter().find(|p| p.id == player).ok_or(CommandError::UnknownPlayer(player))?;
            if !action.allowed_by(&found.capabilities) {
                return Err(CommandError::UnsupportedAction(match action {
                    MediaAction::Play => "play",
                    MediaAction::Pause => "pause",
                    MediaAction::Next => "skip to the next track",
                    MediaAction::Previous => "go to the previous track",
                    MediaAction::Seek => "seek",
                    MediaAction::SetVolume => "change the volume",
                    MediaAction::SetMuted => "mute",
                    MediaAction::Skip => "skip by seconds",
                    MediaAction::SetRate => "change the speed",
                }));
            }
            let valid = |value: Option<f64>, ok: fn(f64) -> bool| value.is_some_and(|v| v.is_finite() && ok(v));
            match action {
                MediaAction::Seek if !valid(position, |p| p >= 0.0) => return Err(CommandError::OutOfRange("position")),
                MediaAction::SetVolume if !valid(volume, |v| (0.0..=1.0).contains(&v)) => return Err(CommandError::OutOfRange("volume")),
                MediaAction::SetMuted if muted.is_none() => return Err(CommandError::OutOfRange("muted")),
                MediaAction::Skip if !valid(seconds, |s| s.abs() <= MAX_SKIP_SECS) => return Err(CommandError::OutOfRange("seconds")),
                MediaAction::SetRate if !valid(rate, |r| (MIN_RATE..=MAX_RATE).contains(&r)) => return Err(CommandError::OutOfRange("rate")),
                _ => {}
            }
            return Ok(());
        }
        Command::Talk { open, close, latched, target } => {
            let target = target.unwrap_or_else(TalkTarget::mic);
            if let TalkTarget::Channel(id) = &target {
                channel_mut(state, id)?;
            }
            state.talk.starts(open, close, latched, target);
            return Ok(());
        }
        Command::StopTalk => {
            state.talk.stops();
            return Ok(());
        }
        Command::SetPushToTalk { mix, enabled, channel } => {
            channel_mut(state, channel.as_deref().unwrap_or(MIC_CHANNEL_ID))?.sends.get_mut(mix).push_to_talk = enabled;
            return Ok(());
        }
        Command::AddEffect { channel, kind, index } => return effects::add_effect(state, &channel, kind, index),
        Command::RemoveEffect { effect } => return effects::remove_effect(state, &effect),
        Command::MoveEffect { effect, channel, index } => return effects::move_effect(state, &effect, channel.as_deref(), index),
        Command::SetEffect { effect, enabled, params } => return effects::set_effect(state, &effect, enabled, params),
        Command::SetNoiseSuppression { enabled, strength } => return effects::set_mic_noise_suppression(state, enabled, strength),
        Command::SetMicGain { db, enabled } => return effects::set_mic_gain(state, db, enabled),
        Command::SetPrivacy { enabled } => {
            state.set_privacy(enabled);
            return Ok(());
        }
        Command::SetPrivacyScene { scene_id } => {
            if let Some(id) = &scene_id {
                if !state.video.scenes.iter().any(|s| &s.id == id) {
                    return Err(CommandError::UnknownScene(id.clone()));
                }
            }
            state.privacy.scene_id = scene_id;
            return Ok(());
        }
        Command::UpdateSound { sound, name, emoji, category, volume, mode } => {
            let index = sound_index(state, &sound)?;
            let name = name.as_deref().map(checked_name).transpose()?;
            let emoji = emoji.as_deref().map(checked_emoji).transpose()?;
            let category = category.as_deref().map(checked_category).transpose()?;
            let volume = volume.map(checked_volume).transpose()?;
            let target = &mut state.sounds[index];
            if let Some(name) = name {
                target.name = name;
            }
            if let Some(emoji) = emoji {
                target.emoji = emoji;
            }
            if let Some(category) = category {
                target.category = category;
            }
            if let Some(volume) = volume {
                target.volume = volume;
            }
            if let Some(mode) = mode {
                target.mode = mode;
            }
            return Ok(());
        }
        Command::RemoveSound { sound } => {
            let index = sound_index(state, &sound)?;
            state.sounds.remove(index);
            state.playing.retain(|id| *id != sound);
            return Ok(());
        }
        Command::MoveSound { sound, index } => {
            let from = sound_index(state, &sound)?;
            if index >= state.sounds.len() {
                return Err(CommandError::OutOfRange("index"));
            }
            let moved = state.sounds.remove(from);
            state.sounds.insert(index, moved);
            return Ok(());
        }
        Command::Video(command) => return apply_video(state, command),
    }
    state.refresh_destinations();
    Ok(())
}

fn mix_mut(state: &mut State, id: MixId) -> &mut crate::state::Mix {
    let index = state.mixes.iter().position(|m| m.id == id).unwrap_or(0);
    &mut state.mixes[index]
}
