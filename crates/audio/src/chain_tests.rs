use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use assert_no_alloc::assert_no_alloc;

use crate::bridge::{BridgeConfig, BridgeProducer, bridge};
use crate::chain::{NOISE_POOL, Stage};
use crate::denoiser::{Denoiser, DenoiserFactory};
use crate::dynamics::{CEILING, LOOKAHEAD_FRAMES, db_to_gain};
use crate::engine::{Command, Engine, EngineHandle, Retired, engine};
use crate::frames::{CHANNELS, SAMPLE_RATE};
use crate::gain::to_dbfs;
use crate::noise::NoiseState;
use crate::params::{MIC_SLOT, Mix};

const BLOCK: usize = 128;
const SYSTEM_SLOT: usize = 1;
const APP_SLOT: usize = 4;
const JUMP_LIMIT: f32 = 0.06;

fn config() -> BridgeConfig {
    BridgeConfig { engine_rate: f64::from(SAMPLE_RATE), capacity_frames: 8192, target_frames: 0, nominal_ratio: 1.0, resample: false }
}

fn signal(n: usize, amplitude: f32) -> f32 {
    amplitude * (0.05 * n as f32).sin()
}

struct Rig {
    engine: Engine,
    handle: EngineHandle,
    inputs: Vec<(usize, BridgeProducer)>,
    frame: usize,
    amplitude: f32,
    out: Vec<f32>,
}

impl Rig {
    fn new(slots: &[usize]) -> Rig {
        let (engine, mut handle) = engine();
        let inputs = slots
            .iter()
            .map(|slot| {
                let (producer, consumer, _) = bridge(&config()).unwrap();
                assert!(handle.send(Command::SetInput(*slot, Some(Box::new(consumer)))).is_ok());
                handle.shared().params.set_target(*slot, Mix::Chat, 1.0);
                handle.shared().params.set_send_gain(*slot, Mix::Chat, 1.0);
                (*slot, producer)
            })
            .collect();
        Rig { engine, handle, inputs, frame: 0, amplitude: 0.3, out: Vec::new() }
    }

    fn step(&mut self) {
        let block: Vec<f32> = (0..BLOCK).flat_map(|i| [signal(self.frame + i, self.amplitude); CHANNELS]).collect();
        self.frame += BLOCK;
        for (_, producer) in &mut self.inputs {
            producer.push(&block);
        }
        let mut chat = vec![0.0_f32; BLOCK * CHANNELS];
        assert_no_alloc(|| self.engine.process(&mut chat));
        self.out.extend(chat.chunks_exact(CHANNELS).map(|frame| frame[0]));
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames.div_ceil(BLOCK) {
            self.step();
        }
    }

    fn assert_smooth(&self, from: usize) {
        let jump = self.out[from..].windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max);
        // A new gain effect starts with 1 ms of empty lookahead, so the first sample after it is
        // the signal at a fifth of the fade: the limit follows the level of the signal.
        let limit = JUMP_LIMIT.max(0.2 * self.peak_since(from));
        assert!(jump < limit, "the output jumped by {jump}");
    }

    fn peak_since(&self, from: usize) -> f32 {
        self.out[from..].iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    }
}

#[test]
fn an_empty_chain_passes_the_input_through_without_delay() {
    let mut rig = Rig::new(&[APP_SLOT]);
    rig.run(2000);
    let expected = signal(1000, 0.3);
    assert!((rig.out[1000] - expected).abs() < 1e-6, "{} instead of {expected}", rig.out[1000]);
}

#[test]
fn a_gain_works_on_any_channel() {
    let mut rig = Rig::new(&[APP_SLOT]);
    let chains = &rig.handle.shared().chains;
    chains.set_layout(APP_SLOT, &[Stage::Gain]);
    chains.set_gain(APP_SLOT, 0, db_to_gain(6.0));
    rig.run(8000);
    let from = rig.out.len();
    rig.run(4000);
    let expected = 0.3 * db_to_gain(6.0);
    assert!((rig.peak_since(from) - expected).abs() < 0.01, "{}", rig.peak_since(from));
}

