//! The device worker: the only thread that calls the platform's device and tap functions. Opening
//! and closing devices, creating taps and reading device lists can block inside the system's audio
//! service for a long time, so the control thread only sends this thread the topology it wants and
//! reads back what happened (ADR-0002, ADR-0003).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use audio::bridge::{BridgeConfig, BridgeStats, Endpoint as BridgeEndpoint, bridge};
use audio::engine::{Command as EngineCommand, EngineHandle, Shared, engine};
use audio::shm::{RING_ALERTS, RING_SYSTEM, ShmReader, SharedInput};
use branding::PRODUCT_NAME;
use model::{CaptureReason, DeviceInfo as DeviceFacts};
use platform::sync::lock;
use platform::{AppTap, AudioApp, AudioDevices, AudioStream, BluetoothDevice, DeviceInfo, DeviceTiming, Direction, Notify, Subscription};

use crate::demand::{DeviceUse, Gate, Source, Wish};
use crate::device_info::InfoCache;
use crate::driver::DriverProfile;
use crate::hardware::{LevelReport, LevelSync, LevelWish, PlayingTracker};
use crate::platform::Platform;
use crate::shared_audio::SharedLink;

/// A device or tap that failed to open is tried again after this long, in case it was not ready.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// What a device with no timing is assumed to buffer, and the least the shared memory delay can be.
const DEFAULT_BUFFER_FRAMES: u32 = 512;
const MIN_SHARED_DELAY_FRAMES: u32 = 512;
/// How often the worker checks the running apps when nothing else wakes it.
pub(crate) const APPS_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Input(usize),
    Personal,
    Stream,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Spec {
    Idle,
    Device(String),
    Apps(Vec<String>),
}

#[derive(Clone, Debug)]
pub(crate) struct InputPlan {
    pub slot: usize,
    pub label: String,
    pub spec: Spec,
    /// Set on the channels that open their source on demand: the worker reads `spec` only while
    /// someone can hear the channel and it makes sound (ADR-0018, ADR-0019).
    pub gate: Option<GatePlan>,
}

#[derive(Clone, Debug)]
pub(crate) struct GatePlan {
    pub wish: Wish,
    pub source: Source,
}

#[derive(Clone, Debug)]
pub(crate) struct Topology {
    pub generation: u64,
    pub inputs: Vec<InputPlan>,
    pub personal: Spec,
    pub stream: Spec,
    /// Follow which app channels play sound, for the volume keys (ADR-0024).
    pub track_playing: bool,
}

pub(crate) enum Job {
    Apply(Topology),
    Suspend(u64),
    Level(LevelWish),
    PersonalLevel(LevelWish),
    /// A volume or mute changed on Virtual Output or the personal output device, or another app
    /// started or stopped using a virtual device: look at them.
    Wake,
    Stop,
}

pub(crate) struct AttachedReport {
    pub is_tap: bool,
    /// Absent while a tap only mutes its app and nothing is read.
    pub stats: Option<Arc<BridgeStats>>,
}

pub(crate) struct EndpointReport {
    pub label: String,
    pub attached: Option<AttachedReport>,
    pub problem: Option<String>,
}

pub(crate) struct MasterReport {
    pub shared: Arc<Shared>,
    pub sample_rate: f64,
    pub xruns: u64,
}

/// Whether a gated channel's source is open, and what wants it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CaptureReport {
    pub active: bool,
    pub reasons: Vec<CaptureReason>,
}

pub(crate) struct Report {
    pub generation: u64,
    pub master: Option<MasterReport>,
    pub master_problem: Option<String>,
    pub inputs: BTreeMap<usize, EndpointReport>,
    pub personal: EndpointReport,
    pub stream: EndpointReport,
    pub captures: BTreeMap<usize, CaptureReport>,
    pub devices: Vec<DeviceInfo>,
    pub device_facts: BTreeMap<String, DeviceFacts>,
    pub paired: Vec<BluetoothDevice>,
    pub apps: Vec<AudioApp>,
    pub icon_versions: HashMap<String, String>,
    pub driver_installed: bool,
    /// Another app has IO running on Virtual Chat: someone is in a call.
    pub chat_in_use: bool,
    /// Virtual Output's volume and mute, when the driver has them.
    pub level: Option<LevelReport>,
    /// The personal output device's volume and the uid it belongs to, when it has a volume control.
    pub personal_level: Option<(String, LevelReport)>,
    /// Engine slots of the app channels playing sound, with the order they started in.
    pub playing: Vec<(usize, u64)>,
}

#[derive(Clone, Default)]
pub(crate) struct Busy(Arc<Mutex<Option<(String, Instant)>>>);

pub(crate) struct BusyGuard(Busy);

impl Busy {
    fn enter(&self, what: String) -> BusyGuard {
        *lock(&self.0) = Some((what, Instant::now()));
        BusyGuard(self.clone())
    }

    pub fn stuck(&self, limit: Duration) -> Option<(String, Duration)> {
        let current = lock(&self.0);
        let (what, since) = current.as_ref()?;
        let elapsed = since.elapsed();
        (elapsed > limit).then(|| (what.clone(), elapsed))
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        *lock(&(self.0).0) = None;
    }
}

pub(crate) struct WorkerLink {
    pub jobs: Option<Sender<Job>>,
    pub reports: Receiver<Report>,
    pub busy: Busy,
    thread: Option<JoinHandle<()>>,
}

