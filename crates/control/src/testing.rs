//! A fake platform for the runtime and the features: devices and taps are callbacks the test drives by hand.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use assert_no_alloc::assert_no_alloc;
use model::{Command, MixId, State, apply};
use platform::{
    AppAudioTap, AudioApp, AudioDevices, AudioStream, BluetoothDevice, DeviceInfo, DeviceTiming, Direction, InputCallback, Notify,
    AppTap, OutputCallback, OutputLevel, PlatformError, PowerEvent, Result, SharedAudio, SharedRegion, Subscription, SystemIntegration, TapCallbackFactory, TapStream,
};

use crate::demand::CAPTURE_HOLD;
use crate::driver::DriverProfile;
use crate::platform::Platform;
use crate::runtime::AudioRuntime;

pub const FRAMES: usize = 512;

#[derive(Default)]
pub struct World {
    pub timings: HashMap<String, DeviceTiming>,
    pub infos: Vec<DeviceInfo>,
    pub inputs: HashMap<String, InputCallback>,
    pub outputs: HashMap<String, OutputCallback>,
    pub processes: Vec<(String, u32)>,
    pub taps: HashMap<u32, InputCallback>,
    /// Pids that have a tap, read or not.
    pub muted: Vec<u32>,
    pub outputting: Vec<String>,
    pub next_id: u64,
    pub opened: Vec<String>,
    /// Opening this uid waits on the gate, like a system call that hangs.
    pub hang_on: Option<(String, Arc<Gate>)>,
    pub waiting: bool,
    pub in_use: Vec<String>,
    pub paired: Vec<BluetoothDevice>,
    pub connected: Vec<String>,
    pub levels: HashMap<String, OutputLevel>,
    pub level_writes: Vec<OutputLevel>,
    pub system_sounds: Option<String>,
    /// Setting the system sounds device fails, like it does while the audio service restarts.
    pub system_sounds_fail: bool,
    pub system_sounds_sets: u32,
    pub lookups: Vec<String>,
    pub running_watches: Vec<RunningWatch>,
    pub shared: SharedFake,
}

/// The driver's shared memory as the fake platform offers it: the object is the one the driver's
/// own tests wrote (ring 0 holds sample times 100 to 199, ring 1 holds 1000 to 1019).
#[derive(Default)]
pub struct SharedFake {
    pub supported: bool,
    pub fail: Option<String>,
    pub corrupt: bool,
    pub opens: Vec<Option<String>>,
    pub support_checks: u32,
    pub names: u32,
    /// What the driver says it is, changed by a restart that keeps the device IDs.
    pub nonce: u32,
    pub object: Option<Arc<Vec<AtomicU64>>>,
}

pub const GOLDEN: &[u8] = include_bytes!("../../../platforms/shared/shm_golden.bin");

pub struct GoldenRegion(pub Arc<Vec<AtomicU64>>);

impl SharedRegion for GoldenRegion {
    fn as_ptr(&self) -> *const u8 {
        self.0.as_ptr().cast::<u8>()
    }

    fn len(&self) -> usize {
        GOLDEN.len()
    }
}

pub fn golden_object() -> Arc<Vec<AtomicU64>> {
    Arc::new(
        GOLDEN
            .chunks(8)
            .map(|chunk| {
                let mut word = [0_u8; 8];
                word[..chunk.len()].copy_from_slice(chunk);
                AtomicU64::new(u64::from_le_bytes(word))
            })
            .collect(),
    )
}

pub struct RunningWatch {
    pub ids: Vec<(String, u64)>,
    pub alive: Arc<AtomicBool>,
    pub notify: Notify,
}

pub struct Listening(pub Arc<AtomicBool>);

