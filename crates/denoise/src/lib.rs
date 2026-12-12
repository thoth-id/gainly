//! DeepFilterNet3 as a `Denoiser` (ADR-0040). The only crate that depends on libDF and tract.

use audio::denoiser::{Denoiser, DenoiserFactory};
use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::Array2;

/// Attenuation limit at strength 0: the noise is turned down by 6 dB at most.
const MIN_LIMIT_DB: f32 = 6.0;
/// Attenuation limit at strength 1. libDF treats 100 dB and above as no limit.
const UNLIMITED_DB: f32 = 100.0;
/// Limit just below strength 1: 60 dB is already silence for speech, so the range between the
/// two ends is spread over the useful part of the dial.
const STRONG_LIMIT_DB: f32 = 60.0;

/// Maps a strength from 0 to 1 to the attenuation limit in dB: 6 dB at 0, rising linearly to 60
/// dB just below 1, and no limit at 1.
pub fn attenuation_limit_db(strength: f32) -> f32 {
    let strength = strength.clamp(0.0, 1.0);
    if strength >= 1.0 { UNLIMITED_DB } else { MIN_LIMIT_DB + (STRONG_LIMIT_DB - MIN_LIMIT_DB) * strength }
}

pub struct DeepFilterNet3 {
    model: DfTract,
    fresh: DfTract,
    input: Array2<f32>,
    output: Array2<f32>,
}

impl DeepFilterNet3 {
    /// Loads the model that is built in. Takes a few hundred milliseconds.
    pub fn new() -> Result<DeepFilterNet3, String> {
        let model = DfTract::new(DfParams::default(), &RuntimeParams::default_with_ch(1)).map_err(|error| error.to_string())?;
        let hop = model.hop_size;
        Ok(DeepFilterNet3 { fresh: model.clone(), model, input: Array2::zeros((1, hop)), output: Array2::zeros((1, hop)) })
    }
}

/// A factory for the engine; each call loads the model again.
pub fn factory() -> DenoiserFactory {
    std::sync::Arc::new(|| Ok(Box::new(DeepFilterNet3::new()?) as Box<dyn Denoiser>))
}

impl Denoiser for DeepFilterNet3 {
    fn hop_size(&self) -> usize {
        self.model.hop_size
    }

    /// The STFT window beyond the hop plus the look-ahead frames the model needs.
    fn latency_frames(&self) -> usize {
        self.model.fft_size - self.model.hop_size + self.model.lookahead * self.model.hop_size
    }

    fn set_strength(&mut self, strength: f32) {
        self.model.set_atten_lim(attenuation_limit_db(strength));
        self.fresh.set_atten_lim(attenuation_limit_db(strength));
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        self.input.as_slice_mut().expect("contiguous").copy_from_slice(input);
        self.model.process(self.input.view(), self.output.view_mut()).map_err(|error| error.to_string())?;
        output.copy_from_slice(self.output.as_slice().expect("contiguous"));
        Ok(())
    }

    fn reset(&mut self) {
        self.model = self.fresh.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_maps_to_the_attenuation_limit() {
        assert_eq!(attenuation_limit_db(0.0), 6.0);
        assert_eq!(attenuation_limit_db(1.0), 100.0);
        assert!(attenuation_limit_db(0.5) > 6.0 && attenuation_limit_db(0.5) < 60.0);
        assert!(attenuation_limit_db(0.99) < 100.0);
        assert_eq!(attenuation_limit_db(-3.0), 6.0);
        assert_eq!(attenuation_limit_db(7.0), 100.0);
    }

    fn noise(frames: usize) -> Vec<f32> {
        let mut state = 0x2545_f491_u32;
        (0..frames)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.2 * ((state >> 8) as f32 / (1_u32 << 24) as f32 - 0.5)
            })
            .collect()
    }

    fn run(denoiser: &mut DeepFilterNet3, signal: &[f32]) -> Vec<f32> {
        let hop = denoiser.hop_size();
        let mut out = vec![0.0; signal.len()];
        for (input, output) in signal.chunks_exact(hop).zip(out.chunks_exact_mut(hop)) {
            denoiser.process(input, output).unwrap();
        }
        out
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn the_model_reports_its_hop_and_latency() {
        let denoiser = DeepFilterNet3::new().unwrap();
        assert_eq!(denoiser.hop_size(), 480);
        assert_eq!(denoiser.latency_frames(), 1440);
    }

    #[test]
    fn steady_noise_is_turned_down_and_reset_forgets_it() {
        let signal = noise(48_000 * 2);
        let mut denoiser = DeepFilterNet3::new().unwrap();
        denoiser.set_strength(1.0);
        let cleaned = run(&mut denoiser, &signal);
        let half = signal.len() / 2;
        assert!(energy(&cleaned[half..]) < 0.1 * energy(&signal[half..]), "{} {}", energy(&cleaned[half..]), energy(&signal[half..]));

        denoiser.reset();
        let head = &signal[..480 * 20];
        let again = run(&mut denoiser, head);
        let fresh = run(&mut DeepFilterNet3::new().unwrap(), head);
        assert_eq!(again.len(), fresh.len());
        let gap = again.iter().zip(&fresh).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(gap < 1e-3, "gap {gap}");
    }
}
