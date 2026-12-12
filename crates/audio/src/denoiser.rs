use std::sync::Arc;

/// A noise suppression engine that works on mono 48 kHz hops (ADR-0040).
///
/// Samples go in `hop_size()` at a time and the same number come out, delayed by
/// `latency_frames()`: output sample `n` is the cleaned input sample `n - latency_frames()`.
/// It is built and used on the worker thread only, so it need not be `Send` (tract's models are
/// not). `process` may allocate and take its time, but a hop must be done well within its own
/// duration.
pub trait Denoiser {
    fn hop_size(&self) -> usize;
    fn latency_frames(&self) -> usize;
    /// 0.0 cleans as little as the engine allows and 1.0 as much as it can.
    fn set_strength(&mut self, strength: f32);
    /// `input` and `output` are `hop_size()` samples long. On an error the output is not used and
    /// the hop is played dry.
    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String>;
    /// Forgets everything heard so far, as after a gap in the signal.
    fn reset(&mut self);
}

/// Builds an engine. It runs on the insert's worker thread, never on the audio or control
/// thread, because loading a model takes hundreds of milliseconds.
pub type DenoiserFactory = Arc<dyn Fn() -> Result<Box<dyn Denoiser>, String> + Send + Sync>;