impl Subscription for Listening {}

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Reports that `uid` started or stopped running to the listeners that still know its ID, like
/// Core Audio does. Returns how many were told.
pub fn fire_running(world: &Shared, uid: &str) -> usize {
    let told: Vec<Notify> = {
        let w = world.lock().unwrap();
        let current = w.timings.get(uid).map(|t| t.device_id);
        w.running_watches
            .iter()
            .filter(|watch| watch.alive.load(Ordering::SeqCst))
            .filter(|watch| watch.ids.iter().any(|(u, id)| u == uid && Some(*id) == current))
            .map(|watch| Arc::clone(&watch.notify))
            .collect()
    };
    for notify in &told {
        notify();
    }
    told.len()
}

pub fn live_running_watches(world: &Shared) -> usize {
    world.lock().unwrap().running_watches.iter().filter(|watch| watch.alive.load(Ordering::SeqCst)).count()
}

#[derive(Default)]
pub struct Gate {
    pub open: Mutex<bool>,
    pub changed: Condvar,
}

impl Gate {
    pub fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }

    pub fn wait(&self) {
        let guard = self.open.lock().unwrap();
        let _ = self.changed.wait_timeout_while(guard, Duration::from_secs(30), |open| !*open).unwrap();
    }
}

pub type Shared = Arc<Mutex<World>>;

pub fn timing(world: &mut World, channels: u32) -> DeviceTiming {
    world.next_id += 1;
    DeviceTiming { device_id: world.next_id, sample_rate: 48_000.0, buffer_frames: FRAMES as u32, clock_domain: 0, channels }
}

pub fn add_device(world: &Shared, uid: &str, name: &str, direction: Direction) {
    let mut w = world.lock().unwrap();
    let t = timing(&mut w, 2);
    w.timings.insert(uid.to_string(), t);
    let channels = |d| if d == direction { 2 } else { 0 };
    w.infos.retain(|i| i.uid != uid);
    w.infos.push(DeviceInfo {
        uid: uid.to_string(),
        name: name.to_string(),
        transport: "builtin".to_string(),
        is_virtual: false,
        input_channels: channels(Direction::Input),
        output_channels: channels(Direction::Output),
    });
}

pub fn remove_device(world: &Shared, uid: &str) {
    let mut w = world.lock().unwrap();
    w.timings.remove(uid);
    w.infos.retain(|i| i.uid != uid);
}

pub struct Handle {
    pub world: Shared,
    pub uid: String,
    pub output: bool,
}

impl AudioStream for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut w = self.world.lock().unwrap();
        if self.output {
            w.outputs.remove(&self.uid);
        } else {
            w.inputs.remove(&self.uid);
        }
    }
}

pub struct FakeDevices(pub Shared);

impl platform::Bluetooth for FakeDevices {
    fn paired(&self) -> Vec<BluetoothDevice> {
        self.0.lock().unwrap().paired.clone()
    }

    fn refresh(&self) {}

    fn connect(&self, address: &str) -> Result<()> {
        self.0.lock().unwrap().connected.push(address.to_string());
        Ok(())
    }
}

pub struct Quiet;

impl Subscription for Quiet {}

impl AudioDevices for FakeDevices {
    fn list(&self) -> Vec<DeviceInfo> {
        self.0.lock().unwrap().infos.clone()
    }

    fn timing(&self, uid: &str, direction: Direction) -> Option<DeviceTiming> {
        let info_channels = |w: &World| {
            w.infos.iter().find(|i| i.uid == uid).map(|i| match direction {
                Direction::Input => i.input_channels,
                Direction::Output => i.output_channels,
            })
        };
        let mut w = self.0.lock().unwrap();
        w.lookups.push(uid.to_string());
        let mut t = *w.timings.get(uid)?;
        t.channels = info_channels(&w).unwrap_or(t.channels);
        Some(t)
    }