impl WorkerLink {
    /// `name_file` keeps the name of the last shared memory object between runs, when there is one.
    pub fn spawn(platform: Platform, profile: DriverProfile, hold: Duration, name_file: Option<PathBuf>) -> io::Result<WorkerLink> {
        let (jobs_tx, jobs_rx) = mpsc::channel::<Job>();
        let (reports_tx, reports_rx) = mpsc::channel::<Report>();
        let busy = Busy::default();
        let wake_jobs = jobs_tx.clone();
        let wake: Notify = Arc::new(move || {
            let _ = wake_jobs.send(Job::Wake);
        });
        let mut reconciler = Reconciler::new(platform, profile, busy.clone(), hold).with_wake(wake);
        if let Some(path) = name_file {
            reconciler = reconciler.with_shared_name_file(path);
        }
        let thread = thread::Builder::new()
            .name("device-worker".to_string())
            .spawn(move || reconciler.run(jobs_rx, reports_tx))?;
        Ok(WorkerLink { jobs: Some(jobs_tx), reports: reports_rx, busy, thread: Some(thread) })
    }

    pub fn send(&self, job: Job) -> bool {
        self.jobs.as_ref().is_some_and(|jobs| jobs.send(job).is_ok())
    }

    /// Stops the worker and waits a little for it to close its devices. A worker stuck in a
    /// system call is left behind.
    pub fn shutdown(&mut self, wait: Duration) {
        // The volume listener holds a sender too, so hanging up alone would not end the worker.
        if let Some(jobs) = self.jobs.take() {
            let _ = jobs.send(Job::Stop);
        }
        let Some(thread) = self.thread.take() else { return };
        let deadline = Instant::now() + wait;
        while !thread.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            tracing::warn!("device worker is stuck, leaving it behind");
        }
    }
}

/// The listener that wakes the worker when another app starts or stops using a virtual device.
/// It belongs to the IDs the devices have when it is made, and coreaudiod gives the driver's
/// devices new ones when it restarts, so it is made again when an ID changes. Without that the
/// sources only open at the next poll, which a short sound such as an alert never lasts for.
#[derive(Default)]
struct RunningWatch {
    ids: Option<Vec<Option<u64>>>,
    subscription: Option<Box<dyn Subscription>>,
}

impl RunningWatch {
    fn sync(&mut self, devices: &dyn AudioDevices, uids: &[String], wake: &Notify) {
        let ids: Vec<Option<u64>> = uids.iter().map(|uid| devices.device_id(uid)).collect();
        if self.ids.as_ref() == Some(&ids) {
            return;
        }
        self.subscription = None;
        self.subscription = match devices.watch_running(uids, Arc::clone(wake)) {
            Ok(subscription) => Some(subscription),
            Err(error) => {
                tracing::warn!(%error, "cannot watch the virtual devices");
                None
            }
        };
        self.ids = Some(ids);
    }
}

struct Capture {
    stats: Arc<BridgeStats>,
    _stream: Box<dyn AudioStream>,
}

/// Field order is drop order: stop reading before letting go of the tap.
struct Attached {
    key: Key,
    capture: Option<Capture>,
    /// Set for apps. The tap mutes the app while it exists; `capture` reads it.
    tap: Option<Box<dyn AppTap>>,
}

impl Attached {
    fn is_shared(&self) -> bool {
        matches!(self.key, Key::Shared(..))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Device(u64),
    Processes(Vec<u32>),
    /// The shared memory object with this epoch, read this many frames behind the engine. A new
    /// delay (a buffer size changed) binds the input again.
    Shared(u64, u32),
}

struct Endpoint {
    target: Target,
    label: String,
    spec: Spec,
    attached: Option<Attached>,
    failed: Option<(Key, Instant)>,
    capture_failed: Option<Instant>,
    problem: Option<String>,
}

impl Endpoint {
    fn new(target: Target, label: &str) -> Endpoint {
        Endpoint {
            target,
            label: label.to_string(),
            spec: Spec::Idle,
            attached: None,
            failed: None,
            capture_failed: None,
            problem: None,
        }
    }

    fn capturing(&self) -> bool {
        self.attached.as_ref().is_some_and(|a| a.capture.is_some())
    }

    fn reads_shared(&self) -> bool {
        self.attached.as_ref().is_some_and(Attached::is_shared)
    }

    fn describe(&self) -> String {
        match &self.spec {
            Spec::Idle => self.label.clone(),
            Spec::Device(uid) => format!("{} (device {uid})", self.label),
            Spec::Apps(bundle_ids) => format!("{} (app {})", self.label, bundle_ids.join(", ")),
        }
    }

    fn report(&self) -> EndpointReport {
        EndpointReport {
            label: self.label.clone(),
            attached: self.attached.as_ref().map(|a| AttachedReport {
                is_tap: a.tap.is_some(),
                stats: a.capture.as_ref().map(|c| Arc::clone(&c.stats)),
            }),
            problem: self.problem.clone(),
        }
    }
}

struct Master {
    device_id: u64,
    timing: DeviceTiming,
    handle: EngineHandle,
    stream: Box<dyn AudioStream>,
}

fn direction_of(target: Target) -> Direction {
    match target {
        Target::Input(_) => Direction::Input,
        Target::Personal | Target::Stream => Direction::Output,
    }
}

fn detach_command(target: Target, attached: &Attached) -> EngineCommand {
    match target {
        Target::Input(slot) if attached.is_shared() => EngineCommand::SetShared(slot, None),
        Target::Input(slot) => EngineCommand::SetInput(slot, None),
        Target::Personal => EngineCommand::SetPersonal(None),
        Target::Stream => EngineCommand::SetStream(None),
    }
}

fn missing_device_problem(endpoint: &Endpoint) -> Option<String> {
    matches!(endpoint.spec, Spec::Device(_)).then(|| format!("{} device not found", endpoint.label))
}

struct Context<'a> {
    platform: &'a Platform,
    master: DeviceTiming,
    busy: &'a Busy,
}

