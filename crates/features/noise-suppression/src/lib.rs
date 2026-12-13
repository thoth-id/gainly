//! Noise suppression effects (ADR-0040, ADR-0042): publishes how each one is doing, as the
//! `status` of the effect. The control runtime assigns the effects to the fixed pool of inserts;
//! each model loads on its insert's worker thread, never here.

use std::time::{Duration, Instant};

use audio::frames::SAMPLE_RATE;
use audio::noise::{NoiseState as EngineState, NoiseStatus};
use control::{Context, Descriptor, Feature, Request};
use model::{Command, EffectKind, EffectStatus, Meters, NoiseState, State};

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

/// The commands after which the statuses are written at once, so a new effect is not without one.
fn changes_effects(command: &Command) -> bool {
    matches!(
        command,
        Command::AddEffect { .. }
            | Command::RemoveEffect { .. }
            | Command::MoveEffect { .. }
            | Command::SetEffect { .. }
            | Command::SetNoiseSuppression { .. }
    )
}

impl NoiseSuppression {
    /// What the engine reports for an effect, as state, latency in ms and misses. Without an
    /// insert a wish to be on is still loading.
    fn status(ctx: &Context, id: &str, enabled: bool) -> EffectStatus {
        match ctx.noise_status(id) {
            Some(NoiseStatus { state, delay_frames, misses }) => {
                let state = match state {
                    EngineState::Off => NoiseState::Off,
                    EngineState::Loading => NoiseState::Loading,
                    EngineState::Active => NoiseState::Active,
                    EngineState::Failed => NoiseState::Failed,
                };
                let latency_ms = if state == NoiseState::Active { (u64::from(delay_frames) * 1000 / u64::from(SAMPLE_RATE)) as u32 } else { 0 };
                EffectStatus { state, latency_ms, misses }
            }
            None if enabled => EffectStatus { state: NoiseState::Loading, ..EffectStatus::default() },
            None => EffectStatus::default(),
        }
    }

    /// The status of every noise suppression effect of the model, by id.
    fn statuses(ctx: &Context) -> Vec<(String, EffectStatus)> {
        let effects = ctx.state().channels.iter().flat_map(|c| &c.effects);
        effects
            .filter(|e| e.kind == EffectKind::NoiseSuppression)
            .map(|e| (e.id.clone(), NoiseSuppression::status(ctx, &e.id, e.enabled)))
            .collect()
    }

    fn write_status(ctx: &mut Context) {
        let statuses = NoiseSuppression::statuses(ctx);
        let effects = ctx.state_mut().channels.iter_mut().flat_map(|c| &mut c.effects);
        for effect in effects.filter(|e| e.kind == EffectKind::NoiseSuppression) {
            effect.status = statuses.iter().find(|(id, _)| *id == effect.id).map(|(_, status)| *status);
        }
    }
}

impl Feature for NoiseSuppression {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["noise-suppression"] }
    }

    fn start(&mut self, ctx: &mut Context) {
        let before = ctx.state().clone();
        NoiseSuppression::write_status(ctx);
        ctx.commit(&before);
    }

    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        if changes_effects(&request.command) {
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
        let statuses = NoiseSuppression::statuses(ctx);
        let effects = ctx.state().channels.iter().flat_map(|c| &c.effects);
        let current = |id: &str| effects.clone().find(|e| e.id == id).and_then(|e| e.status);
        let changed = statuses.iter().any(|(id, status)| current(id).is_none_or(|c| (c.state, c.latency_ms) != (status.state, status.latency_ms)));
        let more_misses = statuses.iter().any(|(id, status)| current(id).is_some_and(|c| c.misses != status.misses));
        if !changed && (!more_misses || now < self.next_misses) {
            return;
        }
        self.next_misses = now + MISSES_EVERY;
        let before = ctx.state().clone();
        NoiseSuppression::write_status(ctx);
        ctx.commit(&before);
    }
}