    fn watch(&self, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(Quiet))
    }

    fn is_running_somewhere(&self, uid: &str) -> bool {
        self.0.lock().unwrap().in_use.iter().any(|u| u == uid)
    }

    fn watch_running(&self, uids: &[String], notify: Notify) -> Result<Box<dyn Subscription>> {
        let mut w = self.0.lock().unwrap();
        let ids = uids.iter().filter_map(|uid| Some((uid.clone(), w.timings.get(uid)?.device_id))).collect();
        let alive = Arc::new(AtomicBool::new(true));
        w.running_watches.push(RunningWatch { ids, alive: Arc::clone(&alive), notify });
        Ok(Box::new(Listening(alive)))
    }

    fn output_level(&self, uid: &str) -> Option<OutputLevel> {
        self.0.lock().unwrap().levels.get(uid).copied()
    }

    fn set_output_level(&self, uid: &str, level: OutputLevel) -> Result<()> {
        let mut w = self.0.lock().unwrap();
        // Like the driver's steps, the device keeps only two decimals.
        let stored = OutputLevel { volume: (level.volume * 100.0).round() / 100.0, ..level };
        w.levels.insert(uid.to_string(), stored);
        w.level_writes.push(level);
        Ok(())
    }

    fn watch_output_level(&self, _uid: &str, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(Quiet))
    }

    fn system_sounds_device(&self) -> Option<String> {
        self.0.lock().unwrap().system_sounds.clone()
    }

    fn set_system_sounds_device(&self, uid: &str) -> Result<()> {
        let mut w = self.0.lock().unwrap();
        w.system_sounds_sets += 1;
        if w.system_sounds_fail {
            return Err(PlatformError::Failed("the audio service is restarting".to_string()));
        }
        w.system_sounds = Some(uid.to_string());
        Ok(())
    }

    fn watch_system_sounds_device(&self, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(Quiet))
    }

    fn shared_audio_supported(&self, _uid: &str) -> bool {
        let mut w = self.0.lock().unwrap();
        w.shared.support_checks += 1;
        w.shared.supported
    }

    fn shared_audio_nonce(&self, _uid: &str) -> Option<String> {
        let w = self.0.lock().unwrap();
        w.shared.supported.then(|| format!("nonce{}", w.shared.nonce))
    }

    fn open_shared_audio(&self, _uid: &str, previous: Option<&str>) -> Result<SharedAudio> {
        let mut w = self.0.lock().unwrap();
        w.shared.opens.push(previous.map(str::to_string));
        if let Some(message) = &w.shared.fail {
            return Err(PlatformError::Failed(message.clone()));
        }
        w.shared.names += 1;
        let object = golden_object();
        if w.shared.corrupt {
            object[0].store(0, Ordering::SeqCst);
        }
        w.shared.object = Some(Arc::clone(&object));
        Ok(SharedAudio { name: format!("/mx.fake{:020}", w.shared.names), region: Box::new(GoldenRegion(object)) })
    }

    fn open_input(&self, uid: &str, callback: InputCallback) -> Result<Box<dyn AudioStream>> {
        let gate = {
            let mut w = self.0.lock().unwrap();
            let gate = w.hang_on.as_ref().filter(|(blocked, _)| blocked == uid).map(|(_, gate)| Arc::clone(gate));
            w.waiting |= gate.is_some();
            gate
        };
        if let Some(gate) = gate {
            gate.wait();
        }
        let mut w = self.0.lock().unwrap();
        w.opened.push(uid.to_string());
        w.inputs.insert(uid.to_string(), callback);
        drop(w);
        Ok(Box::new(Handle { world: Arc::clone(&self.0), uid: uid.to_string(), output: false }))
    }

    fn open_output(&self, uid: &str, callback: OutputCallback) -> Result<Box<dyn AudioStream>> {
        let mut w = self.0.lock().unwrap();
        w.opened.push(uid.to_string());
        w.outputs.insert(uid.to_string(), callback);
        drop(w);
        Ok(Box::new(Handle { world: Arc::clone(&self.0), uid: uid.to_string(), output: true }))
    }
}

pub struct FakeTap {
    pub world: Shared,
    pub pid: u32,
}

impl AudioStream for FakeTap {}