impl Context<'_> {
    fn key_of(&self, endpoint: &Endpoint) -> Option<Key> {
        let _guard = self.busy.enter(format!("looking up {}", endpoint.describe()));
        match &endpoint.spec {
            Spec::Idle => None,
            Spec::Device(uid) => self
                .platform
                .devices
                .timing(uid, direction_of(endpoint.target))
                .map(|t| Key::Device(t.device_id)),
            Spec::Apps(bundle_ids) => {
                let pids = self.platform.apps.processes_of(bundle_ids);
                (!pids.is_empty()).then_some(Key::Processes(pids))
            }
        }
    }

    fn bridge_config(&self, device: DeviceTiming, produces: bool) -> BridgeConfig {
        BridgeConfig::between(
            self.master.sample_rate,
            self.master.buffer_frames,
            BridgeEndpoint {
                sample_rate: device.sample_rate,
                buffer_frames: device.buffer_frames,
                same_clock: self.master.same_clock(&device),
                produces,
            },
        )
    }

    /// Opens the stream for the endpoint's spec and hands its bridge end to the engine. An app
    /// only gets its tap here; `open_capture` reads it.
    fn attach(&self, handle: &mut EngineHandle, endpoint: &Endpoint, key: Key) -> Result<Attached, String> {
        let queue_full = || "engine command queue is full".to_string();
        let verb = if matches!(endpoint.spec, Spec::Apps(_)) { "creating the tap for" } else { "opening" };
        let _guard = self.busy.enter(format!("{verb} {}", endpoint.describe()));
        match (&endpoint.spec, endpoint.target) {
            (Spec::Device(uid), Target::Input(slot)) => {
                let timing = self.platform.devices.timing(uid, Direction::Input).ok_or("device not found")?;
                if timing.channels == 0 {
                    return Err("device has no input stream".to_string());
                }
                let (mut producer, consumer, stats) =
                    bridge(&self.bridge_config(timing, true)).map_err(|e| e.to_string())?;
                let stream = self
                    .platform
                    .devices
                    .open_input(uid, Box::new(move |samples| producer.push(samples)))
                    .map_err(|e| e.to_string())?;
                handle.send(EngineCommand::SetInput(slot, Some(Box::new(consumer)))).map_err(|_| queue_full())?;
                Ok(Attached { key, capture: Some(Capture { stats, _stream: stream }), tap: None })
            }
            (Spec::Device(uid), Target::Personal | Target::Stream) => {
                let timing = self.platform.devices.timing(uid, Direction::Output).ok_or("device not found")?;
                if timing.channels == 0 {
                    return Err("device has no output stream".to_string());
                }
                let (producer, mut consumer, stats) =
                    bridge(&self.bridge_config(timing, false)).map_err(|e| e.to_string())?;
                let stream = self
                    .platform
                    .devices
                    .open_output(uid, Box::new(move |samples| consumer.read(samples)))
                    .map_err(|e| e.to_string())?;
                let command = if endpoint.target == Target::Personal {
                    EngineCommand::SetPersonal(Some(Box::new(producer)))
                } else {
                    EngineCommand::SetStream(Some(Box::new(producer)))
                };
                handle.send(command).map_err(|_| queue_full())?;
                Ok(Attached { key, capture: Some(Capture { stats, _stream: stream }), tap: None })
            }
            (Spec::Apps(bundle_ids), Target::Input(_)) => {
                let tap = self.platform.apps.start_tap(bundle_ids).map_err(|e| e.to_string())?;
                let key = Key::Processes(tap.processes().to_vec());
                Ok(Attached { key, capture: None, tap: Some(tap) })
            }
            _ => Err("unsupported endpoint".to_string()),
        }
    }

    /// Hands the engine a ring of the driver's shared memory in place of a bridge, read `delay`
    /// frames behind its own clock.
    fn attach_shared(
        &self,
        handle: &mut EngineHandle,
        endpoint: &Endpoint,
        reader: &Arc<ShmReader>,
        ring: usize,
        epoch: u64,
        delay: u32,
    ) -> Result<Attached, String> {
        let Target::Input(slot) = endpoint.target else { return Err("unsupported endpoint".to_string()) };
        let input = SharedInput::new(Arc::clone(reader), ring, delay);
        handle
            .send(EngineCommand::SetShared(slot, Some(Box::new(input))))
            .map_err(|_| "engine command queue is full".to_string())?;
        Ok(Attached { key: Key::Shared(epoch, delay), capture: None, tap: None })
    }

    fn open_capture(&self, handle: &mut EngineHandle, endpoint: &Endpoint, tap: &dyn AppTap) -> Result<Capture, String> {
        let Target::Input(slot) = endpoint.target else { return Err("unsupported endpoint".to_string()) };
        let _guard = self.busy.enter(format!("reading the tap of {}", endpoint.describe()));
        let mut built = None;
        let stream = tap
            .capture(&mut |timing| {
                let (mut producer, consumer, stats) = bridge(&self.bridge_config(timing, true))
                    .map_err(|e| platform::PlatformError::Failed(e.to_string()))?;
                built = Some((consumer, stats));
                Ok(Box::new(move |samples: &[f32]| producer.push(samples)))
            })
            .map_err(|e| e.to_string())?;
        let (consumer, stats) = built.ok_or("tap callback was not requested")?;
        handle
            .send(EngineCommand::SetInput(slot, Some(Box::new(consumer))))
            .map_err(|_| "engine command queue is full".to_string())?;
        Ok(Capture { stats, _stream: Box::new(TapAsStream(stream)) })
    }
}

