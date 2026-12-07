//! The video side of the core as the control thread sees it. Like the audio runtime, it never
//! calls the platform: capture, device lists, image decoding and the engine's start and stop
//! all happen on the video worker (ADR-0014). The control thread tells the worker which scene
//! should show and reads back what the worker found.

pub mod images;
mod preview;
mod video_plan;
mod video_platform;

use std::any::Any;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use control::demand::{Hold, VIDEO_HOLD};
use control::{Context, Descriptor, Feature, ImageUpload, Message, Request, STARTUP_WAIT};
use model::{
    Command, DisplayInfo, Permission, Permissions, PermissionKind, SourceRuntime, SourceStatus, State, VideoCommand, VideoDevice,
    VideoReason, VideoRuntime as VideoFields, WindowInfo,
};
use platform::sync::lock;
use tokio::sync::oneshot;
use platform::video::{OutputWindow, Permission as PlatformPermission, VideoCapture};
use video::{
    Canvas, EngineConfig, Gpu, Platform as EnginePlatform, RenderPlan, SourceFailure, SourceId, SourceInfo, SourceSpec,
    SourceStatus as EngineStatus, VideoEngine,
};

pub use crate::preview::Preview;
pub use crate::video_platform::VideoPlatform;
use crate::video_plan::{Desired, SourceDef, desired};

pub const ID: &str = "builtin.video";

/// A scene switch waits this long for the next scene's sources to deliver a first frame.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(1);
/// How often the worker looks at the sources and for new work.
const POLL: Duration = Duration::from_millis(250);
/// Cameras, displays, windows and permissions are read this often.
const LISTS_EVERY: Duration = Duration::from_secs(3);
/// A source that failed to start is tried again after this long.
const RETRY_AFTER: Duration = Duration::from_secs(5);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// What the worker needs from the engine. The real one is `VideoEngine`; tests use a fake.
pub trait Backend: Send + 'static {
    fn define_source(&self, id: &str, spec: SourceSpec);
    fn prepare(&self, plan: &RenderPlan, timeout: Duration) -> Vec<SourceFailure>;
    fn set_plan(&self, plan: RenderPlan) -> Vec<SourceFailure>;
    fn source_info(&self, id: &str) -> SourceInfo;
    fn set_paused(&self, paused: bool);
}

impl Backend for Arc<VideoEngine> {
    fn define_source(&self, id: &str, spec: SourceSpec) {
        VideoEngine::define_source(self, id, spec);
    }

    fn prepare(&self, plan: &RenderPlan, timeout: Duration) -> Vec<SourceFailure> {
        VideoEngine::prepare_within(self, plan, timeout)
    }

    fn set_plan(&self, plan: RenderPlan) -> Vec<SourceFailure> {
        VideoEngine::set_plan(self, plan)
    }

    fn source_info(&self, id: &str) -> SourceInfo {
        VideoEngine::source_info(self, id)
    }

    fn set_paused(&self, paused: bool) {
        VideoEngine::set_paused(self, paused);
    }
}

struct Pipeline<B> {
    backend: B,
    images_dir: PathBuf,
    defined: HashMap<SourceId, SourceDef>,
    /// Sources that could not even be defined, such as an image whose file is gone.
    problems: HashMap<SourceId, String>,
    applied: Option<Desired>,
    last_attempt: Instant,
    idle: bool,
}

impl<B: Backend> Pipeline<B> {
    fn new(backend: B, images_dir: PathBuf) -> Self {
        Pipeline { backend, images_dir, defined: HashMap::new(), problems: HashMap::new(), applied: None, last_attempt: Instant::now(), idle: false }
    }

    fn spec(&mut self, id: &str, def: &SourceDef) -> SourceSpec {
        const NOTHING: SourceSpec = SourceSpec::Color { rgba: [0, 0, 0, 0] };
        match def {
            SourceDef::Camera { uid } => SourceSpec::Camera { uid: uid.clone() },
            SourceDef::Display { id } => SourceSpec::Display { id: *id },
            SourceDef::Window { target } => SourceSpec::Window { target: target.clone() },
            SourceDef::Color { rgba } => SourceSpec::Color { rgba: *rgba },
            SourceDef::Image { image: None } => NOTHING,
            SourceDef::Image { image: Some(image) } => match images::load(&self.images_dir, image) {
                Some(bytes) => SourceSpec::Image { data: bytes.into() },
                None => {
                    self.problems.insert(id.to_string(), "image file not found".to_string());
                    NOTHING
                }
            },
        }
    }