impl TapStream for FakeTap {
    fn timing(&self) -> DeviceTiming {
        DeviceTiming { device_id: 0, sample_rate: 48_000.0, buffer_frames: FRAMES as u32, clock_domain: 0, channels: 2 }
    }
}

impl Drop for FakeTap {
    fn drop(&mut self) {
        self.world.lock().unwrap().taps.remove(&self.pid);
    }
}

pub struct FakeAppTap {
    pub world: Shared,
    pub pid: u32,
    pub pids: Vec<u32>,
}

impl AppTap for FakeAppTap {
    fn processes(&self) -> &[u32] {
        &self.pids
    }

    fn capture(&self, make_callback: TapCallbackFactory<'_>) -> Result<Box<dyn TapStream>> {
        let tap = FakeTap { world: Arc::clone(&self.world), pid: self.pid };
        let callback = make_callback(tap.timing())?;
        self.world.lock().unwrap().taps.insert(self.pid, callback);
        Ok(Box::new(tap))
    }
}

impl Drop for FakeAppTap {
    fn drop(&mut self) {
        self.world.lock().unwrap().muted.retain(|pid| *pid != self.pid);
    }
}

pub struct FakeApps(pub Shared);

impl AppAudioTap for FakeApps {
    fn running_apps(&self) -> Vec<AudioApp> {
        let w = self.0.lock().unwrap();
        w.processes.iter().map(|(b, pid)| AudioApp { bundle_id: b.clone(), name: b.clone(), pid: *pid }).collect()
    }

    fn processes_of(&self, bundle_ids: &[String]) -> Vec<u32> {
        let w = self.0.lock().unwrap();
        w.processes.iter().filter(|(b, _)| bundle_ids.contains(b)).map(|(_, pid)| *pid).collect()
    }

    fn is_outputting(&self, bundle_ids: &[String]) -> bool {
        let w = self.0.lock().unwrap();
        w.processes.iter().any(|(b, _)| bundle_ids.contains(b) && w.outputting.contains(b))
    }

    fn follow_apps(&self, _bundle_ids: &[String]) {}

    fn watch(&self, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(Quiet))
    }

    fn start_tap(&self, bundle_ids: &[String]) -> Result<Box<dyn AppTap>> {
        let pids = self.processes_of(bundle_ids);
        let pid = *pids.first().ok_or_else(|| PlatformError::NotFound("no process".to_string()))?;
        self.0.lock().unwrap().muted.push(pid);
        Ok(Box::new(FakeAppTap { world: Arc::clone(&self.0), pid, pids }))
    }
}

pub struct FakeSystem;

impl SystemIntegration for FakeSystem {
    fn watch_power(&self, _notify: Arc<dyn Fn(PowerEvent) + Send + Sync>) -> Result<Box<dyn Subscription>> {
        Ok(Box::new(Quiet))
    }
}

pub struct NoDecoder;

impl platform::AudioDecoder for NoDecoder {
    fn decode(&self, _path: &std::path::Path, _max_frames: usize) -> Result<platform::DecodedAudio> {
        Err(PlatformError::Failed("no decoder in tests".to_string()))
    }
}

pub struct NoMedia;

impl platform::SoundAttribution for NoMedia {}

impl platform::PauseMedia for NoMedia {
    fn pause(&self, _playing: &[String]) -> Vec<platform::MediaReport> {
        Vec::new()
    }

    fn resume(&self, _bundle_ids: &[String]) -> Vec<platform::MediaReport> {
        Vec::new()
    }
}

impl platform::NowPlaying for NoMedia {
    fn snapshot(&self, _artwork_dir: &std::path::Path) -> platform::NowPlayingSnapshot {
        platform::NowPlayingSnapshot::default()
    }

    fn allow_access(&self, _bundle_id: &str) -> std::result::Result<(), platform::MediaProblem> {
        Err(platform::MediaProblem::Failed)
    }

