//! Frame clock: starts the sources a plan needs, composites at the canvas rate and hands each
//! output frame to consumers without waiting for them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use platform::sync::lock;
use platform::gpu::{FrameSink, GpuInterop};
use platform::video::{
    FrameCallback, ImageDecoder, LatestFrame, NativeFrame, VideoCapture, VideoSourceHandle, WindowTarget,
};

use crate::compositor::{Compositor, SourceTexture};
use crate::error::{Result, VideoError};
use crate::gpu::Gpu;
use crate::plan::{Canvas, RenderPlan, SourceId};

/// How long `prepare` waits for the first frame of a live source.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// A live source that has delivered nothing for this long is started again by `prepare`.
const STALE_START: Duration = Duration::from_secs(10);
/// How often a paused clock looks at whether it should run again.
const PAUSED_POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub enum SourceSpec {
    /// `None` is the first real camera.
    Camera { uid: Option<String> },
    /// `None` is the main display.
    Display { id: Option<u32> },
    Window { target: WindowTarget },
    /// Encoded PNG or JPEG bytes.
    Image { data: Arc<[u8]> },
    Color { rgba: [u8; 4] },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceStatus {
    Idle,
    Starting,
    Running,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub status: SourceStatus,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct SourceFailure {
    pub source: SourceId,
    pub message: String,
}

#[derive(Clone)]
pub struct Platform {
    pub capture: Arc<dyn VideoCapture>,
    pub decoder: Arc<dyn ImageDecoder>,
    pub interop: Arc<dyn GpuInterop>,
}

#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    pub canvas: Canvas,
    pub fps: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self { canvas: Canvas { width: 1920, height: 1080 }, fps: 30 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EngineStats {
    pub frames: u64,
    /// Ticks with no output: the clock fell behind or every pooled target was still in use.
    pub dropped: u64,
    /// Frames a consumer refused because it was busy.
    pub sink_dropped: u64,
    /// Time from the start of a tick until the GPU finished the frame.
    pub composite_total: Duration,
    /// Source frames imported as textures, and how many failed to import.
    pub imported: u64,
    pub import_failures: u64,
    /// Time source frames waited for the clock to pick them up.
    pub pickup_wait_total: Duration,
    pub pickup_wait_max: Duration,
}

enum Feed {
    Live(Arc<LatestFrame>),
    Fixed(Arc<SourceTexture>),
}

struct Running {
    feed: Feed,
    _handle: Option<Box<dyn VideoSourceHandle>>,
    status: SourceStatus,
    started: Instant,
}

impl Running {
    fn failure(&self) -> Option<String> {
        self._handle.as_ref().and_then(|handle| handle.failure())
    }

    /// Failed, or a live source that never delivered a frame.
    fn needs_restart(&self) -> bool {
        if self.failure().is_some() {
            return true;
        }
        match (&self.status, &self.feed) {
            (SourceStatus::Error(_), _) => true,
            (SourceStatus::Starting, Feed::Live(slot)) => slot.delivered() == 0 && self.started.elapsed() > STALE_START,
            _ => false,
        }
    }
}

struct State {
    specs: HashMap<SourceId, SourceSpec>,
    running: HashMap<SourceId, Running>,
    plan: Arc<RenderPlan>,
}

struct Shared {
    state: Mutex<State>,
    sinks: Mutex<Vec<Arc<dyn FrameSink>>>,
    latest: Mutex<Option<NativeFrame>>,
    stats: Mutex<EngineStats>,
    stop: AtomicBool,
    /// While set the clock does no work: no compositing, no frames to the sinks.
    paused: AtomicBool,
}

pub struct VideoEngine {
    shared: Arc<Shared>,
    compositor: Arc<Compositor>,
    platform: Platform,
    thread: Option<JoinHandle<()>>,
}

impl VideoEngine {
    pub fn start(gpu: Gpu, platform: Platform, config: EngineConfig) -> Result<Self> {
        let compositor = Arc::new(Compositor::new(gpu.device, gpu.queue));
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                specs: HashMap::new(),
                running: HashMap::new(),
                plan: Arc::new(RenderPlan { canvas: config.canvas, layers: Vec::new() }),
            }),
            sinks: Mutex::new(Vec::new()),
            latest: Mutex::new(None),
            stats: Mutex::new(EngineStats::default()),
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
        });
        let clock = Clock {
            shared: shared.clone(),
            compositor: compositor.clone(),
            interop: platform.interop.clone(),
            canvas: config.canvas,
            period: Duration::from_secs_f64(1.0 / f64::from(config.fps.max(1))),
        };
        let thread = thread::Builder::new()
            .name("video-clock".into())
            .spawn(move || clock.run())
            .map_err(|e| VideoError::Source(format!("clock thread: {e}")))?;
        Ok(Self { shared, compositor, platform, thread: Some(thread) })
    }

    pub fn compositor(&self) -> &Compositor {
        &self.compositor
    }

    /// Defines or replaces a source. A running source with the same id restarts on the next
    /// `prepare`.
    pub fn define_source(&self, id: impl Into<SourceId>, spec: SourceSpec) {
        let id = id.into();
        let stale = {
            let mut state = lock(&self.shared.state);
            state.specs.insert(id.clone(), spec);
            state.running.remove(&id)
        };
        drop(stale);
    }

    pub fn add_sink(&self, sink: Arc<dyn FrameSink>) {
        lock(&self.shared.sinks).push(sink);
    }

    pub fn latest_frame(&self) -> Option<NativeFrame> {
        lock(&self.shared.latest).clone()
    }

    pub fn stats(&self) -> EngineStats {
        *lock(&self.shared.stats)
    }

    pub fn source_info(&self, id: &str) -> SourceInfo {
        let state = lock(&self.shared.state);
        match state.running.get(id) {
            None => SourceInfo { status: SourceStatus::Idle, width: None, height: None },
            Some(running) => {
                let size = match &running.feed {
                    Feed::Fixed(texture) => Some((texture.width, texture.height)),
                    Feed::Live(slot) => slot.latest_size(),
                };
                if let Some(message) = running.failure() {
                    return SourceInfo { status: SourceStatus::Error(message), width: None, height: None };
                }
                let late = matches!((&running.status, &running.feed), (SourceStatus::Starting, Feed::Live(slot)) if slot.delivered() > 0);
                SourceInfo {
                    status: if late { SourceStatus::Running } else { running.status.clone() },
                    width: size.map(|s| s.0),
                    height: size.map(|s| s.1),
                }
            }
        }
    }

    /// Pauses or resumes the clock. A paused engine composites nothing and holds no frame; the
    /// caller also clears the plan so no source keeps running.
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
        if paused {
            *lock(&self.shared.latest) = None;
        }
    }

    /// Starts the sources the plan needs that are not running yet and waits for the first
    /// frame of each, so a following `set_plan` cuts without a black frame. Sources that fail
    /// are reported and stay out of the picture.
    pub fn prepare(&self, plan: &RenderPlan) -> Vec<SourceFailure> {
        self.prepare_within(plan, FIRST_FRAME_TIMEOUT)
    }

    /// `prepare` with a custom wait for the first frames. A source that is late stays started
    /// and is reported as failed, so a later `set_plan` still cuts to it without waiting again.
    /// One that stays silent for `STALE_START` is started again by the next call.
    pub fn prepare_within(&self, plan: &RenderPlan, timeout: Duration) -> Vec<SourceFailure> {
        let mut failures = Vec::new();
        let mut waiting: Vec<(SourceId, Arc<LatestFrame>)> = Vec::new();

        for id in plan.sources() {
            let spec = {
                let state = lock(&self.shared.state);
                if state.running.get(&id).is_some_and(|r| !r.needs_restart()) {
                    continue;
                }
                state.specs.get(&id).cloned()
            };
            let Some(spec) = spec else {
                failures.push(SourceFailure { source: id.clone(), message: VideoError::UnknownSource(id).to_string() });
                continue;
            };
            match self.start_source(&spec) {
                Ok(running) => {
                    if let Feed::Live(slot) = &running.feed {
                        waiting.push((id.clone(), slot.clone()));
                    }
                    lock(&self.shared.state).running.insert(id, running);
                }
                Err(e) => {
                    let message = e.to_string();
                    tracing::warn!(source = %id, "source failed to start: {message}");
                    lock(&self.shared.state).running.insert(
                        id.clone(),
                        Running {
                            feed: Feed::Live(Arc::new(LatestFrame::new())),
                            _handle: None,
                            status: SourceStatus::Error(message.clone()),
                            started: Instant::now(),
                        },
                    );
                    failures.push(SourceFailure { source: id, message });
                }
            }
        }

        let deadline = Instant::now() + timeout;
        for (id, slot) in waiting {
            while slot.delivered() == 0 && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            let mut state = lock(&self.shared.state);
            if let Some(running) = state.running.get_mut(&id) {
                if slot.delivered() > 0 {
                    running.status = SourceStatus::Running;
                } else {
                    failures.push(SourceFailure { source: id, message: "no frames arrived yet".to_string() });
                }
            }
        }
        failures
    }

    /// Cuts to the plan and stops the sources it does not use. Starts any missing source first.
    pub fn set_plan(&self, plan: RenderPlan) -> Vec<SourceFailure> {
        let failures = self.prepare(&plan);
        let needed = plan.sources();
        let unused: Vec<Running> = {
            let mut state = lock(&self.shared.state);
            state.plan = Arc::new(plan);
            let unused: Vec<SourceId> = state.running.keys().filter(|id| !needed.contains(*id)).cloned().collect();
            unused.iter().filter_map(|id| state.running.remove(id)).collect()
        };
        drop(unused);
        failures
    }

    fn start_source(&self, spec: &SourceSpec) -> Result<Running> {
        match spec {
            SourceSpec::Color { rgba } => {
                let texture = self.compositor.upload_rgba(1, 1, rgba)?;
                Ok(Running { feed: Feed::Fixed(Arc::new(texture)), _handle: None, status: SourceStatus::Running, started: Instant::now() })
            }
            SourceSpec::Image { data } => {
                let image = self.platform.decoder.decode(data)?;
                let texture = self.compositor.upload_rgba(image.width, image.height, &image.rgba)?;
                Ok(Running { feed: Feed::Fixed(Arc::new(texture)), _handle: None, status: SourceStatus::Running, started: Instant::now() })
            }
            SourceSpec::Camera { uid } => {
                let slot = Arc::new(LatestFrame::new());
                let handle = self.platform.capture.open_camera(uid.as_deref(), slot_callback(&slot))?;
                Ok(Running { feed: Feed::Live(slot), _handle: Some(handle), status: SourceStatus::Starting, started: Instant::now() })
            }
            SourceSpec::Display { id } => {
                let slot = Arc::new(LatestFrame::new());
                let handle = self.platform.capture.open_display(*id, slot_callback(&slot))?;
                Ok(Running { feed: Feed::Live(slot), _handle: Some(handle), status: SourceStatus::Starting, started: Instant::now() })
            }
            SourceSpec::Window { target } => {
                let slot = Arc::new(LatestFrame::new());
                let handle = self.platform.capture.open_window(target, slot_callback(&slot))?;
                Ok(Running { feed: Feed::Live(slot), _handle: Some(handle), status: SourceStatus::Starting, started: Instant::now() })
            }
        }
    }
}

