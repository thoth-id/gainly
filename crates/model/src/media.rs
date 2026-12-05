use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How an app was silenced by "Pause media".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PauseHow {
    Paused,
    /// The app's channel was muted in the mixes (ADR-0026).
    Muted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PausedMedia {
    pub bundle_id: String,
    pub name: String,
    pub how: PauseHow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SkipReason {
    /// The browser refuses page scripts from Apple Events.
    JavascriptOff,
    /// The user did not allow the app to control the app (Automation).
    NotAllowed,
    /// The app plays sound but is not on a channel, so it cannot be muted either.
    NotRouted,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SkippedMedia {
    pub bundle_id: String,
    pub name: String,
    pub reason: SkipReason,
}

/// What "Pause media" did and could not do. Runtime only: never stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaPause {
    pub paused: Vec<PausedMedia>,
    pub skipped: Vec<SkippedMedia>,
}
