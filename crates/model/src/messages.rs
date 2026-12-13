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

/// What one effect publishes. Silence is -120 dBFS.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EffectMeters {
    /// Peak L and R of the effect's output, before the next effect.
    pub peak: [f32; 2],
    /// How far the limiter of a gain effect pulled the level down since the last meters, in dB
    /// (0 when it did not act). Only on gain effects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limiter_reduction_db: Option<f32>,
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
    /// Per effect id, the level after the effect and, for gain, its limiter (ADR-0042).
    #[serde(default)]
    pub effects: HashMap<String, EffectMeters>,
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
