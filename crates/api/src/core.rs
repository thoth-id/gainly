use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use model::{Command, ImageInfo, Meters, Sound, State};
use platform::AppIcons;
use tokio::sync::{broadcast, oneshot};

const STATE_BACKLOG: usize = 16;
const METERS_BACKLOG: usize = 4;
/// Safety net: the control thread never calls the audio system, but a stalled disk write could still hold it up.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const PREVIEW_WINDOW: Duration = Duration::from_secs(2);

pub struct Request {
    pub command: Command,
    /// The WebSocket connection that sent it. HTTP commands have none.
    pub owner: Option<u64>,
    pub reply: oneshot::Sender<Result<(), String>>,
}

pub type Submit = Box<dyn Fn(Request) + Send + Sync>;

pub type ConnectionClosed = Box<dyn Fn(u64) + Send + Sync>;

/// An uploaded image the API has already stored, on its way to the control thread to be added
/// to the state. Not a client command: only the upload endpoint creates it.
pub struct ImageUpload {
    pub image: ImageInfo,
    pub reply: oneshot::Sender<Result<ImageInfo, String>>,
}

pub type SubmitImage = Box<dyn Fn(ImageUpload) + Send + Sync>;

pub struct DecodedSound {
    /// Interleaved stereo at the engine's rate.
    pub samples: Arc<[f32]>,
    pub duration_ms: u32,
}

/// Decodes a stored sound file. Slow: runs on a blocking thread.
pub type DecodeSound = Arc<dyn Fn(&Path) -> Result<DecodedSound, String> + Send + Sync>;

/// An uploaded sound the API has already stored and decoded, on its way to the control thread
/// to be added to the state. Not a client command: only the upload endpoint creates it.
pub struct SoundUpload {
    pub sound: Sound,
    pub clip: Arc<[f32]>,
    pub reply: oneshot::Sender<Result<Sound, String>>,
}

pub type SubmitSound = Box<dyn Fn(SoundUpload) + Send + Sync>;

/// What the sound upload needs from the app. Without it, uploads answer 503.
pub struct SoundHooks {
    pub sounds_dir: PathBuf,
    pub decode: DecodeSound,
    pub submit_sound: SubmitSound,
}

/// What `GET /icons/<bundleId>.png` needs from the app. Without it, icons answer 404.
pub struct IconHooks {
    pub icons: Arc<dyn AppIcons>,
    pub cache_dir: PathBuf,
}

/// What `GET /artwork/<id>` needs from the app. Without it, artwork answers 404.
pub struct ArtworkHooks {
    /// Where the platform saves the covers it reads (ADR-0031).
    pub dir: PathBuf,
}

pub trait PreviewProvider: Send + Sync {
    /// JPEG bytes, or none while no frame has been rendered.
    fn latest_jpeg(&self) -> Option<Vec<u8>>;
}

/// What the video endpoints need from the app. Without it, previews answer 204 and uploads 503.
pub struct VideoHooks {
    pub preview: Arc<dyn PreviewProvider>,
    pub images_dir: PathBuf,
    pub submit_image: SubmitImage,
}

/// The API's view of the core: the latest state, the broadcasts, and a way to send commands.
/// The control thread owns the truth and publishes through this handle.
#[derive(Clone)]
pub struct CoreHandle {
    inner: Arc<Inner>,
}

struct Inner {
    state: RwLock<Arc<State>>,
    state_tx: broadcast::Sender<Arc<State>>,
    meters_tx: broadcast::Sender<Arc<Meters>>,
    submit: Submit,
    closed: OnceLock<ConnectionClosed>,
    connections: AtomicU64,
    video: OnceLock<VideoHooks>,
    sounds: OnceLock<SoundHooks>,
    icons: OnceLock<IconHooks>,
    artwork: OnceLock<ArtworkHooks>,
    last_preview_request: Mutex<Option<Instant>>,
}

impl CoreHandle {
    pub fn new(initial: State, submit: Submit) -> CoreHandle {
        CoreHandle {
            inner: Arc::new(Inner {
                state: RwLock::new(Arc::new(initial)),
                state_tx: broadcast::channel(STATE_BACKLOG).0,
                meters_tx: broadcast::channel(METERS_BACKLOG).0,
                submit,
                closed: OnceLock::new(),
                connections: AtomicU64::new(0),
                video: OnceLock::new(),
                sounds: OnceLock::new(),
                icons: OnceLock::new(),
                artwork: OnceLock::new(),
                last_preview_request: Mutex::new(None),
            }),
        }
    }

