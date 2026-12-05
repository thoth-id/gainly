use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayerSource {
    Music,
    Spotify,
    Browser,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayerState {
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerCapabilities {
    pub play: bool,
    pub pause: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
    /// `setVolume`: the page's own volume, attenuation only.
    pub volume: bool,
    pub mute: bool,
    pub skip: bool,
    pub rate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayerHint {
    JavascriptOff,
    NotAllowed,
    /// The app has not asked macOS yet: `allowMediaAccess` shows the prompt.
    NotAsked,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Player {
    pub id: String,
    pub source: PlayerSource,
    pub bundle_id: String,
    pub app_name: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub host: Option<String>,
    /// `/artwork/<id>` served by the core, or an `https` address.
    pub artwork_url: Option<String>,
    pub state: PlayerState,
    /// Seconds into the track when `updated_at` was taken.
    pub position: f64,
    /// Seconds. None for a live stream or when unknown.
    pub duration: Option<f64>,
    /// Playback speed: 0 stands still, 1 is normal.
    pub rate: f64,
    /// The player's own volume, 0 to 1, when it can be read.
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    pub channel: Option<String>,
    pub capabilities: PlayerCapabilities,
    pub hint: Option<PlayerHint>,
}

/// What plays now (ADR-0031). Runtime only: never stored. Filled while a client watches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NowPlaying {
    pub watching: bool,
    pub players: Vec<Player>,
    /// When the players were read, in milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub updated_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MediaAction {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
    SetVolume,
    SetMuted,
    Skip,
    SetRate,
}

impl MediaAction {
    pub(crate) fn allowed_by(self, capabilities: &PlayerCapabilities) -> bool {
        match self {
            MediaAction::Play => capabilities.play,
            MediaAction::Pause => capabilities.pause,
            MediaAction::Next => capabilities.next,
            MediaAction::Previous => capabilities.previous,
            MediaAction::Seek => capabilities.seek,
            MediaAction::SetVolume => capabilities.volume,
            MediaAction::SetMuted => capabilities.mute,
            MediaAction::Skip => capabilities.skip,
            MediaAction::SetRate => capabilities.rate,
        }
    }
}
