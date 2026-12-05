//! What the Mac's volume keys, the menu bar slider and the AirPods volume control (ADR-0024).
//! Virtual Output reports a volume and a mute; the core writes them into the model as the
//! headphone level or as the Personal send of the app that is playing.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::state::{ChannelKind, MixId, State};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HardwareVolume {
    /// The Personal master volume and mute, which is the headphone level (ADR-0020).
    #[default]
    Headphones,
    /// The Personal send of the channel whose app started playing last. Headphones while no app
    /// that is routed to a channel plays.
    PlayingApp,
}

/// Volume (0 to 1, the same scale as the mixer's faders) and mute of the hardware control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HardwareLevel {
    pub volume: f32,
    pub muted: bool,
}

/// A channel with an app that plays sound now. `since` grows with the time it started: the app
/// that started last has the highest value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayingChannel {
    pub channel_id: String,
    pub since: u64,
}

/// The channel the controls act on: the app channel that started playing last. `None` in the
/// Headphones mode and while no app channel plays. Equal starts go to the channel that comes
/// first in the channel list.
pub fn choose_target(state: &State, playing: &[PlayingChannel]) -> Option<String> {
    if state.hardware_volume != HardwareVolume::PlayingApp {
        return None;
    }
    let position = |id: &str| state.channels.iter().position(|c| c.id == id);
    playing
        .iter()
        .filter(|p| state.channel(&p.channel_id).is_some_and(|c| c.kind == ChannelKind::App))
        .max_by_key(|p| (p.since, std::cmp::Reverse(position(&p.channel_id))))
        .map(|p| p.channel_id.clone())
}

impl State {
    fn hardware_channel(&self) -> Option<usize> {
        let id = self.hardware_target.as_deref()?;
        self.channels.iter().position(|c| c.id == id && c.kind == ChannelKind::App)
    }

    /// What the hardware slider and mute should show: the target's Personal send, or the Personal master.
    pub fn hardware_level(&self) -> HardwareLevel {
        match self.hardware_channel() {
            Some(index) => {
                let send = self.channels[index].sends.personal;
                HardwareLevel { volume: send.volume, muted: send.muted }
            }
            None => {
                let master = self.mix(MixId::Personal);
                HardwareLevel { volume: master.volume, muted: master.muted }
            }
        }
    }

    pub fn set_personal_master_volume(&mut self, volume: f32) {
        let volume = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 };
        if let Some(master) = self.mixes.iter_mut().find(|m| m.id == MixId::Personal) {
            master.volume = volume;
        }
    }

    pub fn set_hardware_level(&mut self, level: HardwareLevel) {
        let volume = if level.volume.is_finite() { level.volume.clamp(0.0, 1.0) } else { 1.0 };
        match self.hardware_channel() {
            Some(index) => {
                let send = &mut self.channels[index].sends.personal;
                send.volume = volume;
                send.muted = level.muted;
            }
            None => {
                if let Some(master) = self.mixes.iter_mut().find(|m| m.id == MixId::Personal) {
                    master.volume = volume;
                    master.muted = level.muted;
                }
            }
        }
    }
}
