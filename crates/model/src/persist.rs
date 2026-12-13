use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::appearance::{Appearance, IconId};
use crate::command::{MAX_CHANNELS, checked_name};
use crate::devices::{MAX_REMEMBERED, remembered_stub};
use crate::effects::{DEFAULT_NOISE_STRENGTH, Effect, clean_chains, mic_chain};
use crate::hardware::HardwareVolume;
use crate::sound::{MAX_SOUND_MS, MAX_SOUNDS, Sound, checked_category, checked_emoji, sound_file_is_valid};
use crate::state::{ALERTS_CHANNEL_ID, AppOverride, CaptureStatus, Channel, ChannelKind, Device, Devices, Listen, MixId, SOUNDBOARD_CHANNEL_ID, Selection, State};
use crate::video::{
    BUILTIN_BRB_IMAGE_ID, ImageInfo, Layer, Scene, Source, SourceKind, VideoState, builtin_brb_image, crop_is_valid,
    image_dimensions_are_valid, new_source, normalized_color, opacity_is_valid, rect_is_valid,
};

/// Schema version of `state.json`. Bump it with a migration when stored fields change.
/// 2 added `video`; a version 1 file loads with the default video setup.
/// 3 added `sounds` and the soundboard channel; older files load with an empty soundboard.
/// 4 added the device priority lists; older files seed them from the selection.
/// 5 added the per-device icons; older files load with none.
/// 6 added the alerts channel; older files get it after the system channel.
/// 7 added the push-to-talk mixes and the privacy scene; older files load with no push-to-talk
/// mix and the Be right back scene as the privacy scene, when it exists.
/// 8 added noise suppression on the mic; older files load with it off at the default strength.
/// 9 added the mic gain; older files load with 0 dB.
/// 10 added the mic gain switch; older files load with it on.
/// 11 moved noise suppression and the mic gain into the effect chains of the channels; older
/// files get the Mic chain `[noiseSuppression, gain]` from the values they stored.
/// 12 moved push-to-talk into the sends of the channels (ADR-0043); older files get it on the
/// Mic's sends in the mixes they listed.
pub const STATE_VERSION: u32 = 12;
const OLDEST_READABLE_VERSION: u32 = 1;

