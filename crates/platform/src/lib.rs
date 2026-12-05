//! Platform traits (ADR-0001). The core is written against these; each OS has one crate that
//! implements them. Audio crosses the boundary as interleaved stereo `f32` blocks.

use std::path::PathBuf;
use std::sync::Arc;

use thiserror::Error;

pub use model::{BluetoothBattery, MediaAction, PlayerCapabilities};

pub mod gpu;
pub mod sync;
pub mod video;

/// Where the app keeps its files. The paths are the operating system's convention for the app.
pub trait Directories: Send + Sync {
    fn support(&self) -> PathBuf;

    /// Regenerable files such as app icons and cover art.
    fn cache(&self) -> PathBuf;

    fn logs(&self) -> PathBuf;
}

/// The main thread's event loop, which some system services need to keep their state current.
pub trait MainLoop: Send + Sync {
    /// Serves the loop on the calling thread until `request_stop` is called. Call it on the main thread.
    fn run(&self);

    /// Makes `run` return. Safe to call from any thread, and before `run` has started.
    fn request_stop(&self);
}

/// Channels per frame in every audio block that crosses these traits.
pub const CHANNELS: usize = 2;

/// Largest block an IO callback may hand over, in frames.
pub const MAX_BLOCK_FRAMES: usize = 16_384;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Failed(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub uid: String,
    pub name: String,
    /// "builtin", "usb", "bluetooth" (Classic and LE), "hdmi", "displayport", "airplay", "virtual",
    /// "aggregate", "continuity" (iPhone, wired or wireless), "thunderbolt", "pci", "firewire",
    /// "avb" or "other" (unknown).
    pub transport: String,
    pub is_virtual: bool,
    pub input_channels: u32,
    pub output_channels: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideDetails {
    pub channels: u32,
    /// Device latency plus safety offset, in frames. Add the buffer size for the full delay.
    pub latency_frames: u32,
    pub volume_control: bool,
    pub mute_control: bool,
    /// The selected data source, such as "Internal Speakers" or "Headphones".
    pub data_source: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriverDetails {
    pub bundle_id: String,
    pub name: Option<String>,
    /// The installed app the plug-in belongs to, as a bundle ID and a name.
    pub app: Option<(String, String)>,
}

/// What Core Audio says about one device, read once in a while and never on an audio thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceDetails {
    pub manufacturer: Option<String>,
    pub model_uid: Option<String>,
    pub nominal_rate: Option<f64>,
    /// The usual sample rates the device accepts, ascending, in Hz.
    pub rates: Vec<u32>,
    pub buffer_frames: Option<u32>,
    pub clock_domain: u32,
    /// The audio plug-in that provides the device, when it can be told.
    pub driver: Option<DriverDetails>,
    pub input: Option<SideDetails>,
    pub output: Option<SideDetails>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BluetoothDevice {
    /// Upper case, colon separated.
    pub address: String,
    pub name: String,
    pub connected: bool,
    /// "0x200F".
    pub product_id: Option<String>,
    /// "0x004C".
    pub vendor_id: Option<String>,
    pub firmware: Option<String>,
    /// "Headphones", "Mouse" and so on.
    pub minor_type: Option<String>,
    pub battery: BluetoothBattery,
}

/// What the engine needs to know to bridge a device to the master clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceTiming {
    /// Changes when the same UID comes back as a new device, so a replacement is noticed.
    pub device_id: u64,
    pub sample_rate: f64,
    pub buffer_frames: u32,
    /// Devices that report the same non-zero domain run on one clock and need no resampling.
    pub clock_domain: u32,
    /// Channels in the asked direction; zero means the device has no stream there.
    pub channels: u32,
}

impl DeviceTiming {
    pub fn same_clock(&self, other: &DeviceTiming) -> bool {
        self.clock_domain != 0 && self.clock_domain == other.clock_domain
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputLevel {
    /// The Core Audio scalar, 0.0 to 1.0, already a perceptual curve.
    pub volume: f32,
    pub muted: bool,
}

/// Receives audio from a device or tap. Runs on a real-time thread: it must not lock, allocate,
/// make syscalls or log.
pub type InputCallback = Box<dyn FnMut(&[f32]) + Send>;

/// Fills the buffer a device is about to play. Same real-time rules as `InputCallback`.
pub type OutputCallback = Box<dyn FnMut(&mut [f32]) + Send>;

/// Builds the callback of a tap once the tap's own timing is known, so the caller can size its
/// buffers for it. May fail, which cancels the tap.
pub type TapCallbackFactory<'a> = &'a mut dyn FnMut(DeviceTiming) -> Result<InputCallback>;

/// Fills the buffer a device is about to play, and is told the device's sample time of its first
/// frame. Same real-time rules as `InputCallback`.
pub type ClockedOutputCallback = Box<dyn FnMut(i64, &mut [f32]) + Send>;

/// Called from an arbitrary system thread when something changes. Must return quickly.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Memory the driver fills with audio and the core only reads (ADR-0029). The bytes change
/// while the core reads them, so they are only read with atomic loads.
pub trait SharedRegion: Send + Sync {
    /// The first byte, aligned to at least 8 bytes. Valid for `len` bytes until the region drops.
    fn as_ptr(&self) -> *const u8;

    fn len(&self) -> usize;
}

pub struct SharedAudio {
    /// The name the object was created under. The next `open_shared_audio` passes it back as
    /// `previous`, so the driver can remove it if it is still there.
    pub name: String,
    pub region: Box<dyn SharedRegion>,
}

/// A running stream. Dropping it stops the IO.
pub trait AudioStream: Send {
    /// Discontinuities seen by the IO callback so far.
    fn xruns(&self) -> u64 {
        0
    }
}

/// A registered notification. Dropping it unregisters.
pub trait Subscription: Send {}

pub trait Bluetooth: Send + Sync {
    /// The paired devices from the last good read of the system report. Never waits.
    fn paired(&self) -> Vec<BluetoothDevice>;

    /// Asks for a fresh read of the report in the background. Returns at once.
    fn refresh(&self);

    /// Opens a connection to a paired device, given its address ("0A:1B:2C:3D:4E:51"). Blocks
    /// until the device answers or the system gives up, so never call it on the audio or control
    /// threads.
    fn connect(&self, address: &str) -> Result<()>;
}

/// For platforms without Bluetooth support: no device is paired and none can be connected.
pub struct NoBluetooth;

impl Bluetooth for NoBluetooth {
    fn paired(&self) -> Vec<BluetoothDevice> {
        Vec::new()
    }

    fn refresh(&self) {}

    fn connect(&self, _address: &str) -> Result<()> {
        Err(PlatformError::Failed("connecting Bluetooth devices is not supported here".to_string()))
    }
}

pub trait AudioDevices: Send + Sync {
    /// Visible devices with at least one stream.
    fn list(&self) -> Vec<DeviceInfo>;

    /// `None` when no device has this UID.
    fn timing(&self, uid: &str, direction: Direction) -> Option<DeviceTiming>;

    fn watch(&self, notify: Notify) -> Result<Box<dyn Subscription>>;

    /// True when some process has IO running on the device. Meant for the app's visible virtual
    /// devices, which the app itself never opens (it uses their hidden feed devices), so it means
    /// that another app is using them. False when no device has this UID.
    fn is_running_somewhere(&self, uid: &str) -> bool;

    /// The system's ID for the device, `None` when no device has this UID. It changes when the
    /// audio service restarts and the devices come back.
    fn device_id(&self, uid: &str) -> Option<u64> {
        self.timing(uid, Direction::Output).map(|t| t.device_id)
    }

    /// Notifies when any of these devices starts or stops running somewhere. The listeners belong
    /// to the IDs the devices have now and stop working when an ID changes, so callers listen
    /// again when `device_id` changes. Devices that are not there yet are skipped, so callers
    /// also check `is_running_somewhere` now and then.
    fn watch_running(&self, uids: &[String], notify: Notify) -> Result<Box<dyn Subscription>>;

    fn details(&self, _uid: &str) -> Option<DeviceDetails> {
        None
    }

    /// Volume and mute of the device's output. `None` when no device has this UID or it has no
    /// output volume control (a driver installed before the control existed).
    fn output_level(&self, _uid: &str) -> Option<OutputLevel> {
        None
    }

    /// Sets the output volume and mute. A device without a mute control only takes the volume.
    fn set_output_level(&self, _uid: &str, _level: OutputLevel) -> Result<()> {
        Err(PlatformError::Failed("output volume is not supported here".to_string()))
    }

    /// Notifies when the output volume or mute changes, also when `set_output_level` made the change.
    fn watch_output_level(&self, _uid: &str, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Err(PlatformError::Failed("output volume is not supported here".to_string()))
    }

    /// UID of the device macOS plays alert and interface sounds on ("Play sound effects through"),
    /// which is separate from the default output. `None` when there is none.
    fn system_sounds_device(&self) -> Option<String> {
        None
    }

    fn set_system_sounds_device(&self, _uid: &str) -> Result<()> {
        Err(PlatformError::Failed("choosing the system sounds device is not supported here".to_string()))
    }

    /// Notifies when the system sounds device changes, also when `set_system_sounds_device` made the change.
    fn watch_system_sounds_device(&self, _notify: Notify) -> Result<Box<dyn Subscription>> {
        Err(PlatformError::Failed("choosing the system sounds device is not supported here".to_string()))
    }

    /// True when the driver that owns the device can publish the System and Alerts audio in shared
    /// memory (an older driver cannot). Checked against any device of the driver.
    fn shared_audio_supported(&self, _uid: &str) -> bool {
        false
    }

    /// A value the driver picked when it started, which differs for every run of the driver, so
    /// a restart is noticed even when its devices keep their IDs. `None` when the driver has none.
    fn shared_audio_nonce(&self, _uid: &str) -> Option<String> {
        None
    }

    /// Gives the driver of the device a fresh name that only the core and the driver know, waits
    /// for the driver to create the object and maps it read-only. `previous` is the name of an
    /// earlier run, which the driver removes if it is still there. Never call it on a real-time
    /// or control thread.
    fn open_shared_audio(&self, _uid: &str, _previous: Option<&str>) -> Result<SharedAudio> {
        Err(PlatformError::Failed("shared audio is not supported here".to_string()))
    }

    fn open_input(&self, uid: &str, callback: InputCallback) -> Result<Box<dyn AudioStream>>;

    fn open_output(&self, uid: &str, callback: OutputCallback) -> Result<Box<dyn AudioStream>>;

    /// Same as `open_output`, and the callback also gets the device's sample time of the buffer's
    /// first frame. The driver's devices share one clock, so a time here is a time on the
    /// driver's other devices too. The default counts the frames served, starting at zero.
    fn open_clocked_output(&self, uid: &str, mut callback: ClockedOutputCallback) -> Result<Box<dyn AudioStream>> {
        let mut next = 0_i64;
        self.open_output(
            uid,
            Box::new(move |out| {
                callback(next, out);
                next += (out.len() / CHANNELS) as i64;
            }),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioApp {
    pub bundle_id: String,
    pub name: String,
    pub pid: u32,
}

/// The audio of an app's processes being read. Dropping it stops the reading; the tap that
/// produced it stays.
pub trait TapStream: AudioStream {
    fn timing(&self) -> DeviceTiming;
}

/// A process tap. While it exists the processes' sound is removed from their normal output, so
/// they are heard only through whatever reads the tap. Holding it reads nothing.
pub trait AppTap: Send {
    /// Processes the tap was built for. When `AppAudioTap::processes_of` returns a different
    /// set, the tap must be rebuilt.
    fn processes(&self) -> &[u32];

    /// Starts reading the tap. Reading is what the system shows as audio capture, so callers
    /// do it only while the sound has somewhere to go.
    fn capture(&self, make_callback: TapCallbackFactory<'_>) -> Result<Box<dyn TapStream>>;
}

pub trait AppAudioTap: Send + Sync {
    fn running_apps(&self) -> Vec<AudioApp>;

    /// Process ids of the running processes of these bundle IDs (helper processes included).
    fn processes_of(&self, bundle_ids: &[String]) -> Vec<u32>;

    fn is_outputting(&self, bundle_ids: &[String]) -> bool;

    fn outputting_apps(&self) -> Vec<AudioApp> {
        self.running_apps().into_iter().filter(|app| self.is_outputting(std::slice::from_ref(&app.bundle_id))).collect()
    }

    /// Limits what `watch` reports about sound to the processes of these bundle IDs (the apps
    /// routed to a channel). Called again whenever the routing or the processes may have changed.
    fn follow_apps(&self, bundle_ids: &[String]);

    /// Notifies when the set of audio processes changes (an app starts or quits) and when a
    /// followed process starts or stops playing sound (see `follow_apps`). Callers also look now
    /// and then.
    fn watch(&self, notify: Notify) -> Result<Box<dyn Subscription>>;

    /// Taps the running processes of these bundle IDs and removes their sound from the normal
    /// output for as long as the tap exists.
    fn start_tap(&self, bundle_ids: &[String]) -> Result<Box<dyn AppTap>>;
}

pub trait AppIcons: Send + Sync {
    /// Build and short version of the installed app, or none when no app has this bundle ID.
    /// A different value means the icon may have changed.
    fn version(&self, bundle_id: &str) -> Option<String>;

    /// The app's icon as a PNG of `size` by `size` pixels, or none when no app has this bundle ID.
    fn png(&self, bundle_id: &str, size: u32) -> Option<Vec<u8>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerEvent {
    WillSleep,
    DidWake,
}

pub trait SystemIntegration: Send + Sync {
    fn watch_power(&self, notify: Arc<dyn Fn(PowerEvent) + Send + Sync>) -> Result<Box<dyn Subscription>>;
}

/// Rate of the audio an `AudioDecoder` returns, the engine's rate (ADR-0004).
pub const DECODED_SAMPLE_RATE: u32 = 48_000;

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAudio {
    /// Interleaved stereo at `DECODED_SAMPLE_RATE`.
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    pub fn frames(&self) -> usize {
        self.samples.len() / CHANNELS
    }
}

/// Reads a whole audio file into memory. Runs off the IO thread and may take a moment.
pub trait AudioDecoder: Send + Sync {
    /// Decodes the file to stereo at `DECODED_SAMPLE_RATE`. Fails when the format is not
    /// supported or the clip is longer than `max_frames` frames at that rate.
    fn decode(&self, path: &std::path::Path, max_frames: usize) -> Result<DecodedAudio>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaProblem {
    JavascriptOff,
    NotAllowed,
    /// The user has not been asked yet: the app never asked macOS for this app (ADR-0031).
    NotAsked,
    /// The tab or player an action meant is no longer there (a tab was closed or moved).
    Gone,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaOutcome {
    Done,
    Nothing,
    Problem(MediaProblem),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaReport {
    pub bundle_id: String,
    pub name: String,
    pub outcome: MediaOutcome,
}

pub trait SoundAttribution: Send + Sync {
    /// True for an app whose sound the audio system does not attribute to it (Safari plays
    /// through system WebKit helpers), so "making sound now" is never known for it.
    fn sound_unattributed(&self, _bundle_id: &str) -> bool {
        false
    }
}

/// Pauses and resumes media in the music apps and browsers that are running (ADR-0026). Both
/// calls block for up to a few seconds while apps answer: never call them from the control
/// thread or the audio thread.
pub trait PauseMedia: SoundAttribution {
    /// Pauses what plays. One report per supported app that is running. `playing` lists the
    /// bundle IDs seen making sound; the platform may ask the user for permission only for those.
    fn pause(&self, playing: &[String]) -> Vec<MediaReport>;

    fn resume(&self, bundle_ids: &[String]) -> Vec<MediaReport>;

}

/// Reads and controls what the music apps and browsers play (ADR-0031). The calls block for up to
/// a few seconds: same rule as `PauseMedia`.
pub trait NowPlaying: SoundAttribution {
    /// What the running music apps and browser tabs are playing. Asks only apps the user already
    /// allowed and never shows a permission prompt. An app that refuses is listed as one entry
    /// with a `hint`. Artwork the platform has to save goes in `artwork_dir`.
    fn snapshot(&self, artwork_dir: &std::path::Path) -> NowPlayingSnapshot;

    /// Asks macOS for permission to control the app, with the Automation prompt, and waits for the
    /// answer. Only for an explicit user action (`allowMediaAccess`): it blocks until the user answers.
    fn allow_access(&self, bundle_id: &str) -> std::result::Result<(), MediaProblem>;

    /// Sends one action to a player of the last snapshot. `value` is required by `Seek` (seconds),
    /// `SetVolume` (0 to 1), `SetMuted` (1 or 0), `Skip` (signed seconds) and `SetRate`.
    fn control(&self, player: &str, action: MediaAction, value: Option<f64>) -> std::result::Result<(), MediaProblem>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerKind {
    Music,
    Spotify,
    Browser,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Artwork {
    Url(String),
    /// A file the platform wrote to the artwork folder: its id is the file name without the extension.
    Cached(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerInfo {
    /// Stable between snapshots while the player exists, and the handle `NowPlaying::control` takes.
    pub id: String,
    pub kind: PlayerKind,
    pub bundle_id: String,
    pub app_name: String,
    /// The track, or the tab's title for a page without media session data.
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub host: Option<String>,
    pub artwork: Option<Artwork>,
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    /// Seconds, none for a live stream or when unknown.
    pub duration: Option<f64>,
    pub rate: f64,
    /// 0 to 1, when the player reports it.
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    pub capabilities: PlayerCapabilities,
    /// Set on an entry that stands for a whole app that could not be asked.
    pub hint: Option<MediaProblem>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlayingSnapshot {
    pub players: Vec<PlayerInfo>,
    /// Apps whose answer failed or timed out and are still inside the grace period that keeps their
    /// last players. They have no players now, but that does not mean they play nothing.
    pub unsettled: Vec<String>,
}
