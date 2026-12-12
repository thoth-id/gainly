use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Command;
use crate::sound::Sound;
use crate::state::State;
use crate::video::ImageInfo;

pub const PROTOCOL_VERSION: u32 = 1;

/// Peak L and R in dBFS, silence as -120.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MixMeters {
    pub personal: [f32; 2],
    pub chat: [f32; 2],
    pub stream: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Meters {
    pub channels: HashMap<String, [f32; 2]>,
    pub mixes: MixMeters,
    /// Per channel, the level after each send fader (input peak times the send gain).
    #[serde(default)]
    pub sends: HashMap<String, MixMeters>,
    /// How far each playing sound is in its clip, 0.0 to 1.0.
    #[serde(default)]
    pub sounds: HashMap<String, f32>,
    /// The Mic level right after noise suppression, before the gain. Only present while the
    /// suppression is active (ADR-0040).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mic_denoised: Option<[f32; 2]>,
    /// The Mic level after noise suppression, gain and limiter, before the faders. Only present
    /// while the suppression is active or the effective mic gain is above 0 dB (ADR-0040, ADR-0041).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mic_processed: Option<[f32; 2]>,
    /// How far the mic limiter pulled the level down since the last meters, in dB (0 when it did
    /// not act). Present with `mic_processed` (ADR-0041).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mic_limiter_reduction_db: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ServerMessage {
    Hello { protocol: u32, product: String },
    State { state: State },
    Meters { meters: Meters },
    Result {
        id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ClientMessage {
    Command { id: String, command: Command },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommandResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImageUploadResponse {
    pub ok: bool,
    pub image: ImageInfo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SoundUploadResponse {
    pub ok: bool,
    pub sound: Sound,
}