struct TapAsStream(Box<dyn platform::TapStream>);

impl AudioStream for TapAsStream {
    fn xruns(&self) -> u64 {
        self.0.xruns()
    }
}

/// Brings one endpoint to `spec`: nothing to do when it already matches, otherwise the old
/// bridge is detached first and a new one built for the device or processes present now. An
/// app's tap exists whenever its processes do (it keeps the app silent outside the app) and is
/// read only while `capture` is true.
fn sync(context: &Context<'_>, handle: &mut EngineHandle, endpoint: &mut Endpoint, spec: Spec, capture: bool) {
    endpoint.spec = spec;
    let wanted = context.key_of(endpoint);
    if endpoint.attached.as_ref().map(|a| &a.key) == wanted.as_ref() {
        if wanted.is_none() {
            endpoint.problem = missing_device_problem(endpoint);
        } else {
            sync_capture(context, handle, endpoint, capture);
        }
        return;
    }
    if let (Some(key), Some((failed, at))) = (&wanted, &endpoint.failed) {
        if key == failed && at.elapsed() < RETRY_AFTER {
            return;
        }
    }
    if let Some(old) = endpoint.attached.take() {
        // If the queue is full the engine keeps a bridge that now only underruns into silence.
        let _ = handle.send(detach_command(endpoint.target, &old));
        {
            let _guard = context.busy.enter(format!("closing {}", endpoint.describe()));
            drop(old);
        }
        tracing::info!(endpoint = %endpoint.label, "detached");
    }
    endpoint.failed = None;
    endpoint.capture_failed = None;
    endpoint.problem = None;
    let Some(key) = wanted else {
        endpoint.problem = missing_device_problem(endpoint);
        return;
    };
    match context.attach(handle, endpoint, key.clone()) {
        Ok(attached) => {
            tracing::info!(endpoint = %endpoint.label, "attached");
            endpoint.attached = Some(attached);
            sync_capture(context, handle, endpoint, capture);
        }
        Err(error) => {
            tracing::warn!(endpoint = %endpoint.label, %error, "cannot attach");
            endpoint.problem = Some(format!("{}: {error}", endpoint.label));
            endpoint.failed = Some((key, Instant::now()));
        }
    }
}

/// Brings an endpoint that carries System or Alerts to the shared memory ring of the driver.
/// Nothing is opened, so it reads all the time and the system shows no input in use.
fn sync_shared(
    context: &Context<'_>,
    handle: &mut EngineHandle,
    endpoint: &mut Endpoint,
    spec: Spec,
    reader: &Arc<ShmReader>,
    ring: usize,
    epoch: u64,
    delay: u32,
) {
    endpoint.spec = spec;
    if endpoint.attached.as_ref().map(|a| &a.key) == Some(&Key::Shared(epoch, delay)) {
        return;
    }
    if let Some(old) = endpoint.attached.take() {
        let _ = handle.send(detach_command(endpoint.target, &old));
        let _guard = context.busy.enter(format!("closing {}", endpoint.describe()));
        drop(old);
        tracing::info!(endpoint = %endpoint.label, "detached");
    }
    endpoint.failed = None;
    endpoint.capture_failed = None;
    endpoint.problem = None;
    let _guard = context.busy.enter(format!("reading {} from shared memory", endpoint.describe()));
    match context.attach_shared(handle, endpoint, reader, ring, epoch, delay) {
        Ok(attached) => {
            tracing::info!(endpoint = %endpoint.label, "attached to shared memory");
            endpoint.attached = Some(attached);
        }
        Err(error) => {
            tracing::warn!(endpoint = %endpoint.label, %error, "cannot attach to shared memory");
            endpoint.problem = Some(format!("{}: {error}", endpoint.label));
        }
    }
}

/// How far behind its own clock the engine reads a ring: one buffer of the master device plus one
/// of the device that writes the ring (or of the tap, which is the same size by default),
/// whichever is bigger. The driver delivers a block about one buffer after the clock reaches it,
/// so this is read again whenever a buffer size changes.
fn shared_delay(devices: &dyn AudioDevices, feed_uid: &str, source_uid: &str, tap_uid: &str) -> u32 {
    let frames = |uid: &str, direction| devices.timing(uid, direction).map_or(DEFAULT_BUFFER_FRAMES, |t| t.buffer_frames);
    let writer = frames(source_uid, Direction::Output).max(frames(tap_uid, Direction::Input));
    (frames(feed_uid, Direction::Output) + writer).max(MIN_SHARED_DELAY_FRAMES)
}

fn shared_ring(source: &Source) -> Option<usize> {
    match source {
        Source::VirtualOutput => Some(RING_SYSTEM),
        Source::VirtualAlerts => Some(RING_ALERTS),
        _ => None,
    }
}

