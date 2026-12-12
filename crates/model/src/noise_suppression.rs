use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Strength a fresh install starts with. 0.7 cuts steady noise by about 44 dB and keeps speech
/// natural; the top of the range removes more but starts to dull the voice.
pub const DEFAULT_NOISE_STRENGTH: f32 = 0.7;

fn default_strength() -> f32 {
    DEFAULT_NOISE_STRENGTH
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NoiseState {
    #[default]
    Off,
    /// Wanted, but the model is loading or the first cleaned audio has not arrived.
    Loading,
    Active,
    Failed,
}

/// Noise suppression on the mic (ADR-0040).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NoiseSuppression {
    /// Stored.
    #[serde(default)]
    pub enabled: bool,
    /// From 0 (light) to 1 (strongest). Stored.
    #[serde(default = "default_strength")]
    pub strength: f32,
    /// Runtime only: never stored.
    #[serde(default)]
    pub state: NoiseState,
    /// Delay the cleaned mic has now, in milliseconds. Zero unless active. Runtime only.
    #[serde(default)]
    pub latency_ms: u32,
    /// Frames played dry because the worker was late, since the app started. Runtime only.
    #[serde(default)]
    #[ts(type = "number")]
    pub misses: u64,
}

impl Default for NoiseSuppression {
    fn default() -> NoiseSuppression {
        NoiseSuppression { enabled: false, strength: DEFAULT_NOISE_STRENGTH, state: NoiseState::Off, latency_ms: 0, misses: 0 }
    }
}