#[test]
fn each_effect_publishes_its_own_peak_and_the_raw_meter_stays_raw() {
    let mut rig = Rig::new(&[APP_SLOT]);
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(APP_SLOT, &[Stage::Gain, Stage::Gain]);
    shared.chains.set_gain(APP_SLOT, 0, db_to_gain(3.0));
    shared.chains.set_gain(APP_SLOT, 1, db_to_gain(3.0));
    rig.run(8000);
    shared.meters.take_channel(APP_SLOT);
    for position in 0..2 {
        shared.meters.take_effect(APP_SLOT, position);
    }
    rig.run(4000);
    let (raw, first, second) = (shared.meters.take_channel(APP_SLOT)[0], shared.meters.take_effect(APP_SLOT, 0)[0], shared.meters.take_effect(APP_SLOT, 1)[0]);
    assert!((raw - 0.3).abs() < 0.005, "raw {raw}");
    assert!((first - 0.3 * db_to_gain(3.0)).abs() < 0.01, "first {first}");
    assert!((second - 0.3 * db_to_gain(6.0)).abs() < 0.02, "second {second}");
    assert_eq!(shared.meters.take_effect(APP_SLOT, 2), [0.0, 0.0]);
    let sent = shared.meters.take_send(APP_SLOT, Mix::Chat)[0];
    assert!((sent - second).abs() < 0.02, "the send reads the end of the chain: {sent}");
}

#[test]
fn a_gain_limits_at_any_position_and_reports_the_reduction() {
    let mut rig = Rig::new(&[APP_SLOT]);
    rig.amplitude = 0.9;
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(APP_SLOT, &[Stage::Gain]);
    shared.chains.set_gain(APP_SLOT, 0, db_to_gain(20.0));
    rig.run(20_000);
    assert!(rig.peak_since(10_000) <= CEILING);
    assert!(shared.meters.take_limiter(APP_SLOT, 0) > 10.0);
    assert!(to_dbfs(shared.meters.take_effect(APP_SLOT, 0)[0]) <= -0.99);
    assert_eq!(shared.meters.take_limiter(APP_SLOT, 1), 0.0);
}

#[test]
fn a_layout_change_fades_without_a_step_and_then_applies() {
    let mut rig = Rig::new(&[APP_SLOT]);
    rig.run(4000);
    let chains = &rig.handle.shared().chains;
    chains.set_layout(APP_SLOT, &[Stage::Gain]);
    chains.set_gain(APP_SLOT, 0, db_to_gain(6.0));
    let from = rig.out.len();
    rig.run(8000);
    rig.assert_smooth(from);
    let end = rig.out.len();
    assert!((rig.peak_since(end - 2000) - 0.3 * db_to_gain(6.0)).abs() < 0.01);
    assert!(rig.out[from..from + 8000].iter().any(|s| s.abs() < 0.01), "it dipped between the layouts");

    rig.handle.shared().chains.set_layout(APP_SLOT, &[]);
    let from = rig.out.len();
    rig.run(8000);
    rig.assert_smooth(from);
    let end = rig.out.len();
    assert!((rig.peak_since(end - 2000) - 0.3).abs() < 0.005);
}

#[test]
fn the_gain_adds_the_lookahead_delay_only_where_it_is() {
    let mut rig = Rig::new(&[SYSTEM_SLOT, APP_SLOT]);
    rig.handle.shared().chains.set_layout(APP_SLOT, &[Stage::Gain]);
    rig.handle.shared().params.set_target(SYSTEM_SLOT, Mix::Chat, 0.0);
    rig.run(8000);
    let n = rig.out.len() - 100;
    let expected = signal(n - LOOKAHEAD_FRAMES, 0.3);
    assert!((rig.out[n] - expected).abs() < 1e-3, "{} instead of {expected}", rig.out[n]);
}

struct Pass;

impl Denoiser for Pass {
    fn hop_size(&self) -> usize {
        480
    }

    fn latency_frames(&self) -> usize {
        0
    }

