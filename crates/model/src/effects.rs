//! Effect chains on channels (ADR-0042): the data, the limits and the rules of the commands.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::CommandError;
use crate::state::{Channel, ChannelKind, MIC_CHANNEL_ID, State};

/// Effects one channel can hold.
pub const MAX_EFFECTS_PER_CHANNEL: usize = 4;
/// Noise suppression effects across all channels: each runs its own worker thread.
pub const MAX_NOISE_SUPPRESSION: usize = 3;
/// Top of the gain range, in dB.
pub const MAX_GAIN_DB: f32 = 20.0;
/// Strength a new noise suppression effect starts with. 0.7 cuts steady noise by about 44 dB and
/// keeps speech natural; the top of the range removes more but starts to dull the voice.
pub const DEFAULT_NOISE_STRENGTH: f32 = 0.7;

/// Ids of the effects the Mic starts with, and gets when an older file is migrated.
const MIC_NOISE_ID: &str = "mic-noise-suppression";
const MIC_GAIN_ID: &str = "mic-gain";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum EffectKind {
    NoiseSuppression,
    /// Makeup gain with the always-on -1 dBFS limiter of ADR-0041.
    Gain,
}

/// The settings of an effect. Which one it is must match the effect's kind.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum EffectParams {
    /// From 0 (light) to 1 (strongest).
    NoiseSuppression { strength: f32 },
    /// From 0 to 20 dB.
    Gain { db: f32 },
}

impl EffectParams {
    pub fn kind(&self) -> EffectKind {
        match self {
            EffectParams::NoiseSuppression { .. } => EffectKind::NoiseSuppression,
            EffectParams::Gain { .. } => EffectKind::Gain,
        }
    }

    pub fn default_for(kind: EffectKind) -> EffectParams {
        match kind {
            EffectKind::NoiseSuppression => EffectParams::NoiseSuppression { strength: DEFAULT_NOISE_STRENGTH },
            EffectKind::Gain => EffectParams::Gain { db: 0.0 },
        }
    }

    pub(crate) fn checked(self) -> Result<EffectParams, CommandError> {
        match self {
            EffectParams::NoiseSuppression { strength } if !(strength.is_finite() && (0.0..=1.0).contains(&strength)) => {
                Err(CommandError::OutOfRange("strength"))
            }
            EffectParams::Gain { db } if !(db.is_finite() && (0.0..=MAX_GAIN_DB).contains(&db)) => Err(CommandError::OutOfRange("db")),
            params => Ok(params),
        }
    }

    /// Stored values are repaired instead of refused: a value out of range is clamped and one that
    /// is not a number goes back to the default.
    fn repaired(self) -> EffectParams {
        match self {
            EffectParams::NoiseSuppression { strength } => {
                EffectParams::NoiseSuppression { strength: if strength.is_finite() { strength.clamp(0.0, 1.0) } else { DEFAULT_NOISE_STRENGTH } }
            }
            EffectParams::Gain { db } => EffectParams::Gain { db: if db.is_finite() { db.clamp(0.0, MAX_GAIN_DB) } else { 0.0 } },
        }
    }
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

/// How a noise suppression effect is doing (ADR-0040).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EffectStatus {
    pub state: NoiseState,
    /// Delay the cleaned signal has now, in milliseconds. Zero unless active.
    pub latency_ms: u32,
    /// Frames played dry because the worker was late, since the app started.
    #[ts(type = "number")]
    pub misses: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Effect {
    /// Created by the core and stable across moves.
    pub id: String,
    pub kind: EffectKind,
    pub enabled: bool,
    pub params: EffectParams,
    /// Only on noise suppression. Runtime only: never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<EffectStatus>,
}

impl Effect {
    pub(crate) fn new(id: String, kind: EffectKind, enabled: bool, params: EffectParams) -> Effect {
        Effect { id, kind, enabled, params, status: None }
    }

    pub(crate) fn fresh(kind: EffectKind) -> Effect {
        Effect::new(uuid::Uuid::new_v4().simple().to_string(), kind, true, EffectParams::default_for(kind))
    }