    /// Starts what the scene needs and waits briefly for its first frames, then cuts to it.
    /// The previous scene keeps showing while the next one warms up.
    fn apply(&mut self, desired: Desired) {
        if self.idle {
            self.backend.set_paused(false);
            self.idle = false;
        }
        for (id, def) in &desired.defs {
            if self.defined.get(id) != Some(def) {
                self.problems.remove(id);
                let spec = self.spec(id, def);
                self.backend.define_source(id, spec);
                self.defined.insert(id.clone(), def.clone());
            }
        }
        self.attempt(&desired.plan);
        self.applied = Some(desired);
    }

    /// Stops every capture and the compositor, so the camera light and the screen recording
    /// indicator go off. `apply` starts them again.
    fn stop(&mut self, canvas: Canvas) {
        if self.idle {
            return;
        }
        self.idle = true;
        self.applied = None;
        self.backend.set_plan(RenderPlan { canvas, layers: Vec::new() });
        self.backend.set_paused(true);
    }

    fn attempt(&mut self, plan: &RenderPlan) {
        self.last_attempt = Instant::now();
        let late = self.backend.prepare(plan, FIRST_FRAME_WAIT);
        for failure in late {
            tracing::debug!(source = %failure.source, "{}", failure.message);
        }
        for failure in self.backend.set_plan(plan.clone()) {
            tracing::debug!(source = %failure.source, "source failed: {}", failure.message);
        }
    }

    fn poll(&self) -> HashMap<SourceId, SourceRuntime> {
        let Some(applied) = &self.applied else { return HashMap::new() };
        applied
            .plan
            .sources()
            .into_iter()
            .map(|id| {
                let runtime = match self.problems.get(&id) {
                    Some(message) => SourceRuntime { status: SourceStatus::Error, message: Some(message.clone()), width: None, height: None },
                    None => {
                        let info = self.backend.source_info(&id);
                        let (status, message) = match info.status {
                            EngineStatus::Idle | EngineStatus::Starting => (SourceStatus::Starting, None),
                            EngineStatus::Running => (SourceStatus::Running, None),
                            EngineStatus::Error(message) => (SourceStatus::Error, Some(message)),
                        };
                        SourceRuntime { status, message, width: info.width, height: info.height }
                    }
                };
                (id, runtime)
            })
            .collect()
    }