    fn control(&self, _player: &str, _action: platform::MediaAction, _value: Option<f64>) -> std::result::Result<(), platform::MediaProblem> {
        Err(platform::MediaProblem::Failed)
    }
}

pub struct NoIcons;

impl platform::AppIcons for NoIcons {
    fn version(&self, _bundle_id: &str) -> Option<String> {
        None
    }

    fn png(&self, _bundle_id: &str, _size: u32) -> Option<Vec<u8>> {
        None
    }
}

pub struct FakeDirectories;

impl platform::Directories for FakeDirectories {
    fn support(&self) -> std::path::PathBuf {
        std::env::temp_dir().join("app-fake-support")
    }

    fn cache(&self) -> std::path::PathBuf {
        std::env::temp_dir().join("app-fake-cache")
    }

    fn logs(&self) -> std::path::PathBuf {
        std::env::temp_dir().join("app-fake-logs")
    }
}

pub struct NoMainLoop;

impl platform::MainLoop for NoMainLoop {
    fn run(&self) {}

    fn request_stop(&self) {}
}

pub fn tone() -> Vec<f32> {
    (0..FRAMES).flat_map(|i| {
        let v = (i as f32 * 0.07).sin() * 0.5;
        [v, v]
    })
    .collect()
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |a, s| a.max(s.abs()))
}

pub struct Rig {
    pub world: Shared,
    pub runtime: AudioRuntime,
    pub state: State,
    pub profile: DriverProfile,
}

impl Rig {
    pub fn new() -> Rig {
        Rig::with_hold(CAPTURE_HOLD)
    }

    pub fn with_hold(hold: Duration) -> Rig {
        let world: Shared = Arc::default();
        let profile = DriverProfile::production();
        let platform = Platform {
            devices: Arc::new(FakeDevices(Arc::clone(&world))),
            bluetooth: Arc::new(FakeDevices(Arc::clone(&world))),
            apps: Arc::new(FakeApps(Arc::clone(&world))),
            system: Arc::new(FakeSystem),
            decoder: Arc::new(NoDecoder),
            icons: Arc::new(NoIcons),
            pause_media: Arc::new(NoMedia),
            now_playing: Arc::new(NoMedia),
            directories: Arc::new(FakeDirectories),
            main_loop: Arc::new(NoMainLoop),
        };
        Rig { world, runtime: AudioRuntime::with_hold(platform, profile.clone(), hold, None).unwrap(), state: State::new(), profile }
    }

    pub fn install_driver(&self) {
        add_device(&self.world, &self.profile.mic_feed_uid, "feed", Direction::Output);
        add_device(&self.world, &self.profile.output_tap_uid, "tap", Direction::Input);
        add_device(&self.world, self.profile.stream_feed_uid.as_deref().unwrap(), "stream feed", Direction::Output);
        let mut w = self.world.lock().unwrap();
        for t in w.timings.values_mut() {
            t.clock_domain = 7;
        }
    }

    pub fn install_alerts(&self) {
        add_device(&self.world, &self.profile.alerts_uid, "Virtual Alerts", Direction::Output);
        add_device(&self.world, &self.profile.alerts_tap_uid, "Virtual Alerts Tap", Direction::Input);
        let mut w = self.world.lock().unwrap();
        for t in w.timings.values_mut() {
            t.clock_domain = 7;
        }
    }

    pub fn refresh(&mut self) {
        self.runtime.refresh(&mut self.state);
        assert!(self.runtime.wait_settled(Duration::from_secs(5)), "worker did not settle");
        while self.runtime.sync_state(&mut self.state) {
            self.runtime.refresh(&mut self.state);
            assert!(self.runtime.wait_settled(Duration::from_secs(5)), "worker did not settle");
        }
    }

    pub fn suspend(&mut self) {
        self.runtime.suspend();
        assert!(self.runtime.wait_settled(Duration::from_secs(5)), "worker did not settle");
    }

    pub fn run(&mut self, command: Command) {
        apply(&mut self.state, command).unwrap();
        self.refresh();
    }

