use std::array;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::frames::CHANNELS;
use crate::mic_dynamics::db_to_gain;

pub const MAX_CHANNELS: usize = 16;
pub const MIC_SLOT: usize = 0;
pub const SOUNDBOARD_SLOT: usize = 2;
pub const MIX_COUNT: usize = 3;
pub const MAX_GAIN: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mix {
    Personal = 0,
    Chat = 1,
    Stream = 2,
}

impl Mix {
    pub const ALL: [Mix; MIX_COUNT] = [Mix::Personal, Mix::Chat, Mix::Stream];

    pub fn name(self) -> &'static str {
        match self {
            Mix::Personal => "personal",
            Mix::Chat => "chat",
            Mix::Stream => "stream",
        }
    }
}

/// Gain each channel contributes to each mix. The control side folds channel volume, mix volume
/// and both mutes into one number; the mixer ramps to it across the next block.
pub struct MixerParams {
    targets: [[AtomicU32; MIX_COUNT]; MAX_CHANNELS],
    send_gains: [[AtomicU32; MIX_COUNT]; MAX_CHANNELS],
    /// Frames a change of the target takes, per cell. Zero means one block.
    ramps: [[AtomicU32; MIX_COUNT]; MAX_CHANNELS],
    monitor: [AtomicU32; MIX_COUNT],
    /// Linear mic makeup gain (ADR-0041).
    mic_gain: AtomicU32,
}

impl MixerParams {
    pub fn new() -> MixerParams {
        let silent = || array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())));
        let personal = AtomicU32::new(1.0_f32.to_bits());
        let monitor = [personal, AtomicU32::new(0.0_f32.to_bits()), AtomicU32::new(0.0_f32.to_bits())];
        MixerParams { targets: silent(), send_gains: silent(), ramps: array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0))), monitor, mic_gain: AtomicU32::new(1.0_f32.to_bits()) }
    }

    /// Mic makeup gain in dB, 0 to 20, applied after noise suppression (ADR-0041).
    pub fn set_mic_gain_db(&self, db: f32) {
        self.mic_gain.store(db_to_gain(db).to_bits(), Ordering::Relaxed);
    }

    pub fn mic_gain(&self) -> f32 {
        f32::from_bits(self.mic_gain.load(Ordering::Relaxed))
    }

    /// Gain of each mix on its way to the personal output device (the headphones). The control
    /// side sets the listened mix to its monitor level and the others to zero; the engine ramps
    /// to it across the next block. Starts on the personal mix at unity.
    pub fn set_monitor_gain(&self, mix: Mix, gain: f32) {
        let clamped = if gain.is_finite() { gain.clamp(0.0, MAX_GAIN) } else { 0.0 };
        self.monitor[mix as usize].store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn monitor_gains(&self) -> [f32; MIX_COUNT] {
        array::from_fn(|m| f32::from_bits(self.monitor[m].load(Ordering::Relaxed)))
    }

    pub fn set_target(&self, slot: usize, mix: Mix, gain: f32) {
        let clamped = if gain.is_finite() { gain.clamp(0.0, MAX_GAIN) } else { 0.0 };
        if let Some(row) = self.targets.get(slot) {
            row[mix as usize].store(clamped.to_bits(), Ordering::Relaxed);
        }
    }

    /// How many frames the mixer takes to reach a new target of the cell: zero for one block.
    /// For changes that must not click even when the block is short, such as talk and privacy.
    pub fn set_ramp_frames(&self, slot: usize, mix: Mix, frames: u32) {
        if let Some(row) = self.ramps.get(slot) {
            row[mix as usize].store(frames, Ordering::Relaxed);
        }
    }

    pub fn ramps(&self) -> [[u32; MIX_COUNT]; MAX_CHANNELS] {
        array::from_fn(|c| array::from_fn(|m| self.ramps[c][m].load(Ordering::Relaxed)))
    }

    pub fn target(&self, slot: usize, mix: Mix) -> f32 {
        self.targets
            .get(slot)
            .map_or(0.0, |row| f32::from_bits(row[mix as usize].load(Ordering::Relaxed)))
    }

    /// Gain of the send fader alone (zero when the send is muted), for the post-fader meters.
    /// The mix master is not part of it: the mix meters already show that.
    pub fn set_send_gain(&self, slot: usize, mix: Mix, gain: f32) {
        let clamped = if gain.is_finite() { gain.clamp(0.0, MAX_GAIN) } else { 0.0 };
        if let Some(row) = self.send_gains.get(slot) {
            row[mix as usize].store(clamped.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn send_gains(&self, slot: usize) -> [f32; MIX_COUNT] {
        self.send_gains
            .get(slot)
            .map_or([0.0; MIX_COUNT], |row| array::from_fn(|m| f32::from_bits(row[m].load(Ordering::Relaxed))))
    }

    pub fn targets(&self) -> [[f32; MIX_COUNT]; MAX_CHANNELS] {
        array::from_fn(|c| array::from_fn(|m| f32::from_bits(self.targets[c][m].load(Ordering::Relaxed))))
    }
}

impl Default for MixerParams {
    fn default() -> MixerParams {
        MixerParams::new()
    }
}

/// Peak levels since the last read, per side. Non-negative floats order the same as their bit
/// patterns, so `fetch_max` on the bits keeps the maximum without a lock.
pub struct Meters {
    channels: [[AtomicU32; CHANNELS]; MAX_CHANNELS],
    mixes: [[AtomicU32; CHANNELS]; MIX_COUNT],
    sends: [[[AtomicU32; CHANNELS]; MIX_COUNT]; MAX_CHANNELS],
    mic_denoised: [AtomicU32; CHANNELS],
    mic_processed: [AtomicU32; CHANNELS],
    /// Strongest mic limiter reduction since the last read, in dB.
    mic_limiter: AtomicU32,
}

fn record_into(cells: &[AtomicU32; CHANNELS], peak: [f32; CHANNELS]) {
    for (cell, value) in cells.iter().zip(peak) {
        cell.fetch_max(value.to_bits(), Ordering::Relaxed);
    }
}

fn take_from(cells: &[AtomicU32; CHANNELS]) -> [f32; CHANNELS] {
    array::from_fn(|i| f32::from_bits(cells[i].swap(0, Ordering::Relaxed)))
}

impl Meters {
    pub fn new() -> Meters {
        Meters {
            channels: array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0))),
            mixes: array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0))),
            sends: array::from_fn(|_| array::from_fn(|_| array::from_fn(|_| AtomicU32::new(0)))),
            mic_denoised: array::from_fn(|_| AtomicU32::new(0)),
            mic_processed: array::from_fn(|_| AtomicU32::new(0)),
            mic_limiter: AtomicU32::new(0),
        }
    }

    pub fn record_channel(&self, slot: usize, peak: [f32; CHANNELS]) {
        if let Some(cells) = self.channels.get(slot) {
            record_into(cells, peak);
        }
    }

    /// Records the input peak scaled by each send's fader gain: the level after the send fader.
    pub fn record_sends(&self, slot: usize, peak: [f32; CHANNELS], gains: [f32; MIX_COUNT]) {
        if let Some(row) = self.sends.get(slot) {
            for (cells, gain) in row.iter().zip(gains) {
                record_into(cells, [peak[0] * gain, peak[1] * gain]);
            }
        }
    }

    /// Records the Mic peak right after the noise suppression insert, before the gain.
    pub fn record_mic_denoised(&self, peak: [f32; CHANNELS]) {
        record_into(&self.mic_denoised, peak);
    }

    /// Records the Mic peak after noise suppression, gain and limiter, before the send faders.
    pub fn record_mic_processed(&self, peak: [f32; CHANNELS]) {
        record_into(&self.mic_processed, peak);
    }

    pub fn record_mic_limiter(&self, reduction_db: f32) {
        self.mic_limiter.fetch_max(reduction_db.max(0.0).to_bits(), Ordering::Relaxed);
    }

    pub fn record_mix(&self, mix: Mix, peak: [f32; CHANNELS]) {
        record_into(&self.mixes[mix as usize], peak);
    }

    pub fn take_channel(&self, slot: usize) -> [f32; CHANNELS] {
        self.channels.get(slot).map_or([0.0; CHANNELS], take_from)
    }

    pub fn take_send(&self, slot: usize, mix: Mix) -> [f32; CHANNELS] {
        self.sends.get(slot).map_or([0.0; CHANNELS], |row| take_from(&row[mix as usize]))
    }

    pub fn take_mic_denoised(&self) -> [f32; CHANNELS] {
        take_from(&self.mic_denoised)
    }

    pub fn take_mic_processed(&self) -> [f32; CHANNELS] {
        take_from(&self.mic_processed)
    }

    pub fn take_mic_limiter(&self) -> f32 {
        f32::from_bits(self.mic_limiter.swap(0, Ordering::Relaxed))
    }

    pub fn take_mix(&self, mix: Mix) -> [f32; CHANNELS] {
        take_from(&self.mixes[mix as usize])
    }
}

