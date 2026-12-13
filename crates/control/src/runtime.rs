//! The audio side of the core as the control thread sees it: it assigns engine slots, writes
//! gains into the engine's atomics and tells the device worker which bridges should exist. It
//! never calls the platform's device functions; the worker does (see `worker`), and what it
//! found comes back as reports.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use audio::chain::{NOISE_POOL, Stage};
use audio::denoiser::DenoiserFactory;
use audio::dynamics::db_to_gain;
use audio::engine::Shared;
use audio::frames::SAMPLE_RATE;
use audio::gain::{to_dbfs, volume_to_gain};
use audio::noise::NoiseStatus;
use audio::params::{MAX_CHANNELS, MAX_EFFECTS, MIC_SLOT, Mix as AudioMix, SOUNDBOARD_SLOT};
use model::{
    CaptureStatus, Channel, ChannelKind, Device, DeviceRole, EffectKind, EffectMeters, EffectParams, HardwareLevel, HardwareVolume, Meters, MixId,
    MixMeters, OwnDevice, PlayingChannel, RunningApp, State, choose_target,
};
use platform::{Bluetooth, DeviceInfo, Direction, OutputLevel};

use crate::demand::{CAPTURE_HOLD, Source, Wish};
use crate::device_info::paired_seeds;
use crate::driver::DriverProfile;
use crate::hardware::LevelWish;
use crate::platform::Platform;
use crate::worker::{GatePlan, InputPlan, Job, Report, Spec, Topology, WorkerLink};

const SLOT_MIC: usize = MIC_SLOT;
const SLOT_SYSTEM: usize = 1;
const SLOT_ALERTS: usize = 3;
const FIRST_APP_SLOT: usize = SLOT_ALERTS + 1;

const _: () = assert!(SOUNDBOARD_SLOT < SLOT_ALERTS);

/// In the support folder: the name of the last shared memory object (ADR-0029).
const SHARED_NAME_FILE: &str = "shared-audio-name";

/// Talk and Privacy change the mic's sends over this long, so opening and closing never click.
const TALK_RAMP: Duration = Duration::from_millis(15);

/// A worker operation that runs longer than this is reported as stuck.
const WATCHDOG_AFTER: Duration = Duration::from_secs(5);
/// A worker operation that runs longer than this is a hang: the app exits so launchd starts it
/// again (ADR-0028). The calls seen to come back by themselves while coreaudiod restarted took
/// 13 to 77 s, so this is above that.
pub const HANG_AFTER: Duration = Duration::from_secs(90);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

const _: () = assert!(MAX_CHANNELS == model::MAX_CHANNELS);

