use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DiscordStatus {
    #[default]
    Off,
    Connecting,
    /// Discord has not been asked for access yet, or refused it: `connectDiscord` asks.
    NeedsAuthorization,
    Connected,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiscordDevice {
    pub id: String,
    pub name: String,
}

/// The Discord app's voice settings, read over its local RPC (ADR-0035). Runtime only: never
/// stored. The application's secrets and tokens are not here either.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Discord {
    pub status: DiscordStatus,
    /// A reason for `error`, or a hint for the other statuses.
    pub message: Option<String>,
    /// A client ID and secret are stored.
    pub configured: bool,
    pub input_id: Option<String>,
    pub output_id: Option<String>,
    pub input_devices: Vec<DiscordDevice>,
    pub output_devices: Vec<DiscordDevice>,
    pub mute: bool,
    pub deaf: bool,
}