    /// Plays `blocks` of audio: every producer in `feeds` pushes a tone, then the master and the
    /// personal output render once. Returns the last chat and personal blocks.
    pub fn pump(&self, feeds: &[&str], blocks: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut chat, mut personal) = (vec![0.0; FRAMES * 2], vec![0.0; FRAMES * 2]);
        let block = tone();
        for _ in 0..blocks {
            let mut w = self.world.lock().unwrap();
            for uid in feeds {
                if let Some(callback) = w.inputs.get_mut(*uid) {
                    callback(&block);
                }
            }
            if let Some(callback) = w.outputs.get_mut(&self.profile.mic_feed_uid) {
                assert_no_alloc(|| callback(&mut chat));
            }
            if let Some(callback) = w.outputs.get_mut("speaker") {
                callback(&mut personal);
            }
        }
        (chat, personal)
    }
}

pub fn devices_rig() -> Rig {
    let mut rig = Rig::new();
    rig.install_driver();
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    rig
}

pub fn mic_open(rig: &Rig) -> bool {
    rig.world.lock().unwrap().inputs.contains_key("mic")
}

pub fn set_in_use(rig: &Rig, uid: &str, in_use: bool) {
    let mut w = rig.world.lock().unwrap();
    w.in_use.retain(|u| u != uid);
    if in_use {
        w.in_use.push(uid.to_string());
    }
}

pub fn chat_uid(rig: &Rig) -> String {
    rig.profile.mic_uid.clone()
}

/// Devices present, with the mic's personal send muted so only the virtual devices can need it.
pub fn quiet_mic_rig(hold: Duration) -> Rig {
    let mut rig = Rig::with_hold(hold);
    apply(&mut rig.state, Command::SetMute { channel: "mic".into(), mix: MixId::Personal, muted: true }).unwrap();
    rig.install_driver();
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    rig
}

pub fn bare_platform(world: &Shared) -> Platform {
    Platform {
        devices: Arc::new(FakeDevices(Arc::clone(world))),
        bluetooth: Arc::new(FakeDevices(Arc::clone(world))),
        apps: Arc::new(FakeApps(Arc::clone(world))),
        system: Arc::new(FakeSystem),
        decoder: Arc::new(NoDecoder),
        icons: Arc::new(NoIcons),
        pause_media: Arc::new(NoMedia),
        now_playing: Arc::new(NoMedia),
        directories: Arc::new(FakeDirectories),
        main_loop: Arc::new(NoMainLoop),
    }
}

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn tap_open(rig: &Rig) -> bool {
    rig.world.lock().unwrap().inputs.contains_key(&rig.profile.output_tap_uid)
}

pub fn output_uid(rig: &Rig) -> String {
    rig.profile.output_uid.clone()
}

pub fn set_playing(rig: &Rig, bundle_id: &str, playing: bool) {
    let mut w = rig.world.lock().unwrap();
    w.outputting.retain(|b| b != bundle_id);
    if playing {
        w.outputting.push(bundle_id.to_string());
    }
}

pub fn launch(rig: &Rig, bundle_id: &str, pid: u32) {
    rig.world.lock().unwrap().processes.push((bundle_id.to_string(), pid));
}

pub fn route_to_new_channel(rig: &mut Rig, name: &str, bundle_id: &str) -> String {
    rig.run(Command::AddChannel { name: name.into() });
    let channel = rig.state.channels.last().unwrap().id.clone();
    rig.run(Command::SetOverride { bundle_id: bundle_id.into(), app_name: name.into(), channel: Some(channel.clone()) });
    channel
}

pub fn muted(rig: &Rig, pid: u32) -> bool {
    rig.world.lock().unwrap().muted.contains(&pid)
}

pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn alerts_tap_open(rig: &Rig) -> bool {
    rig.world.lock().unwrap().inputs.contains_key(&rig.profile.alerts_tap_uid)
}