fn sync_capture(context: &Context<'_>, handle: &mut EngineHandle, endpoint: &mut Endpoint, capture: bool) {
    let Some(mut attached) = endpoint.attached.take() else { return };
    if let Some(tap) = attached.tap.as_deref() {
        match (attached.capture.is_some(), capture) {
            (false, true) if endpoint.capture_failed.is_none_or(|at| at.elapsed() >= RETRY_AFTER) => {
                match context.open_capture(handle, endpoint, tap) {
                    Ok(opened) => {
                        tracing::info!(endpoint = %endpoint.label, "reading");
                        attached.capture = Some(opened);
                        endpoint.capture_failed = None;
                        endpoint.problem = None;
                    }
                    Err(error) => {
                        tracing::warn!(endpoint = %endpoint.label, %error, "cannot read the tap");
                        endpoint.problem = Some(format!("{}: {error}", endpoint.label));
                        endpoint.capture_failed = Some(Instant::now());
                    }
                }
            }
            (true, false) => {
                let _ = handle.send(detach_command(endpoint.target, &attached));
                if let Some(old) = attached.capture.take() {
                    let _guard = context.busy.enter(format!("closing {}", endpoint.describe()));
                    drop(old);
                }
                tracing::info!(endpoint = %endpoint.label, "stopped reading");
                endpoint.capture_failed = None;
                endpoint.problem = None;
            }
            _ => {}
        }
    }
    endpoint.attached = Some(attached);
}

pub(crate) struct Reconciler {
    platform: Platform,
    profile: DriverProfile,
    busy: Busy,
    generation: u64,
    master: Option<Master>,
    master_problem: Option<String>,
    inputs: BTreeMap<usize, Endpoint>,
    personal: Endpoint,
    stream: Endpoint,
    gates: BTreeMap<usize, Gate>,
    hold: Duration,
    /// The newest topology, applied again when a channel's need changes without a new one.
    topology: Option<Topology>,
    apps: Vec<AudioApp>,
    listed: Vec<DeviceInfo>,
    facts: InfoCache,
    /// Icon version by bundle ID and pid, read once when an app first shows up. A relaunch has a
    /// new pid, so an update picked up by a restart is read again.
    icon_versions: HashMap<(String, u32), Option<String>>,
    level: LevelSync,
    level_wish: Option<LevelWish>,
    personal_level: LevelSync,
    personal_level_wish: Option<LevelWish>,
    /// The uid `personal_level` follows, which is the personal output of the newest topology.
    personal_level_uid: Option<String>,
    wake: Option<Notify>,
    playing: PlayingTracker,
    /// The system sounds device before the app took it over, put back when the worker stops.
    system_sounds_before: Option<String>,
    /// When setting the system sounds device last failed, so a restarting audio service is not asked again at once.
    system_sounds_failed: Option<Instant>,
    running: RunningWatch,
    /// Where System and Alerts come from: the driver's shared memory or its tap devices (ADR-0029).
    shared: SharedLink,
}

impl Reconciler {
    pub(crate) fn new(platform: Platform, profile: DriverProfile, busy: Busy, hold: Duration) -> Reconciler {
        Reconciler {
            platform,
            profile,
            busy,
            generation: 0,
            master: None,
            master_problem: None,
            inputs: BTreeMap::new(),
            personal: Endpoint::new(Target::Personal, "personal output"),
            stream: Endpoint::new(Target::Stream, "stream feed"),
            gates: BTreeMap::new(),
            hold,
            topology: None,
            apps: Vec::new(),
            listed: Vec::new(),
            facts: InfoCache::default(),
            icon_versions: HashMap::new(),
            level: LevelSync::default(),
            level_wish: None,
            personal_level: LevelSync::volume_only(),
            personal_level_wish: None,
            personal_level_uid: None,
            wake: None,
            playing: PlayingTracker::default(),
            system_sounds_before: None,
            system_sounds_failed: None,
            running: RunningWatch::default(),
            shared: SharedLink::new(),
        }
    }

    /// Keeps the name of the last shared memory object in this file, so the next run can have the
    /// driver remove it if a crash left it behind.
    pub(crate) fn with_shared_name_file(mut self, path: PathBuf) -> Reconciler {
        self.shared = self.shared.with_name_file(path);
        self
    }

    pub(crate) fn with_wake(mut self, wake: Notify) -> Reconciler {
        self.wake = Some(wake);
        self
    }