    fn set_strength(&mut self, _strength: f32) {}

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        output.copy_from_slice(input);
        Ok(())
    }

    fn reset(&mut self) {}
}

fn counting(loads: &Arc<AtomicU32>) -> DenoiserFactory {
    let loads = Arc::clone(loads);
    Arc::new(move || {
        loads.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Pass) as Box<dyn Denoiser>)
    })
}

fn run_until(rig: &mut Rig, what: &str, done: impl Fn(&Rig) -> bool) {
    let started = Instant::now();
    while !done(rig) {
        assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        rig.step();
        thread::sleep(Duration::from_micros(2500));
    }
}

fn retired_inserts(rig: &mut Rig) -> usize {
    let mut count = 0;
    while let Ok(item) = rig.handle.retired_for_tests() {
        count += matches!(item, Retired::Insert(_)) as usize;
    }
    count
}

#[test]
fn the_pool_has_three_independent_inserts() {
    let mut rig = Rig::new(&[MIC_SLOT, SYSTEM_SLOT, APP_SLOT]);
    let loads = Arc::new(AtomicU32::new(0));
    let factory = counting(&loads);
    let shared = Arc::clone(rig.handle.shared());
    for (index, slot) in [MIC_SLOT, SYSTEM_SLOT, APP_SLOT].into_iter().enumerate() {
        shared.chains.set_layout(slot, &[Stage::Noise(index)]);
        shared.chains.set_noise_used(index, true);
        shared.noise[index].set(true, 0.5, &factory);
    }
    run_until(&mut rig, "every insert to be active", |rig| (0..NOISE_POOL).all(|i| rig.handle.shared().noise[i].status().state == NoiseState::Active));
    assert_eq!(loads.load(Ordering::Relaxed), 3);
}

#[test]
fn an_insert_that_leaves_every_layout_is_retired_and_can_be_attached_again() {
    let mut rig = Rig::new(&[MIC_SLOT]);
    let loads = Arc::new(AtomicU32::new(0));
    let factory = counting(&loads);
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_noise_used(0, true);
    shared.noise[0].set(true, 1.0, &factory);
    run_until(&mut rig, "the insert to be active", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Active);

    shared.chains.set_layout(MIC_SLOT, &[]);
    shared.chains.set_noise_used(0, false);
    shared.noise[0].set(false, 1.0, &factory);
    rig.run(4000);
    assert_eq!(retired_inserts(&mut rig), 1);
    assert_eq!(shared.noise[0].status().delay_frames, 0);

    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_noise_used(0, true);
    shared.noise[0].set(true, 1.0, &factory);
    run_until(&mut rig, "a new insert to be active", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Active);
    assert_eq!(loads.load(Ordering::Relaxed), 2);
}

#[test]
fn an_insert_moved_to_another_slot_keeps_its_worker_and_starts_clean() {
    let mut rig = Rig::new(&[MIC_SLOT, SYSTEM_SLOT]);
    let loads = Arc::new(AtomicU32::new(0));
    let factory = counting(&loads);
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_noise_used(0, true);
    shared.noise[0].set(true, 1.0, &factory);
    run_until(&mut rig, "the insert to be active", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Active);

    shared.chains.set_layout(SYSTEM_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_layout(MIC_SLOT, &[]);
    let from = rig.out.len();
    run_until(&mut rig, "the insert to be active on the other slot", |rig| {
        rig.out.len() > from + 4000 && rig.handle.shared().noise[0].status().state == NoiseState::Active
    });
    assert_eq!(loads.load(Ordering::Relaxed), 1);
    assert_eq!(retired_inserts(&mut rig), 0);
    rig.assert_smooth(from);
}

#[test]
fn a_layout_is_never_seen_half_written() {
    let rig = Rig::new(&[APP_SLOT]);
    let shared = Arc::clone(rig.handle.shared());
    let writer = Arc::clone(&shared);
    let flipper = thread::spawn(move || {
        for i in 0..20_000 {
            if i % 2 == 0 {
                writer.chains.set_layout(APP_SLOT, &[Stage::Gain, Stage::Gain, Stage::Gain, Stage::Gain]);
            } else {
                writer.chains.set_layout(APP_SLOT, &[]);
            }
        }
    });
    let mut engine = rig.engine;
    let mut out = vec![0.0_f32; BLOCK * CHANNELS];
    while !flipper.is_finished() {
        assert_no_alloc(|| engine.process(&mut out));
    }
    flipper.join().unwrap();
}

struct Counting {
    resets: Arc<AtomicU32>,
}

impl Denoiser for Counting {
    fn hop_size(&self) -> usize {
        480
    }

    fn latency_frames(&self) -> usize {
        0
    }

    fn set_strength(&mut self, _strength: f32) {}

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        output.copy_from_slice(input);
        Ok(())
    }

    fn reset(&mut self) {
        self.resets.fetch_add(1, Ordering::Relaxed);
    }
}

