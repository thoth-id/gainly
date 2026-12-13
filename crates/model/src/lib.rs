//! State, commands and persistence of the app. Pure data and rules: no audio, no IO beyond the
//! state file. The wire format is `docs/protocol.md`.

mod appearance;
mod command;
mod devices;
mod effects;
mod discord;
mod hardware;
mod media;
mod messages;
mod now_playing;
mod persist;
mod sound;
mod state;
mod talk;
mod video;
mod video_command;

pub use appearance::{Appearance, ColorId, IconId};
pub use command::{Command, CommandError, DeviceRole, MAX_CHANNELS, apply};
pub use devices::MAX_REMEMBERED;
pub use effects::{
    DEFAULT_NOISE_STRENGTH, Effect, EffectKind, EffectParams, EffectStatus, MAX_EFFECTS_PER_CHANNEL, MAX_GAIN_DB, MAX_NOISE_SUPPRESSION, NoiseState,
};
pub use discord::{Discord, DiscordDevice, DiscordStatus};
pub use hardware::{HardwareLevel, HardwareVolume, PlayingChannel, choose_target};
pub use media::{MediaPause, PauseHow, PausedMedia, SkipReason, SkippedMedia};
pub use messages::{
    ClientMessage, CommandResponse, EffectMeters, ImageUploadResponse, Meters, MixMeters, PROTOCOL_VERSION, ServerMessage, SoundUploadResponse,
};
pub use now_playing::{MediaAction, NowPlaying, Player, PlayerCapabilities, PlayerHint, PlayerSource, PlayerState};
pub use persist::{LoadOutcome, LoadSource, STATE_VERSION, StateStore};
pub use sound::{
    MAX_CATEGORY_CHARS, MAX_SOUND_MS, MAX_SOUNDS, SOUND_EXTENSIONS, Sound, SoundMode, is_single_emoji, new_sound_id,
    sound_file_is_valid,
};
pub use state::{
    AppOverride, BluetoothBattery, BluetoothInfo, CaptureReason, CaptureStatus, Channel, ChannelKind, Device, DeviceCreator, DeviceDirection, DeviceInfo, DeviceSide, Devices, EngineStatus, Listen, MIC_CHANNEL_ID, MicStatus, Mix, MixId, OwnDevice,
    RunningApp, Selection, Send, Sends, State,
};
pub use talk::{ActiveTalk, Privacy, Talk, TalkTarget};
pub use video::{
    BUILTIN_BRB_IMAGE_ID, Canvas, CameraSettings, ColorSettings, Crop, DisplayInfo, DisplaySettings, Fit, ImageInfo,
    ImageSettings, Layer, MAX_IMAGES, NewSource, OutputWindow, Permission, Permissions, Rect, Scene, Source, SourceKind,
    SourceRuntime, SourceSettings, SourceStatus, VideoDevice, VideoReason, VideoRuntime, VideoState, WindowInfo, WindowSettings, builtin_brb_image, new_image_id,
};
pub use video_command::{PermissionKind, VideoCommand};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod device_tests;

#[cfg(test)]
mod sound_tests;

#[cfg(test)]
mod now_playing_tests;

#[cfg(test)]
mod discord_tests;

#[cfg(test)]
mod effect_tests;

#[cfg(test)]
mod talk_tests;

#[cfg(test)]
mod video_tests;