fn audio_mix(mix: MixId) -> AudioMix {
    match mix {
        MixId::Personal => AudioMix::Personal,
        MixId::Chat => AudioMix::Chat,
        MixId::Stream => AudioMix::Stream,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hang {
    pub operation: String,
    pub waited: Duration,
}

pub struct AudioRuntime {
    profile: DriverProfile,
    bluetooth: Arc<dyn Bluetooth>,
    worker: WorkerLink,
    report: Option<Report>,
    reports_seen: u64,
    reports_merged: u64,
    slots: HashMap<String, usize>,
    sent: u64,
    worker_lost: bool,
    watchdog_after: Duration,
    hang_after: Duration,
    stuck: Option<String>,
    level_applied: u64,
    level_sent: Option<LevelWish>,
    /// The same for the personal output device's volume (ADR-0025): the last change taken in, the
    /// device it came from and the wish last sent.
    personal_applied: u64,
    personal_uid: Option<String>,
    personal_sent: Option<LevelWish>,
    /// The effect each insert of the noise suppression pool works for (ADR-0042). Kept across
    /// engines: the settings are applied again to every engine the worker builds.
    pool: [Option<String>; NOISE_POOL],
    /// Inserts given to another effect whose miss count has not been started again yet.
    fresh: [bool; NOISE_POOL],
    denoiser: DenoiserFactory,
}

impl Drop for AudioRuntime {
    fn drop(&mut self) {
        self.worker.shutdown(SHUTDOWN_WAIT);
    }
}

impl AudioRuntime {
    pub fn new(platform: Platform, profile: DriverProfile) -> io::Result<AudioRuntime> {
        let name_file = platform.directories.support().join(SHARED_NAME_FILE);
        AudioRuntime::with_hold(platform, profile, CAPTURE_HOLD, Some(name_file))
    }

    /// `hold` is how long a source stays open after the last need ends. `name_file` is where the
    /// name of the last shared memory object is kept between runs.
    pub(crate) fn with_hold(
        platform: Platform,
        profile: DriverProfile,
        hold: Duration,
        name_file: Option<PathBuf>,
    ) -> io::Result<AudioRuntime> {
        let bluetooth = Arc::clone(&platform.bluetooth);
        let worker = WorkerLink::spawn(platform, profile.clone(), hold, name_file)?;
        Ok(AudioRuntime {
            profile,
            bluetooth,
            worker,
            report: None,
            reports_seen: 0,
            reports_merged: 0,
            slots: HashMap::new(),
            sent: 0,
            worker_lost: false,
            watchdog_after: WATCHDOG_AFTER,
            hang_after: HANG_AFTER,
            stuck: None,
            level_applied: 0,
            level_sent: None,
            personal_applied: 0,
            personal_uid: None,
            personal_sent: None,
            pool: Default::default(),
            fresh: [false; NOISE_POOL],
            denoiser: denoise::factory(),
        })
    }

    /// Replaces the noise suppression engine, for tests that must not load the real model.
    pub fn use_denoiser(&mut self, factory: DenoiserFactory) {
        self.denoiser = factory;
    }

    /// State, delay and missed frames of a noise suppression effect, or none while it has no
    /// insert or there is no engine.
    pub fn noise_status(&self, effect: &str) -> Option<NoiseStatus> {
        let index = self.pool.iter().position(|id| id.as_deref() == Some(effect))?;
        self.shared().map(|shared| shared.noise[index].status())
    }

    /// Gives each noise suppression effect an insert of the pool and writes every chain, with its
    /// gains, into the engine. Loading a model happens on the insert's worker thread: `noise_status`
    /// shows when it plays.
    fn apply_chains(&mut self, state: &State) {
        let noise = |effect: &&model::Effect| effect.kind == EffectKind::NoiseSuppression;
        let wanted: Vec<&model::Effect> = state.channels.iter().flat_map(|c| &c.effects).filter(noise).collect();
        for (index, entry) in self.pool.iter_mut().enumerate() {
            if entry.as_ref().is_some_and(|id| !wanted.iter().any(|e| &e.id == id)) {
                *entry = None;
                self.fresh[index] = true;
            }
        }
        for effect in &wanted {
            if !self.pool.iter().any(|id| id.as_ref() == Some(&effect.id)) {
                if let Some(index) = self.pool.iter().position(|id| id.is_none()) {
                    self.pool[index] = Some(effect.id.clone());
                    self.fresh[index] = true;
                }
            }
        }
        let Some(shared) = self.report.as_ref().and_then(|r| r.master.as_ref()).map(|m| &m.shared) else { return };
        for (index, fresh) in self.fresh.iter_mut().enumerate() {
            if std::mem::take(fresh) {
                shared.noise[index].reset_misses();
            }
        }
        for (index, id) in self.pool.iter().enumerate() {
            let effect = wanted.iter().find(|e| Some(&e.id) == id.as_ref());
            shared.chains.set_noise_used(index, effect.is_some());
            let (enabled, strength) = match effect.map(|e| e.params) {
                Some(EffectParams::NoiseSuppression { strength }) => (effect.is_some_and(|e| e.enabled), strength),
                _ => (false, 1.0),
            };
            shared.noise[index].set(enabled, strength, &self.denoiser);
        }
        for channel in &state.channels {
            let Some(slot) = self.slots.get(&channel.id).copied() else { continue };
            let stages: Vec<Stage> = channel
                .effects
                .iter()
                .filter_map(|effect| match effect.kind {
                    EffectKind::Gain => Some(Stage::Gain),
                    EffectKind::NoiseSuppression => self.pool.iter().position(|id| id.as_ref() == Some(&effect.id)).map(Stage::Noise),
                })
                .collect();
            shared.chains.set_layout(slot, &stages);
            for (position, effect) in channel.effects.iter().enumerate().take(MAX_EFFECTS) {
                if effect.kind == EffectKind::Gain {
                    shared.chains.set_gain(slot, position, db_to_gain(effect.effective_gain_db()));
                }
            }
        }
    }

    pub fn with_watchdog(mut self, after: Duration) -> AudioRuntime {
        self.watchdog_after = after;
        self
    }

    pub fn with_hang_after(mut self, after: Duration) -> AudioRuntime {
        self.hang_after = after;
        self
    }

    /// Connects a paired Bluetooth device. The system call blocks for seconds, so it runs on its own
    /// thread, away from the control thread and the device worker; `done` gets the outcome there.
    pub fn connect_bluetooth(&self, address: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let bluetooth = Arc::clone(&self.bluetooth);
        let spawned = thread::Builder::new().name("bluetooth-connect".to_string()).spawn(move || {
            let result = bluetooth.connect(&address).map_err(|e| e.to_string());
            if let Err(error) = &result {
                tracing::warn!(%address, %error, "cannot connect the Bluetooth device");
            }
            done(result);
        });
        if let Err(error) = spawned {
            tracing::error!(%error, "cannot start the Bluetooth connection thread");
        }
    }

    pub fn running(&self) -> bool {
        self.report.as_ref().is_some_and(|r| r.master.is_some())
    }

    pub fn chat_in_use(&self) -> bool {
        self.report.as_ref().is_some_and(|r| r.chat_in_use)
    }

    pub(crate) fn shared(&self) -> Option<&Arc<Shared>> {
        self.report.as_ref().and_then(|r| r.master.as_ref()).map(|m| &m.shared)
    }

    pub fn drain(&mut self) -> bool {
        let mut fresh = false;
        loop {
            match self.worker.reports.try_recv() {
                Ok(report) => {
                    self.report = Some(report);
                    self.reports_seen += 1;
                    fresh = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return fresh,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.worker_lost = true;
                    return fresh;
                }
            }
        }
    }

    /// Waits until the worker has handled everything sent so far. Used at startup and in tests;
    /// the control loop never waits.
    pub fn wait_settled(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            self.drain();
            if self.report.as_ref().is_some_and(|r| r.generation == self.sent) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            match self.worker.reports.recv_timeout(left) {
                Ok(report) => {
                    self.report = Some(report);
                    self.reports_seen += 1;
                }
                Err(_) => return false,
            }
        }
    }

    /// True when the stuck-operation status changed since the last call. Logs the change.
    pub fn watchdog_changed(&mut self) -> bool {
        let now = self.worker.busy.stuck(self.watchdog_after).map(|(what, _)| what);
        if now == self.stuck {
            return false;
        }
        match &now {
            Some(what) => tracing::error!(operation = %what, "device worker is stuck in a system audio call"),
            None => tracing::info!("device worker is responsive again"),
        }
        self.stuck = now;
        true
    }

    /// The operation the worker has been in for longer than `hang_after`, which it is not
    /// expected to come back from. Only the operation's start counts, so a worker that keeps
    /// finishing slow calls is not a hang.
    pub fn hung(&self) -> Option<Hang> {
        let (operation, waited) = self.worker.busy.stuck(self.hang_after)?;
        Some(Hang { operation, waited })
    }

    fn sync_slots(&mut self, state: &State) {
        let gone: Vec<String> =
            self.slots.keys().filter(|id| state.channel(id).is_none()).cloned().collect();
        for id in gone {
            if let Some(slot) = self.slots.remove(&id) {
                if let Some(shared) = self.shared() {
                    for mix in MixId::ALL {
                        shared.params.set_target(slot, audio_mix(mix), 0.0);
                        shared.params.set_send_gain(slot, audio_mix(mix), 0.0);
                    }
                    shared.chains.set_layout(slot, &[]);
                }
            }
        }
        for channel in &state.channels {
            if self.slots.contains_key(&channel.id) {
                continue;
            }
            let slot = match channel.kind {
                ChannelKind::Mic => Some(SLOT_MIC),
                ChannelKind::System => Some(SLOT_SYSTEM),
                ChannelKind::Alerts => Some(SLOT_ALERTS),
                ChannelKind::Soundboard => Some(SOUNDBOARD_SLOT),
                ChannelKind::App => (FIRST_APP_SLOT..MAX_CHANNELS).find(|s| !self.slots.values().any(|used| used == s)),
            };
            if let Some(slot) = slot {
                self.slots.insert(channel.id.clone(), slot);
            }
        }
    }

    /// Writes channel and mix volumes and mutes into the engine's gain targets. Cheap: no device calls.
    pub fn apply_params(&mut self, state: &State) {
        self.apply_chains(state);
        self.send_level(state);
        let device_volume = self.personal_device_volume(state);
        let Some(shared) = self.shared() else { return };
        let params = &shared.params;
        let rate = self.report.as_ref().and_then(|r| r.master.as_ref()).map_or(f64::from(SAMPLE_RATE), |m| m.sample_rate);
        let ramp_frames = (rate * TALK_RAMP.as_secs_f64()).round() as u32;
        for channel in &state.channels {
            let Some(slot) = self.slots.get(&channel.id) else { continue };
            // Talk and push-to-talk ramp the send (ADR-0043), so a channel they can reach gets the short ramp.
            let ramps = channel.kind == ChannelKind::Mic || channel.sends.has_push_to_talk() || state.talk_reaches(channel);
            for mix in &state.mixes {
                let send = channel.sends.get(mix.id);
                let send_muted = state.send_silent(channel, mix.id);
                let silent = send_muted || mix.muted;
                // The device volume is the Personal master, so it is not applied here as well.
                let master = if device_volume && mix.id == MixId::Personal { 1.0 } else { volume_to_gain(mix.volume) };
                let gain = if silent { 0.0 } else { volume_to_gain(send.volume) * master };
                // The ramp goes first: the engine must not see the new target with the old ramp.
                if ramps {
                    params.set_ramp_frames(*slot, audio_mix(mix.id), ramp_frames);
                }
                params.set_target(*slot, audio_mix(mix.id), gain);
                let send_gain = if send_muted { 0.0 } else { volume_to_gain(send.volume) };
                params.set_send_gain(*slot, audio_mix(mix.id), send_gain);
            }
        }
        for (mix, gain) in Self::monitor_gains(state, device_volume) {
            params.set_monitor_gain(audio_mix(mix), gain);
        }
    }

    fn send_level(&mut self, state: &State) {
        let HardwareLevel { volume, muted } = state.hardware_level();
        let wish = LevelWish { level: OutputLevel { volume, muted }, seen: self.level_applied };
        if self.level_sent == Some(wish) {
            return;
        }
        if self.worker.send(Job::Level(wish)) {
            self.level_sent = Some(wish);
        } else {
            self.worker_lost = true;
        }
        let master = state.mix(MixId::Personal);
        let wish = LevelWish { level: OutputLevel { volume: master.volume, muted: false }, seen: self.personal_applied };
        if self.personal_sent != Some(wish) {
            if self.worker.send(Job::PersonalLevel(wish)) {
                self.personal_sent = Some(wish);
            } else {
                self.worker_lost = true;
            }
        }
    }

    /// True when the selected personal output device has a volume control, which is then the
    /// Personal master (ADR-0025).
    fn personal_device_volume(&self, state: &State) -> bool {
        let level = self.report.as_ref().and_then(|r| r.personal_level.as_ref());
        level.is_some_and(|(uid, _)| state.selection.personal_output_uid.as_deref() == Some(uid.as_str()))
    }

    /// Takes a volume or mute change made on Virtual Output into the model, then picks the
    /// channel the controls act on from the apps that play now (ADR-0024).
    fn sync_hardware(&mut self, state: &mut State) {
        let Some(report) = &self.report else { return };
        if let Some(level) = report.level.filter(|l| l.seq > self.level_applied) {
            self.level_applied = level.seq;
            state.set_hardware_level(HardwareLevel { volume: level.level.volume, muted: level.level.muted });
        }
        match &report.personal_level {
            // The first look at a device is not a change: the model's level goes to it.
            Some((uid, level)) if self.personal_uid.as_ref() != Some(uid) => {
                self.personal_uid = Some(uid.clone());
                self.personal_applied = level.seq;
            }
            Some((uid, level)) if level.seq > self.personal_applied => {
                self.personal_applied = level.seq;
                if state.selection.personal_output_uid.as_deref() == Some(uid.as_str()) {
                    state.set_personal_master_volume(level.level.volume);
                }
            }
            Some(_) => {}
            None => self.personal_uid = None,
        }
        let playing: Vec<PlayingChannel> = report
            .playing
            .iter()
            .filter_map(|(slot, since)| {
                let (id, _) = self.slots.iter().find(|(_, s)| *s == slot)?;
                Some(PlayingChannel { channel_id: id.clone(), since: *since })
            })
            .collect();
        state.hardware_target = choose_target(state, &playing);
    }

    /// Gain of each mix on its way to the personal output (ADR-0020). The Personal mix already
    /// carries its master in the channel gains. A mix heard in its place goes through the Personal
    /// master as a monitor level, and the Personal mute still silences the headphones. With
    /// `device_volume` the device applies the master volume, so only the mute is left here.
    pub(crate) fn monitor_gains(state: &State, device_volume: bool) -> [(MixId, f32); 3] {
        let personal = state.mix(MixId::Personal);
        let volume = if device_volume { 1.0 } else { volume_to_gain(personal.volume) };
        let level = if personal.muted { 0.0 } else { volume };
        MixId::ALL.map(|mix| {
            let gain = match state.listen.mix() {
                Some(listened) if listened == mix => if mix == MixId::Personal { 1.0 } else { level },
                _ => 0.0,
            };
            (mix, gain)
        })
    }

    fn bundle_ids(state: &State, channel: &Channel) -> Vec<String> {
        state.overrides.iter().filter(|o| o.channel_id == channel.id).map(|o| o.bundle_id.clone()).collect()
    }

    /// What could make the channel audible, from its sends. A send counts when it is not muted,
    /// has volume and its mix is audible. Only the Mic has a manual switch.
    fn wish(state: &State, channel: &Channel) -> Wish {
        // Push-to-talk, Privacy and a talk's close do not count: the source is open before the key
        // is pressed. An open talk lets a muted send through, so it wants the source too.
        let on = |id: MixId| {
            let (send, mix) = (channel.sends.get(id), state.mix(id));
            let muted = send.muted && !(state.talk_reaches(channel) && state.talk.opens(id));
            !muted && send.volume > 0.0 && !mix.muted && mix.volume > 0.0
        };
        // Heard in the headphones: the listened mix's send is on and, for a mix heard in place
        // of Personal, the Personal master lets it through.
        let personal = match state.listen.mix() {
            Some(MixId::Personal) => on(MixId::Personal),
            Some(listened) => {
                let master = state.mix(MixId::Personal);
                on(listened) && !master.muted && master.volume > 0.0
            }
            None => false,
        };
        Wish {
            enabled: channel.kind != ChannelKind::Mic || state.mic.enabled,
            chat: on(MixId::Chat),
            stream: on(MixId::Stream),
            personal: personal && state.selection.personal_output_uid.is_some(),
        }
    }

    /// The wish of each channel that opens its source on demand. Compared before and after a
    /// command to see whether the worker must hear about it now.
    pub(crate) fn current_wishes(state: &State) -> Vec<(String, Wish)> {
        state
            .channels
            .iter()
            .filter(|c| matches!(c.kind, ChannelKind::Mic | ChannelKind::System | ChannelKind::Alerts | ChannelKind::App))
            .map(|c| (c.id.clone(), Self::wish(state, c)))
            .collect()
    }

    fn topology(&mut self, state: &State) -> Topology {
        self.sent += 1;
        let inputs = state
            .channels
            .iter()
            .filter_map(|channel| {
                let slot = *self.slots.get(&channel.id)?;
                let (spec, source) = match channel.kind {
                    ChannelKind::Mic => (state.selection.mic_uid.clone().map_or(Spec::Idle, Spec::Device), Some(Source::Always)),
                    ChannelKind::System => (Spec::Device(self.profile.output_tap_uid.clone()), Some(Source::VirtualOutput)),
                    ChannelKind::Alerts => (Spec::Device(self.profile.alerts_tap_uid.clone()), Some(Source::VirtualAlerts)),
                    ChannelKind::Soundboard => return None,
                    ChannelKind::App => {
                        let ids = Self::bundle_ids(state, channel);
                        if ids.is_empty() { (Spec::Idle, None) } else { (Spec::Apps(ids.clone()), Some(Source::Apps(ids))) }
                    }
                };
                let gate = source.map(|source| GatePlan { wish: Self::wish(state, channel), source });
                Some(InputPlan { slot, label: channel.name.clone(), spec, gate })
            })
            .collect();
        Topology {
            generation: self.sent,
            inputs,
            personal: state.selection.personal_output_uid.clone().map_or(Spec::Idle, Spec::Device),
            stream: self.profile.stream_feed_uid.clone().map_or(Spec::Idle, Spec::Device),
            track_playing: state.hardware_volume == HardwareVolume::PlayingApp,
        }
    }

    /// Slots, gains, then a request to the worker to bring the bridges in line with `state`.
    /// Returns at once; the result shows up in a later report (see `drain` and `sync_state`).
    pub fn refresh(&mut self, state: &mut State) {
        self.drain();
        self.merge_devices(state);
        self.sync_slots(state);
        self.sync_hardware(state);
        self.apply_params(state);
        let topology = self.topology(state);
        if !self.worker.send(Job::Apply(topology)) {
            self.worker_lost = true;
        }
        self.fill_state(state);
    }

    pub fn sync_state(&mut self, state: &mut State) -> bool {
        let switched = self.merge_devices(state);
        self.sync_hardware(state);
        self.apply_params(state);
        self.fill_state(state);
        switched
    }

    /// Asks the worker to release every device and tap (the Mac is going to sleep). The next
    /// `refresh` rebuilds them.
    pub fn suspend(&mut self) {
        self.sent += 1;
        if !self.worker.send(Job::Suspend(self.sent)) {
            self.worker_lost = true;
        }
    }

    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if let Some(what) = &self.stuck {
            problems.push(format!("audio system is not responding: {what}"));
        }
        if self.worker_lost {
            problems.push("audio device worker stopped".to_string());
        }
        let Some(report) = &self.report else {
            problems.push("waiting for the audio system".to_string());
            return problems;
        };
        problems.extend(report.master_problem.iter().cloned());
        if report.master.is_some() {
            problems.extend(
                report.inputs.values().chain([&report.personal, &report.stream]).filter_map(|e| e.problem.clone()),
            );
        }
        problems
    }

    fn present_devices(&self, list: &[DeviceInfo], direction: Direction) -> Vec<Device> {
        let mut devices: Vec<Device> = list
            .iter()
            .filter(|d| !d.uid.starts_with(&format!("{}.", branding::APP_BUNDLE_ID)) && !self.profile.is_driver_uid(&d.uid))
            .filter(|d| match direction {
                Direction::Input => d.input_channels > 0,
                Direction::Output => d.output_channels > 0,
            })
            .map(|d| Device {
                uid: d.uid.clone(),
                name: d.name.clone(),
                transport: d.transport.clone(),
                is_virtual: d.is_virtual,
                present: true,
            })
            .collect();
        devices.sort_by(|a, b| {
            a.is_virtual.cmp(&b.is_virtual).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.uid.cmp(&b.uid))
        });
        devices
    }

    fn own_devices(&self, list: &[DeviceInfo]) -> Vec<OwnDevice> {
        self.profile
            .user_devices()
            .into_iter()
            .map(|(uid, fallback, direction)| {
                let found = list.iter().find(|d| d.uid == uid);
                OwnDevice {
                    uid: uid.to_string(),
                    name: found.map_or(fallback, |d| d.name.as_str()).to_string(),
                    direction,
                    present: found.is_some(),
                }
            })
            .collect()
    }

    /// Smart switch: merges the devices the worker found into the priority lists, which picks
    /// the active mic and output. True when that changed a selection, so the bridges must follow.
    /// Each report counts once, so absence is debounced per report and not per call.
    fn merge_devices(&mut self, state: &mut State) -> bool {
        let Some(report) = &self.report else { return false };
        if self.reports_merged == self.reports_seen {
            return false;
        }
        self.reports_merged = self.reports_seen;
        let before = state.selection.clone();
        state.devices.own = self.own_devices(&report.devices);
        state.devices.info.clone_from(&report.device_facts);
        state.sync_devices(DeviceRole::Mic, self.present_devices(&report.devices, Direction::Input));
        state.sync_devices(DeviceRole::PersonalOutput, self.present_devices(&report.devices, Direction::Output));
        state.seed_devices(DeviceRole::Mic, paired_seeds(&report.paired, Direction::Input));
        state.seed_devices(DeviceRole::PersonalOutput, paired_seeds(&report.paired, Direction::Output));
        state.selection != before
    }

    fn fill_state(&self, state: &mut State) {
        let problems = self.problems();
        state.engine.message = (!problems.is_empty()).then(|| problems.join("; "));
        let Some(report) = &self.report else { return };
        state.running_apps = report
            .apps
            .iter()
            .map(|a| RunningApp {
                bundle_id: a.bundle_id.clone(),
                name: a.name.clone(),
                pid: a.pid,
                icon_version: report.icon_versions.get(&a.bundle_id).cloned(),
            })
            .collect();
        for app in &mut state.overrides {
            app.active = self
                .slots
                .get(&app.channel_id)
                .and_then(|slot| report.inputs.get(slot))
                .and_then(|e| e.attached.as_ref())
                .is_some_and(|a| a.is_tap);
        }
        for channel in &mut state.channels {
            let capture = self.slots.get(&channel.id).and_then(|slot| report.captures.get(slot));
            channel.capture = capture.map_or_else(CaptureStatus::default, |c| CaptureStatus { active: c.active, reasons: c.reasons.clone() });
        }
        let mic = state.channels.iter().find(|c| c.kind == ChannelKind::Mic).map(|c| c.capture.clone());
        if let Some(mic) = mic {
            state.mic.active = mic.active;
            state.mic.reasons = mic.reasons;
        }
        state.engine.running = report.master.is_some();
        state.engine.driver_installed = report.driver_installed;
        state.engine.sample_rate = report.master.as_ref().map_or(SAMPLE_RATE, |m| m.sample_rate.round() as u32);
        state.engine.xruns = report.master.as_ref().map_or(0, |m| m.xruns);
        state.refresh_destinations();
    }

    pub fn read_meters(&self, state: &State) -> Meters {
        let floor = [-120.0, -120.0];
        let Some(shared) = self.shared() else {
            return Meters {
                channels: state.channels.iter().map(|c| (c.id.clone(), floor)).collect(),
                mixes: MixMeters { personal: floor, chat: floor, stream: floor },
                sends: state
                    .channels
                    .iter()
                    .map(|c| (c.id.clone(), MixMeters { personal: floor, chat: floor, stream: floor }))
                    .collect(),
                sounds: HashMap::new(),
                effects: state.channels.iter().flat_map(|c| &c.effects).map(|e| (e.id.clone(), EffectMeters { peak: floor, limiter_reduction_db: (e.kind == EffectKind::Gain).then_some(0.0) })).collect(),
            };
        };
        let meters = &shared.meters;
        let db = |peak: [f32; 2]| [to_dbfs(peak[0]), to_dbfs(peak[1])];
        let mut effects = HashMap::new();
        for channel in &state.channels {
            let Some(slot) = self.slots.get(&channel.id).copied() else { continue };
            for position in 0..MAX_EFFECTS {
                let (peak, reduction) = (db(meters.take_effect(slot, position)), meters.take_limiter(slot, position));
                if let Some(effect) = channel.effects.get(position) {
                    let limiter_reduction_db = (effect.kind == EffectKind::Gain).then_some(reduction);
                    effects.insert(effect.id.clone(), EffectMeters { peak, limiter_reduction_db });
                }
            }
        }
        Meters {
            channels: state
                .channels
                .iter()
                .map(|c| (c.id.clone(), self.slots.get(&c.id).map_or(floor, |slot| db(meters.take_channel(*slot)))))
                .collect(),
            mixes: MixMeters {
                personal: db(meters.take_mix(AudioMix::Personal)),
                chat: db(meters.take_mix(AudioMix::Chat)),
                stream: db(meters.take_mix(AudioMix::Stream)),
            },
            sends: state
                .channels
                .iter()
                .filter_map(|c| {
                    let slot = *self.slots.get(&c.id)?;
                    let send = |mix: AudioMix| db(meters.take_send(slot, mix));
                    let levels = MixMeters {
                        personal: send(AudioMix::Personal),
                        chat: send(AudioMix::Chat),
                        stream: send(AudioMix::Stream),
                    };
                    Some((c.id.clone(), levels))
                })
                .collect(),
            sounds: HashMap::new(),
            effects,
        }
    }

    pub fn describe_bridges(&self) -> Vec<String> {
        let Some(report) = &self.report else { return Vec::new() };
        let mut lines = Vec::new();
        for endpoint in report.inputs.values().chain([&report.personal, &report.stream]) {
            if let Some(stats) = endpoint.attached.as_ref().and_then(|a| a.stats.as_ref()) {
                let s = stats.snapshot();
                lines.push(format!(
                    "{}: fill={} ratio={:.6} underruns={} overruns={}",
                    endpoint.label, s.fill_frames, s.ratio, s.underruns, s.overruns
                ));
            }
        }
        lines
    }
}