fn resetting(resets: &Arc<AtomicU32>) -> DenoiserFactory {
    let resets = Arc::clone(resets);
    Arc::new(move || Ok(Box::new(Counting { resets: Arc::clone(&resets) }) as Box<dyn Denoiser>))
}

#[test]
fn an_insert_runs_in_one_slot_at_a_time_when_it_moves_and_when_two_swap() {
    let mut rig = Rig::new(&[MIC_SLOT, SYSTEM_SLOT]);
    let resets = Arc::new(AtomicU32::new(0));
    let factory = resetting(&resets);
    let shared = Arc::clone(rig.handle.shared());
    for index in 0..2 {
        shared.chains.set_noise_used(index, true);
        shared.noise[index].set(true, 1.0, &factory);
    }
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_layout(SYSTEM_SLOT, &[Stage::Noise(1)]);
    run_until(&mut rig, "both inserts to be active", |rig| (0..2).all(|i| rig.handle.shared().noise[i].status().state == NoiseState::Active));
    assert_eq!(resets.load(Ordering::Relaxed), 0);

    // Each slot wants the insert the other still runs: they must not stall or run it twice.
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(1)]);
    shared.chains.set_layout(SYSTEM_SLOT, &[Stage::Noise(0)]);
    let from = rig.out.len();
    run_until(&mut rig, "both inserts to be active again", |rig| {
        rig.out.len() > from + 6000 && (0..2).all(|i| rig.handle.shared().noise[i].status().state == NoiseState::Active)
    });
    // One restart for each insert that changed slot, none from the two slots running one together.
    assert_eq!(resets.load(Ordering::Relaxed), 2);
    assert_eq!(retired_inserts(&mut rig), 0);
}

#[test]
fn a_noise_stage_added_to_an_open_chain_does_not_fade_the_signal() {
    let mut rig = Rig::new(&[APP_SLOT]);
    rig.run(4000);
    rig.handle.shared().chains.set_layout(APP_SLOT, &[Stage::Noise(0)]);
    let from = rig.out.len();
    rig.run(2000);
    for n in from..rig.out.len() {
        assert!((rig.out[n] - signal(n, 0.3)).abs() < 1e-6, "frame {n} was changed");
    }
}

#[test]
fn a_gain_keeps_its_state_when_a_stage_is_added_after_it() {
    let mut rig = Rig::new(&[APP_SLOT]);
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(APP_SLOT, &[Stage::Gain]);
    shared.chains.set_gain(APP_SLOT, 0, db_to_gain(6.0));
    rig.run(8000);
    let from = rig.out.len();
    shared.chains.set_layout(APP_SLOT, &[Stage::Gain, Stage::Noise(0)]);
    rig.run(4000);
    rig.assert_smooth(from);
    for window in rig.out[from..].chunks(400) {
        let loudest = window.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((loudest - 0.3 * db_to_gain(6.0)).abs() < 0.02, "{loudest}");
    }
}