    /// Starts failed sources again, such as a camera that was plugged in late.
    fn retry_failed(&mut self, now: Instant, sources: &HashMap<SourceId, SourceRuntime>) {
        let failed = sources.iter().any(|(id, s)| s.status == SourceStatus::Error && !self.problems.contains_key(id));
        if !failed || now.duration_since(self.last_attempt) < RETRY_AFTER {
            return;
        }
        if let Some(plan) = self.applied.as_ref().map(|d| d.plan.clone()) {
            self.attempt(&plan);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Report {
    cameras: Vec<VideoDevice>,
    displays: Vec<DisplayInfo>,
    windows: Vec<WindowInfo>,
    permissions: Permissions,
    sources: HashMap<SourceId, SourceRuntime>,
}

#[derive(Default)]
struct Shared {
    /// Bumped on every change of the report; 0 until the first one.
    version: AtomicU64,
    report: Mutex<Report>,
}

impl Shared {
    fn publish(&self, report: Report) {
        let mut current = lock(&self.report);
        if *current != report || self.version.load(Ordering::Acquire) == 0 {
            *current = report;
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

enum Job {
    /// `run` false keeps the scene but stops everything that captures or composites.
    Show { desired: Desired, run: bool },
    Refresh,
    Shutdown,
}

fn permission(value: PlatformPermission) -> Permission {
    match value {
        PlatformPermission::Granted => Permission::Granted,
        PlatformPermission::Denied => Permission::Denied,
        PlatformPermission::NotDetermined => Permission::NotDetermined,
    }
}

struct Lists {
    cameras: Vec<VideoDevice>,
    displays: Vec<DisplayInfo>,
    windows: Vec<WindowInfo>,
    permissions: Permissions,
}

fn read_lists(capture: &dyn VideoCapture) -> Lists {
    let cameras = capture
        .cameras()
        .into_iter()
        .map(|c| VideoDevice { uid: c.uid, name: c.name, is_virtual: c.is_virtual })
        .collect();
    let displays = match capture.displays() {
        Ok(displays) => displays
            .into_iter()
            .map(|d| DisplayInfo { id: d.id, name: d.name, width: d.width, height: d.height, is_main: d.is_main })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "cannot list displays");
            Vec::new()
        }
    };
    let windows = match capture.windows() {
        Ok(windows) => windows
            .into_iter()
            .map(|w| WindowInfo {
                window_id: w.id,
                bundle_id: w.bundle_id,
                app_name: w.app_name,
                title: w.title,
                width: w.width,
                height: w.height,
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "cannot list windows");
            Vec::new()
        }
    };
    let permissions = Permissions { camera: permission(capture.camera_permission()), screen: permission(capture.screen_permission()) };
    Lists { cameras, displays, windows, permissions }
}

fn work<B: Backend>(mut pipeline: Pipeline<B>, capture: Arc<dyn VideoCapture>, shared: Arc<Shared>, jobs: Receiver<Job>) {
    let mut lists = read_lists(capture.as_ref());
    let mut next_lists = Instant::now() + LISTS_EVERY;
    let mut sources: HashMap<SourceId, SourceRuntime> = HashMap::new();
    shared.publish(Report { cameras: lists.cameras.clone(), displays: lists.displays.clone(), windows: lists.windows.clone(), permissions: lists.permissions, sources: sources.clone() });
    let mut stop = false;
    while !stop {
        let mut batch: Vec<Job> = Vec::new();
        match jobs.recv_timeout(POLL) {
            Ok(job) => batch.push(job),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => stop = true,
        }
        batch.extend(jobs.try_iter());
        let mut show: Option<(Desired, bool)> = None;
        let mut refresh = false;
        for job in batch {
            match job {
                Job::Show { desired, run } => show = Some((desired, run)),
                Job::Refresh => refresh = true,
                Job::Shutdown => stop = true,
            }
        }
        if stop {
            break;
        }
        let now = Instant::now();
        if refresh || now >= next_lists {
            lists = read_lists(capture.as_ref());
            next_lists = Instant::now() + LISTS_EVERY;
        }
        match show {
            Some((desired, true)) => pipeline.apply(desired),
            Some((desired, false)) => pipeline.stop(desired.plan.canvas),
            None => {}
        }
        sources = pipeline.poll();
        pipeline.retry_failed(Instant::now(), &sources);
        shared.publish(Report { cameras: lists.cameras.clone(), displays: lists.displays.clone(), windows: lists.windows.clone(), permissions: lists.permissions, sources: sources.clone() });
    }
}

struct WorkerLink {
    jobs: Sender<Job>,
    thread: Option<JoinHandle<()>>,
}

pub struct VideoRuntime {
    images_dir: PathBuf,
    worker: Option<WorkerLink>,
    capture: Arc<dyn VideoCapture>,
    window: Arc<dyn OutputWindow>,
    shared: Arc<Shared>,
    sent: Option<(Desired, bool)>,
    window_open: bool,
    preview_wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    hold: Hold,
    active: bool,
    reasons: Vec<VideoReason>,
    seen: u64,
    unavailable: Option<String>,
}

impl VideoRuntime {
    pub fn start<B: Backend>(
        backend: B,
        capture: Arc<dyn VideoCapture>,
        window: Arc<dyn OutputWindow>,
        images_dir: PathBuf,
        preview_wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> io::Result<VideoRuntime> {
        let shared = Arc::new(Shared::default());
        let (jobs, jobs_rx) = mpsc::channel::<Job>();
        let pipeline = Pipeline::new(backend, images_dir.clone());
        let thread = {
            let (capture, shared) = (capture.clone(), shared.clone());
            thread::Builder::new().name("video-worker".to_string()).spawn(move || work(pipeline, capture, shared, jobs_rx))?
        };
        Ok(VideoRuntime {
            images_dir,
            worker: Some(WorkerLink { jobs, thread: Some(thread) }),
            capture,
            window,
            shared,
            sent: None,
            window_open: false,
            preview_wanted,
            hold: Hold::new(VIDEO_HOLD),
            active: false,
            reasons: Vec::new(),
            seen: 0,
            unavailable: None,
        })
    }

    /// A runtime without an engine (no GPU): sources report why, the rest of the app works.
    pub fn unavailable(
        reason: String,
        capture: Arc<dyn VideoCapture>,
        window: Arc<dyn OutputWindow>,
        images_dir: PathBuf,
        preview_wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> VideoRuntime {
        VideoRuntime {
            images_dir,
            worker: None,
            capture,
            window,
            shared: Arc::new(Shared::default()),
            sent: None,
            window_open: false,
            preview_wanted,
            hold: Hold::new(VIDEO_HOLD),
            active: false,
            reasons: Vec::new(),
            seen: 0,
            unavailable: Some(reason),
        }
    }

    /// How long the pipeline keeps running after the last thing that shows it goes away.
    pub fn with_hold(mut self, span: Duration) -> VideoRuntime {
        self.hold = Hold::new(span);
        self
    }

    /// Waits until the worker has read the lists once. Used at startup; the control loop never waits.
    pub fn wait_first_report(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.worker.is_some() && self.shared.version.load(Ordering::Acquire) == 0 {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// Tells the worker which scene should show, and whether anything should run at all: the
    /// pipeline runs while the output window is open or a client watches the preview, unless the
    /// manual switch is off (ADR-0018). Opens or closes the output window to match the state.
    /// Returns at once; true when what runs and why changed, so the caller refills the state.
    pub fn sync(&mut self, state: &State) -> bool {
        let mut reasons = Vec::new();
        if state.video.enabled {
            if state.video.output_window.open {
                reasons.push(VideoReason::OutputWindow);
            }
            if (self.preview_wanted)() {
                reasons.push(VideoReason::Preview);
            }
        }
        let run = if state.video.enabled {
            self.hold.update(Instant::now(), !reasons.is_empty())
        } else {
            self.hold.close();
            false
        };
        let wanted = (desired(&state.video), run);
        if self.sent.as_ref() != Some(&wanted) {
            if let Some(worker) = &self.worker {
                let _ = worker.jobs.send(Job::Show { desired: wanted.0.clone(), run });
            }
            self.sent = Some(wanted);
        }
        let open = state.video.output_window.open;
        if open != self.window_open {
            self.window.set_open(open);
            self.window_open = open;
        }
        let changed = run != self.active || reasons != self.reasons;
        self.active = run;
        self.reasons = reasons;
        changed
    }

    pub fn handle(&mut self, command: &VideoCommand) {
        match command {
            VideoCommand::RequestPermission { kind } => self.request_permission(*kind),
            _ => {}
        }
    }

    /// The system prompts can wait for the user, so they run beside the worker.
    fn request_permission(&self, kind: PermissionKind) {
        let capture = self.capture.clone();
        let jobs = self.worker.as_ref().map(|w| w.jobs.clone());
        let spawned = thread::Builder::new().name("video-permission".to_string()).spawn(move || {
            match kind {
                PermissionKind::Camera => {
                    capture.request_camera_permission();
                }
                PermissionKind::Screen => {
                    capture.request_screen_permission();
                }
            }
            if let Some(jobs) = jobs {
                let _ = jobs.send(Job::Refresh);
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "cannot start the permission request");
        }
    }

    pub fn changed(&mut self) -> bool {
        let version = self.shared.version.load(Ordering::Acquire);
        let changed = version != self.seen;
        self.seen = version;
        changed
    }

    /// Puts the worker's findings into `state`. Sources outside the active scene are idle.
    pub fn fill(&self, state: &mut State) {
        let report = lock(&self.shared.report).clone();
        let in_scene = if self.active || self.unavailable.is_some() { desired(&state.video).plan.sources() } else { Default::default() };
        let sources: HashMap<String, SourceRuntime> = in_scene
            .into_iter()
            .map(|id| {
                let runtime = match &self.unavailable {
                    Some(reason) => SourceRuntime {
                        status: SourceStatus::Error,
                        message: Some(format!("video is not available: {reason}")),
                        width: None,
                        height: None,
                    },
                    None => report
                        .sources
                        .get(&id)
                        .cloned()
                        .unwrap_or(SourceRuntime { status: SourceStatus::Starting, message: None, width: None, height: None }),
                };
                (id, runtime)
            })
            .collect();
        state.set_video_runtime(VideoFields {
            active: self.active,
            reasons: self.reasons.clone(),
            cameras: report.cameras,
            displays: report.displays,
            windows: report.windows,
            permissions: report.permissions,
            sources,
        });
    }
}

impl Feature for VideoRuntime {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["scenes", "sources", "preview", "images"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(command, Command::Video(_))
    }

    /// Starts the scene, opens the output window if the state says so and republishes with what
    /// the video worker found.
    fn start(&mut self, ctx: &mut Context) {
        self.sync(ctx.state());
        if !self.wait_first_report(STARTUP_WAIT) {
            tracing::warn!("cameras and displays are slow to answer, starting without them");
        }
        let before = ctx.state().clone();
        self.fill(ctx.state_mut());
        self.changed();
        ctx.commit(&before);
    }

    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        match &request.command {
            Command::Video(command) => {
                if let VideoCommand::RemoveImage { image } = command {
                    images::remove_files(&self.images_dir, image);
                }
                self.handle(command);
            }
            Command::SetPrivacy { .. } => {}
            _ => return Ok(()),
        }
        self.sync(ctx.state());
        self.fill(ctx.state_mut());
        Ok(())
    }

    fn on_report(&mut self, ctx: &mut Context, report: Box<dyn Any + Send>) {
        let Some(upload) = control::take_report::<ImageUpload>(ID, report) else { return };
        let before = ctx.state().clone();
        let result = ctx.state_mut().add_image(upload.image).map_err(|e| e.to_string());
        ctx.commit(&before);
        let _ = upload.reply.send(result);
    }

    fn after_audio(&mut self, ctx: &mut Context, _now: Instant) {
        let activity = self.sync(ctx.state());
        if self.changed() || activity {
            let before = ctx.state().clone();
            self.fill(ctx.state_mut());
            ctx.commit(&before);
        }
    }
}

impl Drop for VideoRuntime {
    fn drop(&mut self) {
        let Some(mut worker) = self.worker.take() else { return };
        let _ = worker.jobs.send(Job::Shutdown);
        let Some(thread) = worker.thread.take() else { return };
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        while !thread.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            tracing::warn!("video worker is stuck, leaving it behind");
        }
    }
}

/// What the output window runs when the user closes it with its button: the same state change
/// a client would make.
pub fn output_window_closed(messages: Sender<Message>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        let (reply, _) = oneshot::channel();
        let command = Command::Video(VideoCommand::SetOutputWindow { open: false });
        let _ = messages.send(Message::Command(Request { command, owner: None, reply }));
    })
}

pub struct VideoParts {
    pub runtime: VideoRuntime,
    pub preview: Preview,
}

/// Starts the engine and everything around it. When the engine cannot start (no GPU), the
/// runtime reports it on every source and the rest of the app keeps working.
pub fn launch(
    platform: VideoPlatform,
    canvas: model::Canvas,
    images_dir: PathBuf,
    preview_wanted: Arc<dyn Fn() -> bool + Send + Sync>,
) -> io::Result<VideoParts> {
    let config = EngineConfig { canvas: Canvas { width: canvas.width, height: canvas.height }, fps: canvas.fps };
    let engine = Gpu::new(platform.interop.backends()).and_then(|gpu| {
        let engine_platform =
            EnginePlatform { capture: platform.capture.clone(), decoder: platform.decoder.clone(), interop: platform.interop.clone() };
        VideoEngine::start(gpu, engine_platform, config)
    });
    match engine {
        Ok(engine) => {
            let engine = Arc::new(engine);
            for sink in &platform.sinks {
                engine.add_sink(sink.clone());
            }
            let runtime = VideoRuntime::start(engine.clone(), platform.capture, platform.window, images_dir, preview_wanted.clone())?;
            let preview = Preview::start(Some(engine), platform.encoder, preview_wanted)?;
            Ok(VideoParts { runtime, preview })
        }
        Err(error) => {
            tracing::error!(%error, "the video engine did not start");
            let runtime = VideoRuntime::unavailable(error.to_string(), platform.capture, platform.window, images_dir, preview_wanted.clone());
            let preview = Preview::start(None, platform.encoder, preview_wanted)?;
            Ok(VideoParts { runtime, preview })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::AtomicBool;

    use model::{Command, apply};
    use platform::PlatformError;
    use platform::video::{DisplayInfo as PlatformDisplay, FrameCallback, VideoDevice as PlatformDevice, VideoSourceHandle, WindowInfo as PlatformWindow, WindowTarget};
    use serde_json::json;

    use super::*;

    /// Records what the pipeline asks of the engine and plays the engine's part: `set_plan` keeps
    /// only the sources of the plan running.
    #[derive(Clone, Default)]
    struct FakeBackend {
        log: Arc<Mutex<Vec<String>>>,
        running: Arc<Mutex<BTreeSet<String>>>,
        failing: Arc<Mutex<BTreeSet<String>>>,
    }

    fn names(plan: &RenderPlan) -> String {
        plan.sources().into_iter().collect::<Vec<_>>().join(",")
    }

    impl FakeBackend {
        fn take_log(&self) -> Vec<String> {
            std::mem::take(&mut *lock(&self.log))
        }
    }

    impl Backend for FakeBackend {
        fn define_source(&self, id: &str, spec: SourceSpec) {
            let kind = match spec {
                SourceSpec::Camera { .. } => "camera",
                SourceSpec::Display { .. } => "display",
                SourceSpec::Window { .. } => "window",
                SourceSpec::Image { .. } => "image",
                SourceSpec::Color { .. } => "color",
            };
            lock(&self.log).push(format!("define {id} {kind}"));
            lock(&self.running).remove(id);
        }

        fn prepare(&self, plan: &RenderPlan, timeout: Duration) -> Vec<SourceFailure> {
            assert_eq!(timeout, FIRST_FRAME_WAIT);
            lock(&self.log).push(format!("prepare {}", names(plan)));
            let failing = lock(&self.failing).clone();
            let mut running = lock(&self.running);
            for id in plan.sources() {
                if !failing.contains(&id) {
                    running.insert(id);
                }
            }
            Vec::new()
        }

        fn set_plan(&self, plan: RenderPlan) -> Vec<SourceFailure> {
            lock(&self.log).push(format!("set_plan {}", names(&plan)));
            let needed = plan.sources();
            lock(&self.running).retain(|id| needed.contains(id));
            lock(&self.failing).iter().filter(|id| needed.contains(*id)).map(|id| SourceFailure { source: id.clone(), message: "no camera".to_string() }).collect()
        }

        fn set_paused(&self, paused: bool) {
            lock(&self.log).push(if paused { "pause" } else { "resume" }.to_string());
        }

        fn source_info(&self, id: &str) -> SourceInfo {
            let status = if lock(&self.failing).contains(id) {
                EngineStatus::Error("no camera".to_string())
            } else if lock(&self.running).contains(id) {
                EngineStatus::Running
            } else {
                EngineStatus::Idle
            };
            SourceInfo { status, width: Some(1280), height: Some(720) }
        }
    }

    fn watching(flag: &Arc<AtomicBool>) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let flag = flag.clone();
        Arc::new(move || flag.load(Ordering::Relaxed))
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn state_on(scene: &str) -> State {
        let mut state = State::new();
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setActiveScene", "scene": scene})).unwrap()).unwrap();
        state
    }

    fn pipeline() -> (Pipeline<FakeBackend>, FakeBackend) {
        let backend = FakeBackend::default();
        (Pipeline::new(backend.clone(), std::env::temp_dir().join("app-video-no-images")), backend)
    }

    #[test]
    fn a_scene_switch_starts_the_next_sources_before_the_cut() {
        let (mut pipeline, backend) = pipeline();
        pipeline.apply(desired(&state_on("cam").video));
        assert_eq!(backend.take_log(), ["define camera camera", "prepare camera", "set_plan camera"]);

        pipeline.apply(desired(&state_on("screen-cam").video));
        let log = backend.take_log();
        assert_eq!(log, ["define screen display", "prepare camera,screen", "set_plan camera,screen"]);

        pipeline.apply(desired(&state_on("brb").video));
        assert_eq!(backend.take_log(), ["define brb image", "prepare brb", "set_plan brb"]);
        assert_eq!(*lock(&backend.running), BTreeSet::from(["brb".to_string()]));
    }

    #[test]
    fn only_changed_definitions_are_redefined() {
        let (mut pipeline, backend) = pipeline();
        let mut state = state_on("cam");
        pipeline.apply(desired(&state.video));
        backend.take_log();
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "updateLayer", "scene": "cam", "layer": "cam-camera", "opacity": 0.5})).unwrap()).unwrap();
        pipeline.apply(desired(&state.video));
        assert_eq!(backend.take_log(), ["prepare camera", "set_plan camera"]);

        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "updateSource", "source": "camera", "settings": {"deviceUid": "cam-2"}})).unwrap()).unwrap();
        pipeline.apply(desired(&state.video));
        assert_eq!(backend.take_log(), ["define camera camera", "prepare camera", "set_plan camera"]);
    }

    #[test]
    fn statuses_follow_the_engine_and_failures_are_retried() {
        let (mut pipeline, backend) = pipeline();
        lock(&backend.failing).insert("camera".to_string());
        pipeline.apply(desired(&state_on("cam").video));
        let sources = pipeline.poll();
        assert_eq!(sources["camera"].status, SourceStatus::Error);
        assert_eq!(sources["camera"].message.as_deref(), Some("no camera"));

        backend.take_log();
        let now = Instant::now();
        pipeline.retry_failed(now, &sources);
        assert!(backend.take_log().is_empty(), "too soon to retry");
        lock(&backend.failing).clear();
        pipeline.retry_failed(now + RETRY_AFTER, &sources);
        assert_eq!(backend.take_log(), ["prepare camera", "set_plan camera"]);
        let sources = pipeline.poll();
        assert_eq!((sources["camera"].status, sources["camera"].width), (SourceStatus::Running, Some(1280)));
    }

    #[test]
    fn a_missing_image_file_is_a_source_error_not_a_crash() {
        let (mut pipeline, backend) = pipeline();
        let mut state = State::new();
        state.add_image(model::ImageInfo { id: "lost".into(), name: "Lost".into(), width: 2, height: 2 }).unwrap();
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "updateSource", "source": "brb", "settings": {"imageId": "lost"}})).unwrap()).unwrap();
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setActiveScene", "scene": "brb"})).unwrap()).unwrap();
        pipeline.apply(desired(&state.video));
        assert_eq!(pipeline.poll()["brb"].message.as_deref(), Some("image file not found"));
        assert!(backend.take_log().contains(&"define brb color".to_string()));
    }

    struct FakeCapture {
        cameras: Vec<PlatformDevice>,
        requested: Mutex<Vec<&'static str>>,
    }

    impl VideoCapture for FakeCapture {
        fn cameras(&self) -> Vec<PlatformDevice> {
            self.cameras.clone()
        }

        fn displays(&self) -> platform::Result<Vec<PlatformDisplay>> {
            Ok(vec![PlatformDisplay { id: 1, name: "Main display".into(), width: 1512, height: 982, is_main: true }])
        }

        fn windows(&self) -> platform::Result<Vec<PlatformWindow>> {
            Ok(vec![PlatformWindow { id: 7, bundle_id: Some("com.apple.Notes".into()), app_name: "Notes".into(), title: "Ideas".into(), width: 800, height: 600 }])
        }

        fn camera_permission(&self) -> PlatformPermission {
            PlatformPermission::Granted
        }

        fn screen_permission(&self) -> PlatformPermission {
            PlatformPermission::Denied
        }

        fn request_camera_permission(&self) -> PlatformPermission {
            lock(&self.requested).push("camera");
            PlatformPermission::Granted
        }

        fn request_screen_permission(&self) -> bool {
            lock(&self.requested).push("screen");
            false
        }

        fn open_camera(&self, _uid: Option<&str>, _callback: FrameCallback) -> platform::Result<Box<dyn VideoSourceHandle>> {
            Err(PlatformError::Failed("not in tests".into()))
        }

        fn open_display(&self, _id: Option<u32>, _callback: FrameCallback) -> platform::Result<Box<dyn VideoSourceHandle>> {
            Err(PlatformError::Failed("not in tests".into()))
        }

        fn open_window(&self, _target: &WindowTarget, _callback: FrameCallback) -> platform::Result<Box<dyn VideoSourceHandle>> {
            Err(PlatformError::Failed("not in tests".into()))
        }
    }

    #[derive(Default)]
    struct FakeWindow(Mutex<Vec<bool>>);

    impl OutputWindow for FakeWindow {
        fn set_open(&self, open: bool) {
            lock(&self.0).push(open);
        }
    }

    fn device(uid: &str, name: &str) -> PlatformDevice {
        PlatformDevice { uid: uid.into(), name: name.into(), is_virtual: false }
    }

    #[test]
    fn the_runtime_publishes_lists_permissions_and_source_status() {
        let capture = Arc::new(FakeCapture {
            cameras: vec![device("a", "FaceTime HD Camera")],
            requested: Mutex::default(),
        });
        let window = Arc::new(FakeWindow::default());
        let backend = FakeBackend::default();
        let watched = Arc::new(AtomicBool::new(true));
        let mut runtime = VideoRuntime::start(backend.clone(), capture.clone(), window.clone(), std::env::temp_dir(), watching(&watched)).unwrap();
        let mut state = state_on("cam");
        runtime.sync(&state);
        assert!(runtime.wait_first_report(Duration::from_secs(5)));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            runtime.fill(&mut state);
            if state.video.source("camera").unwrap().status == SourceStatus::Running || Instant::now() > deadline {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let video = &state.video;
        assert_eq!(video.cameras.iter().map(|c| c.uid.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(video.displays[0].id, 1);
        assert_eq!(video.windows[0].window_id, 7);
        assert_eq!(video.permissions, Permissions { camera: Permission::Granted, screen: Permission::Denied });
        let camera = video.source("camera").unwrap();
        assert_eq!((camera.status, camera.width, camera.height), (SourceStatus::Running, Some(1280), Some(720)));
        assert_eq!(video.source("screen").unwrap().status, SourceStatus::Idle);
        assert!(runtime.changed());

        runtime.handle(&VideoCommand::RequestPermission { kind: PermissionKind::Screen });
        let deadline = Instant::now() + Duration::from_secs(5);
        while lock(&capture.requested).is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*lock(&capture.requested), ["screen"]);
    }

    #[test]
    fn the_output_window_follows_the_state() {
        let capture = Arc::new(FakeCapture { cameras: Vec::new(), requested: Mutex::default() });
        let window = Arc::new(FakeWindow::default());
        let mut runtime = VideoRuntime::start(FakeBackend::default(), capture, window.clone(), std::env::temp_dir(), watching(&Arc::default())).unwrap();
        let mut state = State::new();
        runtime.sync(&state);
        runtime.sync(&state);
        assert!(lock(&window.0).is_empty(), "closed stays closed");
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setOutputWindow", "open": true})).unwrap()).unwrap();
        runtime.sync(&state);
        runtime.sync(&state);
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setOutputWindow", "open": false})).unwrap()).unwrap();
        runtime.sync(&state);
        assert_eq!(*lock(&window.0), [true, false]);
    }

    #[test]
    fn stopping_ends_every_capture_and_applying_starts_them_again() {
        let (mut pipeline, backend) = pipeline();
        let state = state_on("cam");
        pipeline.apply(desired(&state.video));
        backend.take_log();

        pipeline.stop(desired(&state.video).plan.canvas);
        pipeline.stop(desired(&state.video).plan.canvas);
        assert_eq!(backend.take_log(), ["set_plan ", "pause"], "stopping twice does the work once");
        assert!(lock(&backend.running).is_empty());
        assert!(pipeline.poll().is_empty());

        pipeline.apply(desired(&state.video));
        assert_eq!(backend.take_log(), ["resume", "prepare camera", "set_plan camera"]);
        assert_eq!(*lock(&backend.running), BTreeSet::from(["camera".to_string()]));
    }

    fn runtime_with(watched: &Arc<AtomicBool>, hold: Duration) -> (VideoRuntime, FakeBackend, Arc<FakeWindow>) {
        let capture = Arc::new(FakeCapture { cameras: Vec::new(), requested: Mutex::default() });
        let window = Arc::new(FakeWindow::default());
        let backend = FakeBackend::default();
        let runtime = VideoRuntime::start(backend.clone(), capture, window.clone(), std::env::temp_dir(), watching(watched))
            .unwrap()
            .with_hold(hold);
        (runtime, backend, window)
    }

    #[test]
    fn the_pipeline_runs_only_while_a_window_or_a_preview_shows_it() {
        let watched = Arc::new(AtomicBool::new(false));
        let (mut runtime, backend, _window) = runtime_with(&watched, Duration::from_millis(150));
        let mut state = state_on("cam");

        assert!(!runtime.sync(&state), "nothing shows the video, nothing starts");
        wait_for("the pipeline to pause", || backend.take_log().contains(&"pause".to_string()));
        runtime.fill(&mut state);
        assert!(!state.video.active && state.video.reasons.is_empty());
        assert_eq!(state.video.source("camera").unwrap().status, SourceStatus::Idle);
        assert!(lock(&backend.running).is_empty());

        watched.store(true, Ordering::Relaxed);
        assert!(runtime.sync(&state), "a preview client connected");
        runtime.fill(&mut state);
        assert!(state.video.active);
        assert_eq!(state.video.reasons, [VideoReason::Preview]);
        wait_for("the camera to start", || lock(&backend.running).contains("camera"));

        watched.store(false, Ordering::Relaxed);
        assert!(runtime.sync(&state), "the reason is gone");
        runtime.fill(&mut state);
        assert!(state.video.active && state.video.reasons.is_empty(), "held open for a moment");
        assert!(lock(&backend.running).contains("camera"));
        thread::sleep(Duration::from_millis(200));
        assert!(runtime.sync(&state));
        runtime.fill(&mut state);
        assert!(!state.video.active);
        wait_for("the camera to stop", || lock(&backend.running).is_empty());

        watched.store(true, Ordering::Relaxed);
        runtime.sync(&state);
        wait_for("the camera to restart", || lock(&backend.running).contains("camera"));
    }

    #[test]
    fn an_open_output_window_keeps_the_pipeline_on_and_the_manual_switch_overrides_it() {
        let (mut runtime, backend, window) = runtime_with(&Arc::default(), Duration::from_secs(60));
        let mut state = state_on("cam");
        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setOutputWindow", "open": true})).unwrap()).unwrap();
        runtime.sync(&state);
        runtime.fill(&mut state);
        assert_eq!(state.video.reasons, [VideoReason::OutputWindow]);
        wait_for("the camera to start", || lock(&backend.running).contains("camera"));
        assert_eq!(*lock(&window.0), [true]);

        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setVideoEnabled", "enabled": false})).unwrap()).unwrap();
        assert!(runtime.sync(&state), "off stops at once, without the hold");
        runtime.fill(&mut state);
        assert!(!state.video.active && state.video.reasons.is_empty());
        wait_for("the camera to stop", || lock(&backend.running).is_empty());

        apply(&mut state, serde_json::from_value::<Command>(json!({"type": "setVideoEnabled", "enabled": true})).unwrap()).unwrap();
        runtime.sync(&state);
        wait_for("the camera to start again", || lock(&backend.running).contains("camera"));
    }

    #[test]
    fn without_an_engine_sources_say_why() {
        let capture = Arc::new(FakeCapture { cameras: Vec::new(), requested: Mutex::default() });
        let runtime = VideoRuntime::unavailable("no GPU".into(), capture, Arc::new(FakeWindow::default()), std::env::temp_dir(), watching(&Arc::default()));
        let mut state = State::new();
        runtime.fill(&mut state);
        let camera = state.video.source("camera").unwrap();
        assert_eq!(camera.status, SourceStatus::Error);
        assert!(camera.message.as_deref().unwrap().contains("no GPU"));
    }
}