const STATE_FILE: &str = "state.json";
const BACKUP_FILE: &str = "state.json.bak";
const TEMP_FILE: &str = "state.json.tmp";
const CORRUPT_FILE: &str = "state.json.corrupt";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredMix {
    id: MixId,
    volume: f32,
    muted: bool,
    #[serde(default)]
    appearance: Appearance,
    #[serde(default)]
    hidden: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSource {
    id: String,
    name: String,
    #[serde(flatten)]
    kind: SourceKind,
}

fn default_noise_strength() -> f32 {
    DEFAULT_NOISE_STRENGTH
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredVideo {
    /// Missing in files saved before the manual switch existed.
    #[serde(default = "enabled_by_default")]
    enabled: bool,
    #[serde(default)]
    output_window_open: bool,
    active_scene_id: String,
    scenes: Vec<Scene>,
    sources: Vec<StoredSource>,
    images: Vec<ImageInfo>,
}

impl StoredVideo {
    /// `restore_scene` is the scene to store as the active one while Privacy has switched away
    /// from it: Privacy is runtime only.
    fn from_video(video: &VideoState, restore_scene: Option<&str>) -> StoredVideo {
        let active = restore_scene.filter(|id| video.scenes.iter().any(|s| s.id == *id)).unwrap_or(&video.active_scene_id);
        StoredVideo {
            enabled: video.enabled,
            output_window_open: video.output_window.open,
            active_scene_id: active.to_string(),
            scenes: video.scenes.clone(),
            sources: video
                .sources
                .iter()
                .map(|s| StoredSource { id: s.id.clone(), name: s.name.clone(), kind: s.kind.clone() })
                .collect(),
            images: video.images.iter().filter(|i| i.id != BUILTIN_BRB_IMAGE_ID).cloned().collect(),
        }
    }

    /// Applies stored data over the defaults, dropping what refers to something missing. Data
    /// that cannot form a working setup (no scenes, duplicate ids) leaves the defaults.
    fn apply_to(self, video: &mut VideoState) {
        let mut scene_ids = HashSet::new();
        let mut source_ids = HashSet::new();
        let ids_unique = self.scenes.iter().all(|s| scene_ids.insert(s.id.as_str()))
            && self.sources.iter().all(|s| source_ids.insert(s.id.as_str()));
        if self.scenes.is_empty() || !ids_unique {
            return;
        }
        let mut images = vec![builtin_brb_image()];
        for image in self.images {
            if image_dimensions_are_valid(&image) && image.id != BUILTIN_BRB_IMAGE_ID && !images.iter().any(|i| i.id == image.id) {
                images.push(image);
            }
        }
        let sources: Vec<Source> = self
            .sources
            .into_iter()
            .filter_map(|stored| {
                let kind = match stored.kind {
                    SourceKind::Image(mut settings) => {
                        if settings.image_id.as_ref().is_some_and(|id| !images.iter().any(|i| &i.id == id)) {
                            settings.image_id = None;
                        }
                        SourceKind::Image(settings)
                    }
                    SourceKind::Color(mut settings) => {
                        settings.color = normalized_color(&settings.color)?;
                        SourceKind::Color(settings)
                    }
                    other => other,
                };
                Some(new_source(&stored.id, &stored.name, kind))
            })
            .collect();
        let scenes: Vec<Scene> = self
            .scenes
            .into_iter()
            .map(|mut scene| {
                scene.layers.retain(|l| layer_is_sound(l, &sources));
                scene
            })
            .collect();
        video.active_scene_id = if scenes.iter().any(|s| s.id == self.active_scene_id) {
            self.active_scene_id
        } else {
            scenes[0].id.clone()
        };
        video.enabled = self.enabled;
        video.output_window.open = self.output_window_open;
        video.scenes = scenes;
        video.sources = sources;
        video.images = images;
    }
}

fn layer_is_sound(layer: &Layer, sources: &[Source]) -> bool {
    sources.iter().any(|s| s.id == layer.source_id)
        && rect_is_valid(&layer.rect)
        && crop_is_valid(&layer.crop)
        && opacity_is_valid(layer.opacity)
}

/// Every remembered device in priority order. `present` is runtime only and stored as false.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDevices {
    inputs: Vec<Device>,
    outputs: Vec<Device>,
}

impl StoredDevices {
    fn from_devices(devices: &Devices) -> StoredDevices {
        let absent = |list: &[Device]| list.iter().cloned().map(|d| Device { present: false, ..d }).collect();
        StoredDevices { inputs: absent(&devices.inputs), outputs: absent(&devices.outputs) }
    }

    /// Keeps unique uids and the first `MAX_REMEMBERED`. `selected` goes first when the list lacks it.
    fn cleaned(list: Vec<Device>, selected: Option<&str>) -> Vec<Device> {
        let mut seen = HashSet::new();
        let mut cleaned: Vec<Device> = list.into_iter().map(|d| Device { present: false, ..d }).filter(|d| seen.insert(d.uid.clone())).collect();
        if let Some(uid) = selected.filter(|uid| !seen.contains(*uid)) {
            cleaned.insert(0, remembered_stub(uid));
        }
        cleaned.truncate(MAX_REMEMBERED);
        cleaned
    }
}

/// The part of `State` that survives a restart: no devices, engine status or running apps.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredState {
    version: u32,
    channels: Vec<Channel>,
    mixes: Vec<StoredMix>,
    selection: Selection,
    /// Missing in files saved before the manual mic switch existed: the mic stays switched on.
    #[serde(default = "enabled_by_default")]
    mic_enabled: bool,
    overrides: Vec<AppOverride>,
    dial_mix: MixId,
    /// Missing in files saved before the listened mix existed: Personal.
    #[serde(default)]
    listen: Listen,
    /// Missing in files saved before the hardware volume setting existed: Headphones.
    #[serde(default)]
    hardware_volume: HardwareVolume,
    /// Missing in version 1 files.
    #[serde(default)]
    video: Option<StoredVideo>,
    /// Missing in files older than version 3.
    #[serde(default)]
    sounds: Vec<Sound>,
    /// Missing in files older than version 4.
    #[serde(default)]
    devices: Option<StoredDevices>,
    /// Missing in files older than version 5. Icon ids are kept as text so an unknown one drops
    /// that entry instead of making the whole file unreadable.
    #[serde(default)]
    device_icons: BTreeMap<String, String>,
    /// Read from files older than version 12, which get it on the Mic's sends. Never written.
    #[serde(default, skip_serializing)]
    push_to_talk: Vec<MixId>,
    /// Missing in files older than version 7, which get the default scene. A null is a choice.
    #[serde(default)]
    privacy_scene_id: Option<String>,
    /// The next four are read from files older than version 11 and never written.
    #[serde(default, skip_serializing)]
    noise_suppression_enabled: bool,
    #[serde(default = "default_noise_strength", skip_serializing)]
    noise_suppression_strength: f32,
    #[serde(default, skip_serializing)]
    mic_gain_db: f32,
    #[serde(default = "enabled_by_default", skip_serializing)]
    mic_gain_enabled: bool,
}

