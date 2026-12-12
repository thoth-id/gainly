//! Noise suppression through the control thread against the fake platform and a stand-in engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use audio::denoiser::{Denoiser, DenoiserFactory};
use control::demand::CAPTURE_HOLD;
use control::driver::DriverProfile;
use control::testing::*;
use control::{Control, CoreHandle, Message, Request, submitter};
use feature_noise_suppression::NoiseSuppression;
use model::{Command, NoiseState, State, StateStore};

const HOP: usize = 480;

struct Silence;

impl Denoiser for Silence {
    fn hop_size(&self) -> usize {
        HOP
    }

    fn latency_frames(&self) -> usize {
        HOP
    }

    fn set_strength(&mut self, _strength: f32) {}

    fn process(&mut self, _input: &[f32], output: &mut [f32]) -> Result<(), String> {
        output.fill(0.0);
        Ok(())
    }

    fn reset(&mut self) {}
}

fn silence() -> DenoiserFactory {
    Arc::new(|| Ok(Box::new(Silence) as Box<dyn Denoiser>))
}

fn failing() -> DenoiserFactory {
    Arc::new(|| Err("no model".to_string()))
}

struct Running {
    world: Shared,
    profile: DriverProfile,
    tx: std::sync::mpsc::Sender<Message>,
    core: CoreHandle,
    thread: Option<std::thread::JoinHandle<()>>,
    dir: std::path::PathBuf,
}

impl Running {
    fn start(name: &str, denoiser: DenoiserFactory, prepare: impl FnOnce(&mut Rig)) -> Running {
        use std::sync::mpsc;

        let dir = std::env::temp_dir().join(format!("app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut rig = quiet_mic_rig(CAPTURE_HOLD);
        rig.runtime.use_denoiser(denoiser);
        set_in_use(&rig, &chat_uid(&rig), true);
        prepare(&mut rig);
        let (world, profile) = (Arc::clone(&rig.world), rig.profile.clone());
        let (tx, rx) = mpsc::channel::<Message>();
        let core = CoreHandle::new(State::new(), submitter(tx.clone()));
        let control = Control::new(rig.state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new()).register(NoiseSuppression::default());
        Running { world, profile, tx, core, thread: Some(control.spawn(rx).unwrap()), dir }
    }

    fn send(&self, command: Command) {
        let (reply, _) = tokio::sync::oneshot::channel();
        self.tx.send(Message::Command(Request { command, owner: None, reply })).unwrap();
    }

    fn pump_mic(&self) {
        let (mut chat, block) = (vec![0.0; FRAMES * 2], tone());
        let mut w = self.world.lock().unwrap();
        if let Some(callback) = w.inputs.get_mut("mic") {
            callback(&block);
        }
        if let Some(callback) = w.outputs.get_mut(&self.profile.mic_feed_uid) {
            callback(&mut chat);
        }
    }

    fn pump_until(&self, what: &str, done: impl Fn(&State) -> bool) {
        let started = Instant::now();
        while !done(&self.core.state()) {
            assert!(started.elapsed() < Duration::from_secs(5), "never saw {what}");
            self.pump_mic();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn turning_it_on_loads_the_engine_and_publishes_the_state_and_the_latency() {
    let run = Running::start("noise-on", silence(), |_| {});
    assert_eq!(run.core.state().noise_suppression.state, NoiseState::Off);
    run.send(Command::SetNoiseSuppression { enabled: Some(true), strength: Some(0.5) });
    run.pump_until("the engine to play", |s| s.noise_suppression.state == NoiseState::Active);
    let noise = run.core.state().noise_suppression.clone();
    assert!(noise.enabled && noise.strength == 0.5);
    assert!(noise.latency_ms >= 20, "two hops of 10 ms: {}", noise.latency_ms);

    run.send(Command::SetNoiseSuppression { enabled: Some(false), strength: None });
    run.pump_until("the engine to stop", |s| s.noise_suppression.state == NoiseState::Off);
    assert_eq!(run.core.state().noise_suppression.latency_ms, 0);
}

#[test]
fn a_stored_wish_is_applied_at_start() {
    let run = Running::start("noise-stored", silence(), |rig| {
        rig.state.noise_suppression.enabled = true;
    });
    run.pump_until("the engine to play", |s| s.noise_suppression.state == NoiseState::Active);
}

#[test]
fn a_model_that_cannot_load_shows_as_failed() {
    let run = Running::start("noise-failed", failing(), |_| {});
    run.send(Command::SetNoiseSuppression { enabled: Some(true), strength: None });
    run.pump_until("the failure", |s| s.noise_suppression.state == NoiseState::Failed);
    assert!(run.core.state().noise_suppression.enabled, "the wish stays");
}

#[test]
fn an_idle_engine_does_not_change_the_revision() {
    let run = Running::start("noise-quiet", silence(), |_| {});
    run.send(Command::SetNoiseSuppression { enabled: Some(true), strength: None });
    run.pump_until("the engine to play", |s| s.noise_suppression.state == NoiseState::Active);
    let revision = run.core.state().revision;
    let until = Instant::now() + Duration::from_millis(800);
    while Instant::now() < until {
        run.pump_mic();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(run.core.state().revision <= revision + 1, "revision went from {revision} to {}", run.core.state().revision);
}