    /// Handles jobs until the control side hangs up. Jobs that queued up while a slow call was
    /// running are folded into the newest topology.
    fn run(mut self, jobs: Receiver<Job>, reports: Sender<Report>) {
        loop {
            let first = match jobs.recv_timeout(self.next_wake(Instant::now())) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    let gates_changed = self.gates_changed(Instant::now());
                    let (apps_changed, facts_changed) = (self.apps_changed(), self.facts_changed());
                    let (level_changed, playing_changed) = (self.level_changed(), self.update_playing());
                    let changed = apps_changed || gates_changed || facts_changed || level_changed || playing_changed;
                    if changed && reports.send(self.report()).is_err() {
                        break;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let mut suspend = false;
            let mut level = false;
            let mut look = false;
            let mut latest: Option<Topology> = None;
            for job in std::iter::once(first).chain(jobs.try_iter()) {
                match job {
                    Job::Stop => {
                        self.restore_system_sounds();
                        return;
                    }
                    Job::Wake => {
                        level = true;
                        look = true;
                    }
                    Job::Level(wish) => {
                        self.level_wish = Some(wish);
                        level = true;
                    }
                    Job::PersonalLevel(wish) => {
                        self.personal_level_wish = Some(wish);
                        level = true;
                    }
                    Job::Suspend(generation) => {
                        suspend = true;
                        latest = None;
                        self.generation = generation;
                    }
                    Job::Apply(topology) => {
                        self.generation = topology.generation;
                        latest = Some(topology);
                    }
                }
            }
            if suspend {
                self.suspend();
            }
            if let Some(topology) = latest {
                self.apply(&topology);
            } else {
                if level {
                    self.sync_level();
                }
                if look {
                    self.gates_changed(Instant::now());
                }
            }
            if reports.send(self.report()).is_err() {
                break;
            }
        }
    }

    fn ensure_master(&mut self) {
        let timing = {
            let _guard = self.busy.enter("looking up the mic feed".to_string());
            self.platform.devices.timing(&self.profile.mic_feed_uid, Direction::Output).filter(|t| t.channels > 0)
        };
        match (&self.master, timing) {
            (Some(master), Some(t)) if master.device_id == t.device_id => return,
            (Some(_), Some(_)) => tracing::warn!("mic feed device was replaced, restarting the engine"),
            (Some(_), None) => tracing::warn!("mic feed device is gone, engine stopped"),
            (None, _) => {}
        }
        {
            let _guard = self.busy.enter("closing the mic feed and every bridge".to_string());
            self.master = None;
            self.inputs.clear();
            self.personal.attached = None;
            self.stream.attached = None;
            self.personal.failed = None;
            self.stream.failed = None;
        }

        let Some(timing) = timing else {
            self.master_problem = Some(format!("{PRODUCT_NAME} audio driver is not installed"));
            return;
        };
        let (mut engine, handle) = engine();
        let result = {
            let _guard = self.busy.enter("opening the mic feed".to_string());
            self.platform
                .devices
                .open_clocked_output(&self.profile.mic_feed_uid, Box::new(move |time, out| engine.process_at(time, out)))
        };
        match result {
            Ok(stream) => {
                tracing::info!(rate = timing.sample_rate, buffer = timing.buffer_frames, "engine started on the mic feed");
                self.master = Some(Master { device_id: timing.device_id, timing, handle, stream });
                self.master_problem = None;
            }
            Err(error) => {
                tracing::error!(%error, "cannot open the mic feed");
                self.master_problem = Some(format!("cannot open the mic feed: {error}"));
            }
        }
    }

    pub(crate) fn next_wake(&self, now: Instant) -> Duration {
        let hold_ends = self
            .gates
            .values()
            .filter_map(Gate::closes_at)
            .min()
            .map(|at| at.saturating_duration_since(now));
        hold_ends.map_or(APPS_EVERY, |left| left.min(APPS_EVERY))
    }

    fn follow_routed_apps(&self, topology: &Topology) {
        let mut bundle_ids: Vec<String> = topology
            .inputs
            .iter()
            .filter_map(|plan| match &plan.spec {
                Spec::Apps(ids) => Some(ids.iter().cloned()),
                _ => None,
            })
            .flatten()
            .collect();
        bundle_ids.sort();
        bundle_ids.dedup();
        let _guard = self.busy.enter("following the routed apps".to_string());
        self.platform.apps.follow_apps(&bundle_ids);
    }

    /// Sets the shared memory link up, or tears it down, when the driver or its devices changed.
    /// True when the objects the engine reads changed.
    fn sync_shared_link(&mut self, now: Instant) -> bool {
        let _guard = self.busy.enter("setting up shared audio with the driver".to_string());
        let uids = [self.profile.output_uid.clone(), self.profile.mic_feed_uid.clone()];
        let sources = [self.profile.output_uid.clone(), self.profile.alerts_uid.clone()];
        self.shared.sync(&*self.platform.devices, &uids, &sources, now)
    }

    /// Looks at every gate again and returns what each says. The virtual devices are read at
    /// most once, and only when a send could make them matter.
    fn update_gates(&mut self, now: Instant) -> BTreeMap<usize, bool> {
        if let Some(wake) = &self.wake {
            let _guard = self.busy.enter("listening to the virtual devices".to_string());
            self.running.sync(&*self.platform.devices, &self.profile.watched_devices(), wake);
        }
        let (platform, profile, busy) = (&self.platform, &self.profile, &self.busy);
        let mut using: Option<DeviceUse> = None;
        self.gates
            .iter_mut()
            .map(|(slot, gate)| {
                let open = gate.update(
                    now,
                    |source| {
                        let _guard = busy.enter("checking which apps play sound".to_string());
                        match source {
                            Source::Always => true,
                            Source::VirtualOutput => platform.devices.is_running_somewhere(&profile.output_uid),
                            Source::VirtualAlerts => platform.devices.is_running_somewhere(&profile.alerts_uid),
                            Source::Apps(bundle_ids) => platform.apps.is_outputting(bundle_ids),
                        }
                    },
                    || {
                        *using.get_or_insert_with(|| {
                            let _guard = busy.enter("checking which apps use the virtual devices".to_string());
                            let devices = &platform.devices;
                            DeviceUse {
                                chat: devices.is_running_somewhere(&profile.mic_uid),
                                stream: profile.stream_uid.as_deref().is_some_and(|uid| devices.is_running_somewhere(uid)),
                            }
                        })
                    },
                );
                (*slot, open)
            })
            .collect()
    }

    /// Looks at every gate's need again. When one changed, applies the newest topology so its
    /// source is connected or released. True when one did.
    pub(crate) fn gates_changed(&mut self, now: Instant) -> bool {
        let Some(topology) = self.topology.clone() else { return false };
        if self.gates.is_empty() {
            return false;
        }
        let was: Vec<_> = self.gates.iter().map(|(slot, g)| (*slot, g.is_open(), g.reasons().to_vec())).collect();
        let relinked = self.sync_shared_link(now);
        self.update_gates(now);
        let after: Vec<_> = self.gates.iter().map(|(slot, g)| (*slot, g.is_open(), g.reasons().to_vec())).collect();
        if was == after && !relinked {
            return false;
        }
        self.apply_at(&topology, now);
        true
    }

    pub(crate) fn apply(&mut self, topology: &Topology) {
        self.apply_at(topology, Instant::now());
    }

    /// `now` is the time the gates' holds are measured against.
    pub(crate) fn apply_at(&mut self, topology: &Topology, now: Instant) {
        self.topology = Some(topology.clone());
        self.ensure_master();
        self.sync_shared_link(now);
        let shared = self.shared.active().cloned();
        let hold = self.hold;
        self.gates.retain(|slot, _| topology.inputs.iter().any(|plan| plan.slot == *slot && plan.gate.is_some()));
        for plan in &topology.inputs {
            if let Some(GatePlan { wish, source }) = plan.gate.clone() {
                let gate = self.gates.entry(plan.slot).or_insert_with(|| Gate::new(hold));
                (gate.wish, gate.source) = (wish, source);
            }
        }
        self.follow_routed_apps(topology);
        let open = self.update_gates(now);
        self.update_playing();
        self.sync_level();
        self.sync_system_sounds(now);
        let Some(master) = self.master.as_mut() else { return };

        let wanted: HashSet<usize> = topology.inputs.iter().map(|plan| plan.slot).collect();
        let gone: Vec<usize> = self.inputs.keys().filter(|slot| !wanted.contains(slot)).copied().collect();
        for slot in gone {
            if let Some(endpoint) = self.inputs.remove(&slot) {
                if let Some(attached) = &endpoint.attached {
                    let _ = master.handle.send(detach_command(endpoint.target, attached));
                }
                let _guard = self.busy.enter(format!("closing {}", endpoint.describe()));
                drop(endpoint);
            }
        }

        let context = Context { platform: &self.platform, master: master.timing, busy: &self.busy };
        for plan in &topology.inputs {
            let endpoint =
                self.inputs.entry(plan.slot).or_insert_with(|| Endpoint::new(Target::Input(plan.slot), &plan.label));
            endpoint.label = plan.label.clone();
            let ring = plan.gate.as_ref().and_then(|gate| shared_ring(&gate.source));
            if let (Some(active), Some(ring)) = (&shared, ring) {
                let source = if ring == RING_ALERTS { &self.profile.alerts_uid } else { &self.profile.output_uid };
                let tap = match &plan.spec {
                    Spec::Device(uid) => uid.as_str(),
                    _ => "",
                };
                let delay = {
                    let _guard = self.busy.enter("looking up the buffer sizes".to_string());
                    shared_delay(&*self.platform.devices, &self.profile.mic_feed_uid, source, tap)
                };
                sync_shared(&context, &mut master.handle, endpoint, plan.spec.clone(), &active.reader, ring, active.epoch, delay);
                continue;
            }
            let is_open = open.get(&plan.slot).copied().unwrap_or(true);
            let spec = match &plan.spec {
                Spec::Apps(_) => plan.spec.clone(),
                _ if is_open => plan.spec.clone(),
                _ => Spec::Idle,
            };
            sync(&context, &mut master.handle, endpoint, spec, is_open);
        }
        sync(&context, &mut master.handle, &mut self.personal, topology.personal.clone(), true);
        sync(&context, &mut master.handle, &mut self.stream, topology.stream.clone(), true);
        master.handle.collect_retired();
    }

    pub(crate) fn suspend(&mut self) {
        self.topology = None;
        self.gates.clear();
        self.playing.clear();
        let Some(master) = self.master.as_mut() else { return };
        for endpoint in self.inputs.values_mut().chain([&mut self.personal, &mut self.stream]) {
            if let Some(old) = endpoint.attached.take() {
                let _ = master.handle.send(detach_command(endpoint.target, &old));
                let _guard = self.busy.enter(format!("closing {}", endpoint.describe()));
                drop(old);
            }
            endpoint.failed = None;
        }
        master.handle.collect_retired();
    }

    /// Reads Virtual Output's volume and mute and writes the wish when it is due, then does the
    /// same for the personal output device's volume.
    fn sync_level(&mut self) {
        let _guard = self.busy.enter("reading the Virtual Output volume".to_string());
        self.level.sync(&*self.platform.devices, &self.profile.output_uid, self.wake.as_ref(), self.level_wish);
        let uid = match self.topology.as_ref().map(|t| &t.personal) {
            Some(Spec::Device(uid)) => Some(uid.clone()),
            _ => None,
        };
        if uid != self.personal_level_uid {
            self.personal_level.reset();
            self.personal_level_uid = uid;
        }
        if let Some(uid) = &self.personal_level_uid {
            self.personal_level.sync(&*self.platform.devices, uid, self.wake.as_ref(), self.personal_level_wish);
        }
    }

    /// Makes Virtual Alerts the device that plays alert sounds while the driver has it, and does
    /// it again whenever something else takes the setting. The common case, nothing to change,
    /// costs two reads: every call into a restarting audio service can wait for a timeout, and
    /// the operation is reported as stuck for as long as they add up to.
    fn sync_system_sounds(&mut self, now: Instant) {
        let devices = &*self.platform.devices;
        let alerts = &self.profile.alerts_uid;
        let _guard = self.busy.enter("choosing the system sounds device".to_string());
        let current = devices.system_sounds_device();
        if current.as_deref() == Some(alerts.as_str()) {
            return;
        }
        if self.system_sounds_failed.is_some_and(|at| now.saturating_duration_since(at) < RETRY_AFTER) {
            return;
        }
        if devices.device_id(alerts).is_none() {
            return;
        }
        if self.system_sounds_before.is_none() {
            self.system_sounds_before = current;
        }
        match devices.set_system_sounds_device(alerts) {
            Ok(()) => self.system_sounds_failed = None,
            Err(error) => {
                tracing::warn!(%error, "cannot make Virtual Alerts the system sounds device");
                self.system_sounds_failed = Some(now);
            }
        }
    }

    /// Gives the alert sounds back to the device that had them, so they are not lost with the app closed.
    pub(crate) fn restore_system_sounds(&mut self) {
        let Some(before) = self.system_sounds_before.take() else { return };
        let devices = &*self.platform.devices;
        if devices.system_sounds_device().as_deref() == Some(self.profile.alerts_uid.as_str()) {
            let _ = devices.set_system_sounds_device(&before);
        }
    }

    fn level_changed(&mut self) -> bool {
        let before = (self.level.report(), self.personal_level.report());
        self.sync_level();
        (self.level.report(), self.personal_level.report()) != before
    }

    fn update_playing(&mut self) -> bool {
        let Some(topology) = self.topology.as_ref().filter(|t| t.track_playing) else { return self.playing.clear() };
        let apps: Vec<(usize, &[String])> = topology
            .inputs
            .iter()
            .filter_map(|plan| match &plan.spec {
                Spec::Apps(ids) if !ids.is_empty() => Some((plan.slot, ids.as_slice())),
                _ => None,
            })
            .collect();
        let (platform, busy) = (&self.platform, &self.busy);
        self.playing.update(&apps, |bundle_ids| {
            let _guard = busy.enter("checking which apps play sound".to_string());
            platform.apps.is_outputting(bundle_ids)
        })
    }

    fn apps_changed(&self) -> bool {
        let _guard = self.busy.enter("reading the app list".to_string());
        self.platform.apps.running_apps() != self.apps
    }

    /// Reads the device facts that are due (or the Bluetooth report that arrived), which is cheap
    /// when nothing is. True when they changed.
    fn facts_changed(&mut self) -> bool {
        let _guard = self.busy.enter("reading the device details".to_string());
        self.facts.update(&*self.platform.devices, &*self.platform.bluetooth, &self.listed, Instant::now())
    }

    fn report(&mut self) -> Report {
        let _guard = self.busy.enter("reading the device list".to_string());
        let devices = self.platform.devices.list();
        self.listed.clone_from(&devices);
        self.facts_changed();
        let apps = self.platform.apps.running_apps();
        self.apps.clone_from(&apps);
        let icon_versions = self.icon_versions_of(&apps);
        let found = &self.platform.devices;
        let driver_installed = found.timing(&self.profile.mic_feed_uid, Direction::Output).is_some()
            && found.timing(&self.profile.output_tap_uid, Direction::Input).is_some()
            && self.profile.stream_feed_uid.as_deref().is_none_or(|uid| found.timing(uid, Direction::Output).is_some());
        Report {
            generation: self.generation,
            master: self.master.as_ref().map(|m| MasterReport {
                shared: Arc::clone(m.handle.shared()),
                sample_rate: m.timing.sample_rate,
                xruns: m.stream.xruns(),
            }),
            master_problem: self.master_problem.clone(),
            inputs: self.inputs.iter().map(|(slot, endpoint)| (*slot, endpoint.report())).collect(),
            personal: self.personal.report(),
            stream: self.stream.report(),
            captures: self
                .gates
                .iter()
                .map(|(slot, gate)| {
                    let endpoint = self.inputs.get(slot);
                    // Shared memory has nothing to open, so the channel is live while its source is.
                    let active = endpoint.is_some_and(Endpoint::reads_shared) && gate.is_open()
                        || endpoint.is_some_and(Endpoint::capturing);
                    (*slot, CaptureReport { active, reasons: gate.reasons().to_vec() })
                })
                .collect(),
            devices,
            device_facts: self.facts.info().clone(),
            paired: self.facts.paired().to_vec(),
            apps,
            icon_versions,
            driver_installed,
            chat_in_use: found.is_running_somewhere(&self.profile.mic_uid),
            level: self.level.report(),
            personal_level: self.personal_level_uid.clone().zip(self.personal_level.report()),
            playing: self.playing.playing(),
        }
    }

    fn icon_versions_of(&mut self, apps: &[AudioApp]) -> HashMap<String, String> {
        self.icon_versions.retain(|(bundle_id, pid), _| apps.iter().any(|a| a.pid == *pid && a.bundle_id == *bundle_id));
        let icons = &self.platform.icons;
        for app in apps {
            self.icon_versions
                .entry((app.bundle_id.clone(), app.pid))
                .or_insert_with(|| icons.version(&app.bundle_id));
        }
        apps.iter()
            .filter_map(|a| Some((a.bundle_id.clone(), self.icon_versions.get(&(a.bundle_id.clone(), a.pid))?.clone()?)))
            .collect()
    }
}