impl StoredState {
    fn from_state(state: &State) -> StoredState {
        StoredState {
            version: STATE_VERSION,
            channels: state.channels.iter().cloned().map(|c| Channel { capture: CaptureStatus::default(), effects: c.effects.into_iter().map(|e| Effect { status: None, ..e }).collect(), ..c }).collect(),
            mixes: state.mixes.iter().map(|m| StoredMix { id: m.id, volume: m.volume, muted: m.muted, appearance: m.appearance, hidden: m.hidden }).collect(),
            selection: state.selection.clone(),
            mic_enabled: state.mic.enabled,
            overrides: state.overrides.iter().cloned().map(|o| AppOverride { active: false, ..o }).collect(),
            dial_mix: state.dial_mix,
            listen: state.listen,
            hardware_volume: state.hardware_volume,
            video: Some(StoredVideo::from_video(&state.video, state.privacy.enabled.then_some(state.privacy.restore_scene.as_deref()).flatten())),
            sounds: state.sounds.clone(),
            devices: Some(StoredDevices::from_devices(&state.devices)),
            device_icons: state.devices.icons.iter().map(|(uid, icon)| (uid.clone(), icon_text(*icon))).collect(),
            push_to_talk: Vec::new(),
            privacy_scene_id: state.privacy.scene_id.clone(),
            noise_suppression_enabled: false,
            noise_suppression_strength: DEFAULT_NOISE_STRENGTH,
            mic_gain_db: 0.0,
            mic_gain_enabled: true,
        }
    }