    /// The dB the engine applies: 0 while the gain is switched off.
    pub fn effective_gain_db(&self) -> f32 {
        match self.params {
            EffectParams::Gain { db } if self.enabled => db,
            _ => 0.0,
        }
    }
}

/// What the Mic starts with: noise suppression off, and a gain of 0 dB, which keeps the limiter on.
pub(crate) fn default_mic_chain() -> Vec<Effect> {
    mic_chain(false, DEFAULT_NOISE_STRENGTH, 0.0, true)
}

/// The Mic chain of a file older than state version 11, from the values it stored.
pub(crate) fn mic_chain(noise_enabled: bool, strength: f32, gain_db: f32, gain_enabled: bool) -> Vec<Effect> {
    let noise = EffectParams::NoiseSuppression { strength }.repaired();
    let gain = EffectParams::Gain { db: gain_db }.repaired();
    vec![
        Effect::new(MIC_NOISE_ID.to_string(), EffectKind::NoiseSuppression, noise_enabled, noise),
        Effect::new(MIC_GAIN_ID.to_string(), EffectKind::Gain, gain_enabled, gain),
    ]
}

/// Cleans the chains of a stored file: unique ids, params that match the kind and are in range,
/// the limits, and no runtime status.
pub(crate) fn clean_chains(channels: &mut [Channel]) {
    let mut seen = HashSet::new();
    let mut noise = 0;
    for channel in channels {
        let stored = std::mem::take(&mut channel.effects);
        for effect in stored {
            if channel.effects.len() == MAX_EFFECTS_PER_CHANNEL || effect.params.kind() != effect.kind || !seen.insert(effect.id.clone()) {
                continue;
            }
            if effect.kind == EffectKind::NoiseSuppression {
                if noise == MAX_NOISE_SUPPRESSION {
                    continue;
                }
                noise += 1;
            }
            channel.effects.push(Effect { params: effect.params.repaired(), status: None, ..effect });
        }
    }
}

impl State {
    pub fn noise_suppression_count(&self) -> usize {
        self.channels.iter().flat_map(|c| &c.effects).filter(|e| e.kind == EffectKind::NoiseSuppression).count()
    }

    /// The channel and position of an effect.
    pub fn find_effect(&self, id: &str) -> Option<(&Channel, usize)> {
        self.channels.iter().find_map(|c| c.effects.iter().position(|e| e.id == id).map(|i| (c, i)))
    }

    fn mic_effects_mut(&mut self) -> Option<&mut Vec<Effect>> {
        self.channels.iter_mut().find(|c| c.kind == ChannelKind::Mic && c.id == MIC_CHANNEL_ID).map(|c| &mut c.effects)
    }

