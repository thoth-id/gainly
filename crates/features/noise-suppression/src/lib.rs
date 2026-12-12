//! Noise suppression on the mic (ADR-0040): keeps the stored on/off and strength, hands them to
//! the audio runtime at start and on every change, and publishes how the engine is doing. The
//! model loads on the insert's worker thread, never here.

use std::time::{Duration, Instant};

use audio::frames::SAMPLE_RATE;
use audio::noise::{NoiseState as EngineState, NoiseStatus};
use control::{Context, Descriptor, Feature, Request};
use model::{Command, Meters, NoiseState, State};

pub const ID: &str = "builtin.noise-suppression";

/// How often the engine is looked at.
const STATUS_EVERY: Duration = Duration::from_millis(250);
/// The miss count only grows while the worker is late, so it is published less often than a change of state.
const MISSES_EVERY: Duration = Duration::from_secs(2);

pub struct NoiseSuppression {
    next_status: Instant,
    next_misses: Instant,
}

impl Default for NoiseSuppression {
    fn default() -> NoiseSuppression {
        let now = Instant::now();
        NoiseSuppression { next_status: now, next_misses: now }
    }
}

impl NoiseSuppression {
    fn apply(ctx: &mut Context) {
        let settings = &ctx.state().noise_suppression;
        let (enabled, strength) = (settings.enabled, settings.strength);
        ctx.set_mic_noise_suppression(enabled, strength);
    }

    /// What the engine reports, as state, latency in ms and misses. Without an engine a wish to be on is still loading.
    fn status(ctx: &Context) -> (NoiseState, u32, u64) {
        match ctx.mic_noise_status() {
            Some(NoiseStatus { state, delay_frames, misses }) => {
                let state = match state {
                    EngineState::Off => NoiseState::Off,
                    EngineState::Loading => NoiseState::Loading,
                    EngineState::Active => NoiseState::Active,
                    EngineState::Failed => NoiseState::Failed,
                };
                let delay_ms = if state == NoiseState::Active { (u64::from(delay_frames) * 1000 / u64::from(SAMPLE_RATE)) as u32 } else { 0 };
                (state, delay_ms, misses)
            }
            None if ctx.state().noise_suppression.enabled => (NoiseState::Loading, 0, 0),
            None => (NoiseState::Off, 0, 0),
        }
    }

    fn write_status(ctx: &mut Context) {
        let (state, latency_ms, misses) = NoiseSuppression::status(ctx);
        let noise = &mut ctx.state_mut().noise_suppression;
        (noise.state, noise.latency_ms, noise.misses) = (state, latency_ms, misses);
    }
}

impl Feature for NoiseSuppression {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["noise-suppression"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(command, Command::SetNoiseSuppression { .. })
    }

    fn start(&mut self, ctx: &mut Context) {
        let before = ctx.state().clone();
        NoiseSuppression::apply(ctx);
        NoiseSuppression::write_status(ctx);
        ctx.commit(&before);
    }

    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        if matches!(request.command, Command::SetNoiseSuppression { .. }) {
            NoiseSuppression::apply(ctx);
            NoiseSuppression::write_status(ctx);
        }
        Ok(())
    }

    /// Looks at the engine four times a second and copies the state only when something changed.
    fn tick(&mut self, ctx: &mut Context, now: Instant, _meters: &mut Meters) {
        if now < self.next_status {
            return;
        }
        self.next_status = now + STATUS_EVERY;
        let (state, latency_ms, misses) = NoiseSuppression::status(ctx);
        let noise = &ctx.state().noise_suppression;
        let changed = (state, latency_ms) != (noise.state, noise.latency_ms);
        if !changed && (misses == noise.misses || now < self.next_misses) {
            return;
        }
        self.next_misses = now + MISSES_EVERY;
        let before = ctx.state().clone();
        NoiseSuppression::write_status(ctx);
        ctx.commit(&before);
    }
}