    fn into_state(self) -> Result<State, String> {
        if !(OLDEST_READABLE_VERSION..=STATE_VERSION).contains(&self.version) {
            return Err(format!("unsupported schema version {}", self.version));
        }
        let mut seen = HashSet::new();
        if self.channels.len() > MAX_CHANNELS || !self.channels.iter().all(|c| seen.insert(c.id.clone())) {
            return Err("invalid channel list".to_string());
        }
        for (id, kind) in [("mic", ChannelKind::Mic), ("system", ChannelKind::System)] {
            if !self.channels.iter().any(|c| c.id == id && c.kind == kind) {
                return Err(format!("missing channel {id}"));
            }
        }
        let soundboard = |c: &&Channel| c.kind == ChannelKind::Soundboard;
        let soundboard_ok = self.channels.iter().filter(soundboard).all(|c| c.id == SOUNDBOARD_CHANNEL_ID)
            && self.channels.iter().filter(soundboard).count() <= 1;
        let alerts = |c: &&Channel| c.kind == ChannelKind::Alerts;
        let alerts_ok = self.channels.iter().filter(alerts).all(|c| c.id == ALERTS_CHANNEL_ID) && self.channels.iter().filter(alerts).count() <= 1;
        if !soundboard_ok
            || !alerts_ok
            || self.channels.iter().any(|c| c.kind == ChannelKind::Mic && c.id != "mic" || c.kind == ChannelKind::System && c.id != "system")
            || self.channels.iter().any(|c| c.id == SOUNDBOARD_CHANNEL_ID && c.kind != ChannelKind::Soundboard)
            || self.channels.iter().any(|c| c.id == ALERTS_CHANNEL_ID && c.kind != ChannelKind::Alerts)
        {
            return Err("unexpected built-in channel".to_string());
        }

        let mut state = State::new();
        for stored in &self.mixes {
            if let Some(mix) = state.mixes.iter_mut().find(|m| m.id == stored.id) {
                mix.volume = unit(stored.volume);
                mix.muted = stored.muted;
                mix.appearance = stored.appearance;
                mix.hidden = stored.hidden;
            }
        }
        if state.mixes.iter().all(|m| m.hidden) {
            state.mixes.iter_mut().for_each(|m| m.hidden = false);
        }
        state.channels = self.channels;
        clean_chains(&mut state.channels);
        if self.version < 11 {
            if let Some(mic) = state.channels.iter_mut().find(|c| c.kind == ChannelKind::Mic) {
                mic.effects = mic_chain(self.noise_suppression_enabled, self.noise_suppression_strength, self.mic_gain_db, self.mic_gain_enabled);
            }
        }
        if !state.channels.iter().any(|c| c.kind == ChannelKind::Alerts) {
            let at = state.channels.iter().position(|c| c.kind == ChannelKind::System).map_or(0, |i| i + 1);
            state.channels.insert(at, State::default_alerts_channel());
        }
        if !state.channels.iter().any(|c| c.kind == ChannelKind::Soundboard) {
            let at = state.channels.iter().rposition(|c| matches!(c.kind, ChannelKind::System | ChannelKind::Alerts)).map_or(0, |i| i + 1);
            state.channels.insert(at, State::default_soundboard_channel());
        }
        for channel in &mut state.channels {
            for mix in MixId::ALL {
                let send = channel.sends.get_mut(mix);
                send.volume = unit(send.volume);
            }
        }
        state.overrides = self
            .overrides
            .into_iter()
            .filter(|o| state.channels.iter().any(|c| c.id == o.channel_id && c.kind == ChannelKind::App))
            .map(|o| AppOverride { active: false, ..o })
            .collect();
        let stored = self.devices.unwrap_or(StoredDevices { inputs: Vec::new(), outputs: Vec::new() });
        state.devices.inputs = StoredDevices::cleaned(stored.inputs, self.selection.mic_uid.as_deref());
        state.devices.outputs = StoredDevices::cleaned(stored.outputs, self.selection.personal_output_uid.as_deref());
        state.devices.icons = clean_device_icons(self.device_icons, &state.devices);
        state.selection = self.selection;
        state.mic.enabled = self.mic_enabled;
        state.dial_mix = self.dial_mix;
        state.listen = self.listen;
        state.hardware_volume = self.hardware_volume;
        if let Some(video) = self.video {
            video.apply_to(&mut state.video);
        }
        state.sounds = clean_sounds(self.sounds);
        if self.version < 12 {
            if let Some(mic) = state.channels.iter_mut().find(|c| c.kind == ChannelKind::Mic) {
                for mix in self.push_to_talk {
                    mic.sends.get_mut(mix).push_to_talk = true;
                }
            }
        }
        state.privacy.scene_id = if self.version < 7 {
            state.default_privacy_scene()
        } else {
            self.privacy_scene_id.filter(|id| state.video.scenes.iter().any(|s| &s.id == id))
        };
        Ok(state)
    }
}