    fn check_can_add(&self, chain_len: usize, kind: EffectKind) -> Result<(), CommandError> {
        if chain_len >= MAX_EFFECTS_PER_CHANNEL {
            return Err(CommandError::TooManyEffects);
        }
        if kind == EffectKind::NoiseSuppression && self.noise_suppression_count() >= MAX_NOISE_SUPPRESSION {
            return Err(CommandError::TooManyNoiseSuppression);
        }
        Ok(())
    }
}

fn channel_index(state: &State, id: &str) -> Result<usize, CommandError> {
    state.channels.iter().position(|c| c.id == id).ok_or_else(|| CommandError::UnknownChannel(id.to_string()))
}

fn effect_position(state: &State, id: &str) -> Result<(usize, usize), CommandError> {
    state
        .channels
        .iter()
        .enumerate()
        .find_map(|(c, channel)| channel.effects.iter().position(|e| e.id == id).map(|e| (c, e)))
        .ok_or_else(|| CommandError::UnknownEffect(id.to_string()))
}

pub(crate) fn add_effect(state: &mut State, channel: &str, kind: EffectKind, index: Option<usize>) -> Result<(), CommandError> {
    let at = channel_index(state, channel)?;
    let len = state.channels[at].effects.len();
    let index = index.unwrap_or(len);
    if index > len {
        return Err(CommandError::OutOfRange("index"));
    }
    if state.channels[at].effects.iter().any(|e| e.kind == kind) {
        return Err(CommandError::EffectKindTaken);
    }
    state.check_can_add(len, kind)?;
    state.channels[at].effects.insert(index, Effect::fresh(kind));
    Ok(())
}

pub(crate) fn remove_effect(state: &mut State, effect: &str) -> Result<(), CommandError> {
    let (channel, index) = effect_position(state, effect)?;
    state.channels[channel].effects.remove(index);
    Ok(())
}

pub(crate) fn move_effect(state: &mut State, effect: &str, channel: Option<&str>, index: usize) -> Result<(), CommandError> {
    let (from_channel, from) = effect_position(state, effect)?;
    let kind = state.channels[from_channel].effects[from].kind;
    let to_channel = match channel {
        Some(id) => channel_index(state, id)?,
        None => from_channel,
    };
    let target_len = state.channels[to_channel].effects.len();
    if to_channel == from_channel {
        if index >= target_len {
            return Err(CommandError::OutOfRange("index"));
        }
    } else {
        if index > target_len {
            return Err(CommandError::OutOfRange("index"));
        }
        if state.channels[to_channel].effects.iter().any(|e| e.kind == kind) {
            return Err(CommandError::EffectKindTaken);
        }
        if target_len >= MAX_EFFECTS_PER_CHANNEL {
            return Err(CommandError::TooManyEffects);
        }
    }
    let moved = state.channels[from_channel].effects.remove(from);
    state.channels[to_channel].effects.insert(index, moved);
    Ok(())
}

pub(crate) fn set_effect(state: &mut State, effect: &str, enabled: Option<bool>, params: Option<EffectParams>) -> Result<(), CommandError> {
    let (channel, index) = effect_position(state, effect)?;
    let target = &mut state.channels[channel].effects[index];
    let params = params.map(EffectParams::checked).transpose()?;
    if params.is_some_and(|p| p.kind() != target.kind) {
        return Err(CommandError::EffectKindMismatch);
    }
    if let Some(enabled) = enabled {
        target.enabled = enabled;
    }
    if let Some(params) = params {
        target.params = params;
    }
    Ok(())
}

/// `setNoiseSuppression`: acts on the first noise suppression effect of the Mic chain and adds
/// one at the start when there is none, switched off unless `enabled` says otherwise, as the
/// setting always was. Turning it off when there is none changes nothing.
pub(crate) fn set_mic_noise_suppression(state: &mut State, enabled: Option<bool>, strength: Option<f32>) -> Result<(), CommandError> {
    let params = strength.map(|strength| EffectParams::NoiseSuppression { strength }.checked()).transpose()?;
    set_mic_effect(state, EffectKind::NoiseSuppression, 0, enabled, params)
}

/// `setMicGain`: the same for the first gain effect, added at the end of the Mic chain.
pub(crate) fn set_mic_gain(state: &mut State, db: Option<f32>, enabled: Option<bool>) -> Result<(), CommandError> {
    let params = db.map(|db| EffectParams::Gain { db }.checked()).transpose()?;
    set_mic_effect(state, EffectKind::Gain, usize::MAX, enabled, params)
}

fn set_mic_effect(state: &mut State, kind: EffectKind, index: usize, enabled: Option<bool>, params: Option<EffectParams>) -> Result<(), CommandError> {
    let Some(chain) = state.mic_effects_mut() else { return Ok(()) };
    let existing = chain.iter().position(|e| e.kind == kind);
    let position = match existing {
        Some(position) => position,
        None if enabled == Some(false) && params.is_none() => return Ok(()),
        None => {
            let len = chain.len();
            state.check_can_add(len, kind)?;
            let position = index.min(len);
            let mut added = Effect::fresh(kind);
            added.enabled = enabled.unwrap_or(false);
            let Some(chain) = state.mic_effects_mut() else { return Ok(()) };
            chain.insert(position, added);
            position
        }
    };
    let Some(chain) = state.mic_effects_mut() else { return Ok(()) };
    let effect = &mut chain[position];
    if let Some(enabled) = enabled {
        effect.enabled = enabled;
    }
    if let Some(params) = params {
        effect.params = params;
    }
    Ok(())
}