fn slot_callback(slot: &Arc<LatestFrame>) -> FrameCallback {
    let slot = slot.clone();
    Arc::new(move |frame| slot.store(frame))
}

impl Drop for VideoEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let running: Vec<Running> = lock(&self.shared.state).running.drain().map(|(_, r)| r).collect();
        drop(running);
    }
}

struct Clock {
    shared: Arc<Shared>,
    compositor: Arc<Compositor>,
    interop: Arc<dyn GpuInterop>,
    canvas: Canvas,
    period: Duration,
}

struct CachedTexture {
    texture: Arc<SourceTexture>,
}

impl Clock {
    fn run(self) {
        let mut cache: HashMap<SourceId, CachedTexture> = HashMap::new();
        let mut next = Instant::now();
        while !self.shared.stop.load(Ordering::Acquire) {
            if self.shared.paused.load(Ordering::Acquire) {
                cache.clear();
                thread::sleep(PAUSED_POLL);
                next = Instant::now();
                continue;
            }
            let now = Instant::now();
            if now < next {
                thread::sleep(next - now);
            }
            let started = Instant::now();
            let late = started.saturating_duration_since(next);
            let skipped = (late.as_nanos() / self.period.as_nanos().max(1)) as u64;
            next += self.period * (skipped as u32 + 1);
            if skipped > 0 {
                lock(&self.shared.stats).dropped += skipped;
            }
            self.tick(&mut cache, started);
        }
    }

