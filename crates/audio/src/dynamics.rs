//! The gain effect: makeup gain and an always-on limiter (ADR-0041, ADR-0042).
//!
//! The gain moves to its target with a one-pole smoother, so a change of the setting does not
//! click. The limiter is a stereo-linked peak limiter with a short lookahead: the signal is delayed
//! by `LOOKAHEAD_FRAMES` (1 ms) whatever the gain, and the gain it needs for each
//! frame is found before that frame is played. The gain applied is the average of an envelope
//! over the lookahead; the envelope drops to the smallest gain any frame in the window needs and
//! recovers with `RELEASE_SECONDS`. That keeps the applied gain at or under what each frame
//! needs, so the output stays under `CEILING`; a final clamp covers rounding.

use std::mem;

use crate::frames::{CHANNELS, SAMPLE_RATE};

/// -1 dBFS.
pub const CEILING: f32 = 0.891_250_94;
/// Delay the signal gets, in frames.
pub const LOOKAHEAD_FRAMES: usize = 48;
const RELEASE_SECONDS: f32 = 0.1;
/// How close a smoothed value gets before it jumps to its target: closer than this, the f32
/// step underflows and the value would stall short of it.
const SNAP: f32 = 1e-3;
const GAIN_SMOOTHING_SECONDS: f32 = 0.01;
/// Top of the gain range, in dB.
pub const MAX_GAIN_DB: f32 = 20.0;
const WINDOW: usize = LOOKAHEAD_FRAMES + 1;

fn coefficient(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * SAMPLE_RATE as f32)).exp()
}

pub struct GainBlock {
    gain: f32,
    gain_coefficient: f32,
    release_coefficient: f32,
    delay: [[f32; CHANNELS]; LOOKAHEAD_FRAMES],
    needed: [f32; WINDOW],
    envelope: [f32; LOOKAHEAD_FRAMES],
    last_envelope: f32,
    delay_at: usize,
    needed_at: usize,
    envelope_at: usize,
}

impl GainBlock {
    pub fn new() -> GainBlock {
        GainBlock {
            gain: 1.0,
            gain_coefficient: coefficient(GAIN_SMOOTHING_SECONDS),
            release_coefficient: coefficient(RELEASE_SECONDS),
            delay: [[0.0; CHANNELS]; LOOKAHEAD_FRAMES],
            needed: [1.0; WINDOW],
            envelope: [1.0; LOOKAHEAD_FRAMES],
            last_envelope: 1.0,
            delay_at: 0,
            needed_at: 0,
            envelope_at: 0,
        }
    }

    /// A block with nothing in its delay line whose gain starts at `gain` instead of unity, for
    /// an effect that is put in a chain while its gain is not 0 dB.
    pub fn starting_at(gain: f32) -> GainBlock {
        GainBlock { gain, ..GainBlock::new() }
    }

    /// Applies the gain (linear, moving to `target` across the block) and the limiter to the
    /// interleaved stereo `block` in place. Returns the strongest gain reduction applied in the
    /// block, in dB, zero when the limiter did not act. Real-time safe.
    pub fn process(&mut self, block: &mut [f32], target: f32) -> f32 {
        let mut lowest = 1.0_f32;
        for frame in block.chunks_exact_mut(CHANNELS) {
            self.gain += (target - self.gain) * self.gain_coefficient;
            if (target - self.gain).abs() < SNAP * target.max(1.0) {
                self.gain = target;
            }
            let sanitize = |sample: f32| if sample.is_finite() { sample * self.gain } else { 0.0 };
            let incoming = [sanitize(frame[0]), sanitize(frame[1])];
            let peak = incoming[0].abs().max(incoming[1].abs());

            self.needed[self.needed_at] = if peak > CEILING { CEILING / peak } else { 1.0 };
            self.needed_at = (self.needed_at + 1) % WINDOW;
            let window_low = self.needed.iter().fold(1.0_f32, |low, gain| low.min(*gain));
            self.last_envelope = if window_low < self.last_envelope {
                window_low
            } else if window_low - self.last_envelope < SNAP {
                window_low
            } else {
                self.last_envelope + (window_low - self.last_envelope) * self.release_coefficient
            };
            self.envelope[self.envelope_at] = self.last_envelope;
            self.envelope_at = (self.envelope_at + 1) % LOOKAHEAD_FRAMES;
            let applied = self.envelope.iter().sum::<f32>() / LOOKAHEAD_FRAMES as f32;

            let delayed = mem::replace(&mut self.delay[self.delay_at], incoming);
            self.delay_at = (self.delay_at + 1) % LOOKAHEAD_FRAMES;
            frame[0] = (delayed[0] * applied).clamp(-CEILING, CEILING);
            frame[1] = (delayed[1] * applied).clamp(-CEILING, CEILING);
            lowest = lowest.min(applied);
        }
        if lowest < 1.0 { -20.0 * lowest.log10() } else { 0.0 }
    }
}

impl Default for GainBlock {
    fn default() -> GainBlock {
        GainBlock::new()
    }
}

/// Linear gain of a gain in dB, clamped to the 0 to 20 dB range.
pub fn db_to_gain(db: f32) -> f32 {
    let db = if db.is_finite() { db.clamp(0.0, MAX_GAIN_DB) } else { 0.0 };
    10.0_f32.powf(db / 20.0)
}