    pub fn state(&self) -> Arc<State> {
        match self.inner.state.read() {
            Ok(guard) => Arc::clone(&guard),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub fn publish_state(&self, state: State) {
        let state = Arc::new(state);
        match self.inner.state.write() {
            Ok(mut guard) => *guard = Arc::clone(&state),
            Err(poisoned) => *poisoned.into_inner() = Arc::clone(&state),
        }
        let _ = self.inner.state_tx.send(state);
    }

    pub fn publish_meters(&self, meters: Meters) {
        let _ = self.inner.meters_tx.send(Arc::new(meters));
    }

    pub fn subscribe_state(&self) -> broadcast::Receiver<Arc<State>> {
        self.inner.state_tx.subscribe()
    }

    pub fn subscribe_meters(&self) -> broadcast::Receiver<Arc<Meters>> {
        self.inner.meters_tx.subscribe()
    }

    /// Connects the notice of ended connections. The first call wins.
    pub fn set_connection_closed(&self, hook: ConnectionClosed) {
        let _ = self.inner.closed.set(hook);
    }

    /// A new id for a WebSocket connection. Commands sent with it belong to the connection until
    /// the returned guard drops, which tells the control thread.
    pub(crate) fn open_connection(&self) -> Connection {
        Connection { core: self.clone(), id: self.inner.connections.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    /// Connects the video endpoints. The first call wins.
    pub fn set_video(&self, hooks: VideoHooks) {
        let _ = self.inner.video.set(hooks);
    }

    /// Connects the sound upload. The first call wins.
    pub fn set_sounds(&self, hooks: SoundHooks) {
        let _ = self.inner.sounds.set(hooks);
    }

    /// Connects the app icons. The first call wins.
    pub fn set_icons(&self, hooks: IconHooks) {
        let _ = self.inner.icons.set(hooks);
    }

    /// Connects the artwork folder. The first call wins.
    pub fn set_artwork(&self, hooks: ArtworkHooks) {
        let _ = self.inner.artwork.set(hooks);
    }

    pub(crate) fn artwork(&self) -> Option<&ArtworkHooks> {
        self.inner.artwork.get()
    }

    pub(crate) fn icons(&self) -> Option<&IconHooks> {
        self.inner.icons.get()
    }

    pub(crate) fn sounds(&self) -> Option<&SoundHooks> {
        self.inner.sounds.get()
    }

    pub(crate) fn video(&self) -> Option<&VideoHooks> {
        self.inner.video.get()
    }

    pub(crate) fn note_preview_request(&self) {
        match self.inner.last_preview_request.lock() {
            Ok(mut last) => *last = Some(Instant::now()),
            Err(poisoned) => *poisoned.into_inner() = Some(Instant::now()),
        }
    }

    /// True while a client polled `preview.jpg` in the last 2 seconds. The app renders preview
    /// frames only then.
    pub fn preview_wanted(&self) -> bool {
        let last = match self.inner.last_preview_request.lock() {
            Ok(last) => *last,
            Err(poisoned) => *poisoned.into_inner(),
        };
        last.is_some_and(|at| at.elapsed() < PREVIEW_WINDOW)
    }

    pub(crate) async fn register_image(&self, image: ImageInfo) -> Result<ImageInfo, String> {
        let Some(hooks) = self.video() else { return Err("video is not available".to_string()) };
        let (reply, outcome) = oneshot::channel();
        (hooks.submit_image)(ImageUpload { image, reply });
        match tokio::time::timeout(COMMAND_TIMEOUT, outcome).await {
            Ok(outcome) => outcome.unwrap_or_else(|_| Err("core is shutting down".to_string())),
            Err(_) => Err("core is busy".to_string()),
        }
    }

    pub(crate) async fn register_sound(&self, sound: Sound, clip: Arc<[f32]>) -> Result<Sound, String> {
        let Some(hooks) = self.sounds() else { return Err("sounds are not available".to_string()) };
        let (reply, outcome) = oneshot::channel();
        (hooks.submit_sound)(SoundUpload { sound, clip, reply });
        match tokio::time::timeout(COMMAND_TIMEOUT, outcome).await {
            Ok(outcome) => outcome.unwrap_or_else(|_| Err("core is shutting down".to_string())),
            Err(_) => Err("core is busy".to_string()),
        }
    }

    pub async fn execute(&self, command: Command) -> Result<(), String> {
        self.execute_as(None, command).await
    }

    pub(crate) async fn execute_as(&self, owner: Option<u64>, command: Command) -> Result<(), String> {
        let (reply, outcome) = oneshot::channel();
        (self.inner.submit)(Request { command, owner, reply });
        match tokio::time::timeout(COMMAND_TIMEOUT, outcome).await {
            Ok(outcome) => outcome.unwrap_or_else(|_| Err("core is shutting down".to_string())),
            Err(_) => Err("core is busy".to_string()),
        }
    }
}

/// One WebSocket connection. Dropping it, however the session ends, tells the core.
pub(crate) struct Connection {
    core: CoreHandle,
    pub(crate) id: u64,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(closed) = self.core.inner.closed.get() {
            closed(self.id);
        }
    }
}