#[test]
fn an_insert_taken_again_while_it_is_being_detached_still_reaches_the_engine() {
    let (control, mut queue) = crate::noise::NoiseSuppression::new();
    let factory = counting(&Arc::new(AtomicU32::new(0)));
    control.set(true, 1.0, &factory);
    let old = queue.pop().expect("the first insert");
    assert!(control.attached());

    // The control side wants it again right after the engine cleared `attached`, before it
    // read the flag that says it is used.
    let detached = old.detach_unless(|| {
        control.set(true, 1.0, &factory);
        false
    });
    assert!(detached);
    assert!(control.attached(), "the new insert stays attached");
    assert!(queue.pop().is_ok(), "the new insert was queued");
}

#[test]
fn an_insert_used_again_before_the_check_stays_attached() {
    let (control, mut queue) = crate::noise::NoiseSuppression::new();
    let factory = counting(&Arc::new(AtomicU32::new(0)));
    control.set(true, 1.0, &factory);
    let insert = queue.pop().expect("the insert");
    assert!(!insert.detach_unless(|| true));
    assert!(control.attached());
    assert!(queue.pop().is_err(), "no second insert was made");
}

#[test]
fn a_slot_that_reopens_while_blocked_stays_silent_until_it_can_adopt() {
    let mut rig = Rig::new(&[MIC_SLOT, SYSTEM_SLOT]);
    let factory = counting(&Arc::new(AtomicU32::new(0)));
    let shared = Arc::clone(rig.handle.shared());
    shared.params.set_target(SYSTEM_SLOT, Mix::Chat, 0.0);
    shared.chains.set_layout(SYSTEM_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_noise_used(0, true);
    shared.noise[0].set(true, 1.0, &factory);
    run_until(&mut rig, "the insert to be active", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Active);

    assert!(rig.handle.send(Command::SetInput(MIC_SLOT, None)).is_ok());
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    rig.run(4 * BLOCK);
    let (producer, consumer, _) = bridge(&config()).unwrap();
    assert!(rig.handle.send(Command::SetInput(MIC_SLOT, Some(Box::new(consumer)))).is_ok());
    rig.inputs[0] = (MIC_SLOT, producer);
    let from = rig.out.len();
    rig.run(4000);
    assert!(rig.out[from..].iter().all(|sample| sample.abs() < 1e-6), "the blocked slot played");

    shared.chains.set_layout(SYSTEM_SLOT, &[]);
    let from = rig.out.len();
    rig.run(6000);
    assert!(rig.peak_since(from) > 0.1, "the slot never took the insert");
}

struct Failing {
    fail: Arc<std::sync::atomic::AtomicBool>,
}

impl Denoiser for Failing {
    fn hop_size(&self) -> usize {
        480
    }

    fn latency_frames(&self) -> usize {
        0
    }

    fn set_strength(&mut self, _strength: f32) {}

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        output.copy_from_slice(input);
        if self.fail.load(Ordering::Relaxed) { Err("no luck".to_string()) } else { Ok(()) }
    }

    fn reset(&mut self) {}
}

#[test]
fn the_miss_count_starts_again_when_an_insert_changes_slot() {
    let mut rig = Rig::new(&[MIC_SLOT, SYSTEM_SLOT]);
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let probe = Arc::clone(&fail);
    let factory: DenoiserFactory = Arc::new(move || Ok(Box::new(Failing { fail: Arc::clone(&probe) }) as Box<dyn Denoiser>));
    let shared = Arc::clone(rig.handle.shared());
    shared.chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_noise_used(0, true);
    shared.noise[0].set(true, 1.0, &factory);
    run_until(&mut rig, "the insert to be active", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Active);
    fail.store(true, Ordering::Relaxed);
    run_until(&mut rig, "some misses", |rig| rig.handle.shared().noise[0].status().misses > 0);
    fail.store(false, Ordering::Relaxed);
    rig.run(4000);

    shared.chains.set_layout(SYSTEM_SLOT, &[Stage::Noise(0)]);
    shared.chains.set_layout(MIC_SLOT, &[]);
    let from = rig.out.len();
    run_until(&mut rig, "the insert to run in the other slot", |rig| {
        rig.out.len() > from + 8000 && rig.handle.shared().noise[0].status().state == NoiseState::Active
    });
    assert_eq!(shared.noise[0].status().misses, 0);
}