impl Default for Meters {
    fn default() -> Meters {
        Meters::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gain::{to_dbfs, volume_to_gain};

    #[test]
    fn send_meter_drops_with_the_send_gain() {
        let params = MixerParams::new();
        let meters = Meters::new();
        params.set_send_gain(2, Mix::Chat, volume_to_gain(0.5));
        params.set_send_gain(2, Mix::Stream, 0.0);
        params.set_send_gain(2, Mix::Personal, volume_to_gain(1.0));
        meters.record_sends(2, [0.8, 0.4], params.send_gains(2));
        let input_db = to_dbfs(0.8);
        let chat = meters.take_send(2, Mix::Chat);
        assert!((to_dbfs(chat[0]) - (input_db - 30.0)).abs() < 0.01);
        assert!((to_dbfs(meters.take_send(2, Mix::Personal)[0]) - input_db).abs() < 0.01);
        assert_eq!(to_dbfs(meters.take_send(2, Mix::Stream)[0]), -120.0);
        assert_eq!(meters.take_send(2, Mix::Chat), [0.0, 0.0]);
    }

    #[test]
    fn send_gains_ignore_bad_values_and_unknown_slots() {
        let params = MixerParams::new();
        params.set_send_gain(0, Mix::Chat, f32::NAN);
        params.set_send_gain(MAX_CHANNELS, Mix::Chat, 1.0);
        assert_eq!(params.send_gains(0), [0.0; MIX_COUNT]);
        assert_eq!(params.send_gains(MAX_CHANNELS), [0.0; MIX_COUNT]);
        Meters::new().record_sends(MAX_CHANNELS, [1.0, 1.0], [1.0; MIX_COUNT]);
    }
}