fn icon_text(icon: IconId) -> String {
    serde_json::to_value(icon).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

fn clean_device_icons(stored: BTreeMap<String, String>, devices: &Devices) -> BTreeMap<String, IconId> {
    stored
        .into_iter()
        .filter(|(uid, _)| devices.inputs.iter().chain(&devices.outputs).any(|d| &d.uid == uid))
        .filter_map(|(uid, icon)| Some((uid, serde_json::from_value(serde_json::Value::String(icon)).ok()?)))
        .collect()
}

/// Keeps the sounds that can still play: unique ids, a safe file name, a sane length. Fields
/// that fail their check fall back to a neutral value instead of dropping the sound.
fn clean_sounds(stored: Vec<Sound>) -> Vec<Sound> {
    let mut seen = HashSet::new();
    stored
        .into_iter()
        .filter(|s| sound_file_is_valid(&s.file) && (1..=MAX_SOUND_MS).contains(&s.duration_ms))
        .filter_map(|s| Some(Sound { name: checked_name(&s.name).ok()?, ..s }))
        .filter(|s| seen.insert(s.id.clone()))
        .take(MAX_SOUNDS)
        .map(|s| Sound {
            emoji: s.emoji.as_deref().and_then(|e| checked_emoji(e).ok().flatten()),
            category: s.category.as_deref().and_then(|c| checked_category(c).ok().flatten()),
            volume: unit(s.volume),
            ..s
        })
        .collect()
}

fn unit(volume: f32) -> f32 {
    if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadSource {
    Defaults,
    Primary,
    Backup,
}

pub struct LoadOutcome {
    pub state: State,
    pub source: LoadSource,
    pub warnings: Vec<String>,
}

/// `state.json` in a folder, written atomically, with the last known good copy in `state.json.bak`.
pub struct StateStore {
    dir: PathBuf,
}

impl StateStore {
    pub fn new(dir: impl Into<PathBuf>) -> StateStore {
        StateStore { dir: dir.into() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn read(path: &Path) -> Result<Option<State>, String> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let stored: StoredState = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        stored.into_state().map(Some)
    }

    /// Reads the state, falling back to the backup and then to defaults. A damaged file is kept
    /// as `state.json.corrupt` for inspection and never stops the start.
    pub fn load(&self) -> LoadOutcome {
        let mut warnings = Vec::new();
        match Self::read(&self.path(STATE_FILE)) {
            Ok(Some(state)) => return LoadOutcome { state, source: LoadSource::Primary, warnings },
            Ok(None) => {}
            Err(error) => {
                warnings.push(format!("{STATE_FILE} is unusable ({error})"));
                if let Err(e) = fs::rename(self.path(STATE_FILE), self.path(CORRUPT_FILE)) {
                    warnings.push(format!("could not keep the damaged file: {e}"));
                }
            }
        }
        match Self::read(&self.path(BACKUP_FILE)) {
            Ok(Some(state)) => {
                warnings.push(format!("restored from {BACKUP_FILE}"));
                return LoadOutcome { state, source: LoadSource::Backup, warnings };
            }
            Ok(None) => {}
            Err(error) => warnings.push(format!("{BACKUP_FILE} is unusable ({error})")),
        }
        LoadOutcome { state: State::new(), source: LoadSource::Defaults, warnings }
    }

    pub fn snapshot(state: &State) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&StoredState::from_state(state))
    }

    /// Writes `json` (from `snapshot`) through a temp file and a rename, after copying the
    /// current file to the backup if it is valid.
    pub fn save(&self, json: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let temp = self.path(TEMP_FILE);
        let mut file = File::create(&temp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        drop(file);

        let current = self.path(STATE_FILE);
        if matches!(Self::read(&current), Ok(Some(_))) {
            fs::copy(&current, self.path(BACKUP_FILE))?;
        }
        fs::rename(&temp, &current)
    }
}