    fn tick(&self, cache: &mut HashMap<SourceId, CachedTexture>, started: Instant) {
        let device = self.compositor.device();
        let (plan, feeds) = {
            let state = lock(&self.shared.state);
            let feeds: Vec<(SourceId, Option<Arc<LatestFrame>>, Option<Arc<SourceTexture>>)> = state
                .plan
                .sources()
                .into_iter()
                .filter_map(|id| {
                    let running = state.running.get(&id)?;
                    Some(match &running.feed {
                        Feed::Live(slot) => (id, Some(slot.clone()), None),
                        Feed::Fixed(texture) => (id, None, Some(texture.clone())),
                    })
                })
                .collect();
            (state.plan.clone(), feeds)
        };

        let mut textures: HashMap<SourceId, Arc<SourceTexture>> = HashMap::new();
        for (id, slot, fixed) in feeds {
            if let Some(texture) = fixed {
                textures.insert(id, texture);
                continue;
            }
            let Some(slot) = slot else { continue };
            if let Some((frame, arrived)) = slot.take_new() {
                let wait = started.saturating_duration_since(arrived);
                match self.interop.import(device, &frame) {
                    Ok(texture) => {
                        let mut stats = lock(&self.shared.stats);
                        stats.imported += 1;
                        stats.pickup_wait_total += wait;
                        stats.pickup_wait_max = stats.pickup_wait_max.max(wait);
                        drop(stats);
                        let source = SourceTexture::new(&texture, Some(Box::new(frame)));
                        cache.insert(id.clone(), CachedTexture { texture: Arc::new(source) });
                    }
                    Err(e) => {
                        lock(&self.shared.stats).import_failures += 1;
                        tracing::warn!(source = %id, "frame import failed: {e}");
                    }
                }
            }
            if let Some(cached) = cache.get(&id) {
                textures.insert(id, cached.texture.clone());
            }
        }
        cache.retain(|id, _| plan.layers.iter().any(|l| &l.source == id));

        let target = match self.interop.acquire_target(device, self.canvas.width, self.canvas.height) {
            Ok(Some(target)) => target,
            Ok(None) => {
                lock(&self.shared.stats).dropped += 1;
                return;
            }
            Err(e) => {
                tracing::warn!("output target unavailable: {e}");
                lock(&self.shared.stats).dropped += 1;
                return;
            }
        };

        if let Err(e) = self.compositor.composite(&plan, &textures, &target.texture) {
            tracing::warn!("composite failed: {e}");
            lock(&self.shared.stats).dropped += 1;
            return;
        }
        if let Err(e) = device.poll(wgpu::PollType::wait_indefinitely()) {
            tracing::warn!("gpu wait failed: {e}");
            lock(&self.shared.stats).dropped += 1;
            return;
        }
        let elapsed = started.elapsed();

        let sinks: Vec<Arc<dyn FrameSink>> = lock(&self.shared.sinks).clone();
        let mut refused = false;
        for sink in &sinks {
            refused |= !sink.offer(&target.frame);
        }
        if !self.shared.paused.load(Ordering::Acquire) {
            *lock(&self.shared.latest) = Some(target.frame);
        }

        let mut stats = lock(&self.shared.stats);
        stats.frames += 1;
        stats.composite_total += elapsed;
        if refused {
            stats.sink_dropped += 1;
        }
    }
}
