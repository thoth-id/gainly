use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use assert_no_alloc::assert_no_alloc;

use crate::bridge::{BridgeConfig, BridgeProducer, bridge};
use crate::chain::Stage;
use crate::denoiser::{Denoiser, DenoiserFactory};
use crate::engine::{Command, Engine, EngineHandle, Retired, engine};
use crate::frames::{CHANNELS, SAMPLE_RATE};
use crate::noise::{NoiseState, delay_frames};
use crate::params::{MIC_SLOT, Mix};

const BLOCK: usize = 128;
const HOP: usize = 480;
const LATENCY: usize = 1440;
const JUMP_LIMIT: f32 = 0.06;

#[derive(Default)]
struct Probe {
    hold: AtomicBool,
    resets: AtomicU32,
    strength: AtomicU32,
    dropped: AtomicBool,
    loads: AtomicU32,
    fail: AtomicBool,
}

/// Flips the sign of the signal (scaled by the strength) and delays it by `LATENCY` frames.
struct Flip {
    line: VecDeque<f32>,
    gain: f32,
    probe: Arc<Probe>,
}

impl Denoiser for Flip {
    fn hop_size(&self) -> usize {
        HOP
    }

    fn latency_frames(&self) -> usize {
        LATENCY
    }

    fn set_strength(&mut self, strength: f32) {
        self.gain = strength;
        self.probe.strength.store(strength.to_bits(), Ordering::Relaxed);
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        while self.probe.hold.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(1));
        }
        for (out, sample) in output.iter_mut().zip(input) {
            self.line.push_back(*sample);
            *out = -self.gain * self.line.pop_front().unwrap_or(0.0);
        }
        if self.probe.fail.load(Ordering::Relaxed) { Err("no luck".to_string()) } else { Ok(()) }
    }

    fn reset(&mut self) {
        self.line = VecDeque::from(vec![0.0; LATENCY]);
        self.probe.resets.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Flip {
    fn drop(&mut self) {
        self.probe.dropped.store(true, Ordering::Relaxed);
    }
}

fn flip_factory(probe: &Arc<Probe>) -> DenoiserFactory {
    let probe = Arc::clone(probe);
    Arc::new(move || {
        let mut flip = Flip { line: VecDeque::new(), gain: 1.0, probe: Arc::clone(&probe) };
        flip.reset();
        probe.resets.store(0, Ordering::Relaxed);
        probe.loads.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(flip))
    })
}

fn config() -> BridgeConfig {
    BridgeConfig { engine_rate: f64::from(SAMPLE_RATE), capacity_frames: 8192, target_frames: 0, nominal_ratio: 1.0, resample: false }
}

fn signal(n: usize) -> f32 {
    0.5 * (0.05 * n as f32 + 2e-7 * (n * n) as f32).sin()
}

/// Two engines fed the same mic: `suppressed` has the insert, `reference` is what the mic
/// sounds like without it.
struct Rig {
    suppressed: Engine,
    handle: EngineHandle,
    reference: Engine,
    reference_handle: EngineHandle,
    mic: BridgeProducer,
    reference_mic: BridgeProducer,
    probe: Arc<Probe>,
    factory: DenoiserFactory,
    block: usize,
    frame: usize,
    out: Vec<f32>,
    reference_out: Vec<f32>,
}

impl Rig {
    fn new() -> Rig {
        Rig::with_block(BLOCK)
    }

    fn with_block(block: usize) -> Rig {
        let probe = Arc::new(Probe::default());
        let factory = flip_factory(&probe);
        let (suppressed, handle) = engine();
        let (reference, reference_handle) = engine();
        let mut rig = Rig {
            suppressed,
            handle,
            reference,
            reference_handle,
            mic: bridge(&config()).unwrap().0,
            reference_mic: bridge(&config()).unwrap().0,
            probe,
            factory,
            block,
            frame: 0,
            out: Vec::new(),
            reference_out: Vec::new(),
        };
        rig.open_mic();
        rig.handle.shared().chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
        rig.handle.shared().chains.set_noise_used(0, true);
        for handle in [&rig.handle, &rig.reference_handle] {
            handle.shared().params.set_target(MIC_SLOT, Mix::Chat, 1.0);
            handle.shared().params.set_send_gain(MIC_SLOT, Mix::Chat, 1.0);
        }
        rig
    }

    fn open_mic(&mut self) {
        let (producer, consumer, _) = bridge(&config()).unwrap();
        let (reference_producer, reference_consumer, _) = bridge(&config()).unwrap();
        assert!(self.handle.send(Command::SetInput(MIC_SLOT, Some(Box::new(consumer)))).is_ok());
        assert!(self.reference_handle.send(Command::SetInput(MIC_SLOT, Some(Box::new(reference_consumer)))).is_ok());
        self.mic = producer;
        self.reference_mic = reference_producer;
    }

    fn close_mic(&mut self) {
        assert!(self.handle.send(Command::SetInput(MIC_SLOT, None)).is_ok());
        assert!(self.reference_handle.send(Command::SetInput(MIC_SLOT, None)).is_ok());
    }

    fn enable(&self, enabled: bool, strength: f32) {
        self.handle.shared().noise[0].set(enabled, strength, &self.factory);
    }

    fn delay(&self) -> usize {
        delay_frames(LATENCY, HOP, self.block)
    }

    /// One block of the mic, played in real time so the worker sees the pace of a device.
    fn step(&mut self, mic_open: bool) {
        let frames = self.block;
        let mut block = vec![0.0_f32; frames * CHANNELS];
        for (i, frame) in block.chunks_exact_mut(CHANNELS).enumerate() {
            let value = if mic_open { signal(self.frame + i) } else { 0.0 };
            frame.fill(value);
        }
        self.frame += frames;
        if mic_open {
            self.mic.push(&block);
            self.reference_mic.push(&block);
        }
        let mut chat = vec![0.0_f32; frames * CHANNELS];
        assert_no_alloc(|| self.suppressed.process(&mut chat));
        self.out.extend(chat.chunks_exact(CHANNELS).map(|frame| frame[0]));
        assert_no_alloc(|| self.reference.process(&mut chat));
        self.reference_out.extend(chat.chunks_exact(CHANNELS).map(|frame| frame[0]));
        thread::sleep(Duration::from_micros(frames as u64 * 1_000_000 / SAMPLE_RATE as u64));
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames.div_ceil(self.block) {
            self.step(true);
        }
    }

    fn run_until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            self.step(true);
        }
    }

    fn active(&self) -> bool {
        self.handle.shared().noise[0].status().state == NoiseState::Active
    }

    /// Runs until the insert is fully faded in.
    fn engage(&mut self) {
        self.run_until("the insert to turn active", |rig| rig.active());
        self.run(1000);
    }

    fn assert_cleaned(&self, from: usize, to: usize, gain: f32) {
        self.assert_cleaned_after(from, to, gain, self.delay());
    }

    fn assert_cleaned_after(&self, from: usize, to: usize, gain: f32, delay: usize) {
        for t in from..to {
            let expected = -gain * self.reference_out[t - delay];
            assert!((self.out[t] - expected).abs() < 1e-4, "frame {t}: {} instead of {expected}", self.out[t]);
        }
    }

    fn assert_dry_delayed(&self, from: usize, to: usize) {
        for t in from..to {
            let expected = self.reference_out[t - self.delay()];
            assert!((self.out[t] - expected).abs() < 1e-4, "frame {t}: {} instead of {expected}", self.out[t]);
        }
    }

    fn assert_undelayed(&self, from: usize, to: usize) {
        for t in from..to {
            assert!((self.out[t] - self.reference_out[t]).abs() < 1e-6, "frame {t}");
        }
    }

    fn assert_smooth(&self, from: usize) {
        let jump = self.out[from..].windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max);
        assert!(jump < JUMP_LIMIT, "the output jumped by {jump}");
    }

    fn wait_for(&self, what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn off_by_default_and_the_mic_passes_through_untouched() {
    let mut rig = Rig::new();
    rig.run(4000);
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Off);
    rig.assert_undelayed(0, rig.out.len());
}

#[test]
fn the_output_is_the_cleaned_input_after_the_reported_delay() {
    let mut rig = Rig::new();
    rig.run(1000);
    rig.enable(true, 1.0);
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Loading);
    rig.engage();
    let status = rig.handle.shared().noise[0].status();
    assert_eq!(status.delay_frames as usize, rig.delay());
    assert_eq!(status.misses, 0);
    let from = rig.out.len();
    rig.run(3000);
    rig.assert_cleaned(from, rig.out.len(), 1.0);
    assert_eq!(rig.handle.shared().noise[0].status().misses, 0);
    rig.assert_smooth(BLOCK * 2);
}

#[test]
fn the_strength_reaches_the_denoiser() {
    let mut rig = Rig::new();
    rig.enable(true, 0.25);
    rig.engage();
    assert_eq!(f32::from_bits(rig.probe.strength.load(Ordering::Relaxed)), 0.25);
    rig.enable(true, 0.5);
    rig.run_until("the new strength", |rig| f32::from_bits(rig.probe.strength.load(Ordering::Relaxed)) == 0.5);
    rig.run(rig.delay() + 2000);
    let (from, to) = (rig.out.len() - 1500, rig.out.len());
    rig.assert_cleaned(from, to, 0.5);
}

#[test]
fn a_stalled_worker_plays_the_delayed_dry_signal_and_recovers() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.run(4 * rig.delay());
    let status = rig.handle.shared().noise[0].status();
    assert!(status.misses > 0);
    assert_eq!(status.state, NoiseState::Active);
    let end = rig.out.len();
    rig.assert_dry_delayed(end - 1000, end);

    rig.probe.hold.store(false, Ordering::Relaxed);
    rig.run(rig.delay() + 3000);
    let end = rig.out.len();
    rig.assert_cleaned(end - 1500, end, 1.0);
    rig.assert_smooth(BLOCK * 2);
}

#[test]
fn disabling_fades_back_to_the_dry_signal_and_detaches() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    let disabled_at = rig.out.len();
    rig.enable(false, 1.0);
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Off);
    rig.run(2000);
    let end = rig.out.len();
    rig.assert_undelayed(end - 1000, end);
    assert_eq!(rig.handle.shared().noise[0].status().delay_frames, 0);
    rig.assert_smooth(BLOCK * 2);
    assert!(rig.out.len() > disabled_at);

    let mut retired = 0;
    while let Ok(item) = rig.handle.retired_for_tests() {
        retired += matches!(item, Retired::Insert(_)) as usize;
    }
    assert_eq!(retired, 1);
    rig.wait_for("the worker to stop", || rig.probe.dropped.load(Ordering::Relaxed));

    rig.probe.dropped.store(false, Ordering::Relaxed);
    rig.enable(true, 1.0);
    rig.engage();
    let end = rig.out.len();
    rig.run(1500);
    rig.assert_cleaned(end, rig.out.len(), 1.0);
}

#[test]
fn closing_the_mic_resets_the_insert_and_it_resumes_when_the_mic_returns() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    assert_eq!(rig.probe.resets.load(Ordering::Relaxed), 0);
    rig.close_mic();
    for _ in 0..8 {
        rig.step(false);
    }
    assert_eq!(rig.handle.shared().noise[0].status().delay_frames, 0);
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Loading);
    rig.wait_for("the denoiser reset", || rig.probe.resets.load(Ordering::Relaxed) == 1);
    let silent = rig.out.len() - 4 * BLOCK;
    assert!(rig.out[silent..].iter().all(|v| *v == 0.0));

    rig.open_mic();
    rig.engage();
    let end = rig.out.len();
    rig.run(1500);
    rig.assert_cleaned(end, rig.out.len(), 1.0);
    assert_eq!(rig.probe.resets.load(Ordering::Relaxed), 1);
}

#[test]
fn the_channel_meter_reads_the_raw_mic_and_the_sends_read_the_cleaned_one() {
    let mut rig = Rig::new();
    rig.enable(true, 0.25);
    rig.engage();
    rig.run(rig.delay() + 2000);
    let shared = Arc::clone(rig.handle.shared());
    let meters = &shared.meters;
    meters.take_channel(MIC_SLOT);
    meters.take_send(MIC_SLOT, Mix::Chat);
    meters.take_effect(MIC_SLOT, 0);
    rig.run(4000);
    let raw = meters.take_channel(MIC_SLOT)[0];
    let sent = meters.take_send(MIC_SLOT, Mix::Chat)[0];
    let processed = meters.take_effect(MIC_SLOT, 0)[0];
    assert!(raw > 0.45, "raw {raw}");
    assert!((processed - 0.25 * raw).abs() < 0.02, "processed {processed}");
    assert!((sent - 0.25 * raw).abs() < 0.02, "sent {sent}");
}

#[test]
fn a_denoiser_that_does_not_load_ends_in_failed() {
    let mut rig = Rig::new();
    let factory: DenoiserFactory = Arc::new(|| Err("no model".to_string()));
    rig.handle.shared().noise[0].set(true, 1.0, &factory);
    rig.run_until("the failure", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Failed);
    rig.run(500);
    rig.assert_undelayed(0, rig.out.len());
    rig.enable(false, 1.0);
    rig.enable(true, 1.0);
    rig.engage();
}

#[test]
fn the_whole_lifecycle_never_allocates_on_the_audio_thread_and_never_jumps() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.run(rig.delay() + 1000);
    rig.probe.hold.store(false, Ordering::Relaxed);
    rig.run(rig.delay() + 1000);
    rig.enable(false, 1.0);
    rig.run(2000);
    rig.enable(true, 1.0);
    rig.engage();
    rig.run(1000);
    rig.assert_smooth(BLOCK * 2);
}

#[test]
fn the_delay_follows_the_block_size_of_the_engine() {
    let delays: Vec<u32> = [256, 512].into_iter().map(|block| {
        let mut rig = Rig::with_block(block);
        rig.enable(true, 1.0);
        rig.engage();
        let status = rig.handle.shared().noise[0].status();
        assert_eq!(status.delay_frames as usize, LATENCY + HOP + block + 96);
        assert_eq!(status.misses, 0);
        let from = rig.out.len();
        rig.run(3000);
        rig.assert_cleaned(from, rig.out.len(), 1.0);
        status.delay_frames
    }).collect();
    assert!(delays[0] < delays[1]);
    assert!((delays[1] as usize) < LATENCY + HOP + 1024);
}

#[test]
fn a_block_bigger_than_the_old_margin_is_cleaned_without_misses() {
    let mut rig = Rig::with_block(2048);
    rig.enable(true, 1.0);
    rig.engage();
    assert_eq!(rig.handle.shared().noise[0].status().delay_frames as usize, LATENCY + HOP + 2048 + 96);
    let from = rig.out.len();
    rig.run(8 * 2048);
    rig.assert_cleaned(from, rig.out.len(), 1.0);
    assert_eq!(rig.handle.shared().noise[0].status().misses, 0);
}

#[test]
fn smaller_blocks_keep_the_delay_and_bigger_ones_restart_the_insert_with_a_longer_one() {
    let mut rig = Rig::with_block(256);
    rig.enable(true, 1.0);
    rig.engage();
    let first = rig.delay();
    for block in [128, 64, 200, 256, 100] {
        rig.block = block;
        rig.run(2000);
        assert_eq!(rig.handle.shared().noise[0].status().delay_frames as usize, first);
        assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Active);
    }
    let from = rig.out.len();
    rig.run(2000);
    rig.assert_cleaned_after(from, rig.out.len(), 1.0, first);
    assert_eq!(rig.handle.shared().noise[0].status().misses, 0);

    rig.block = 1024;
    rig.run_until("the longer delay", |rig| rig.handle.shared().noise[0].status().delay_frames as usize == rig.delay());
    rig.engage();
    let misses = rig.handle.shared().noise[0].status().misses;
    let from = rig.out.len();
    rig.run(6000);
    rig.assert_cleaned(from, rig.out.len(), 1.0);
    assert_eq!(rig.handle.shared().noise[0].status().misses, misses);
    rig.assert_smooth(BLOCK * 2);
}

#[test]
fn a_delay_that_does_not_fit_fails_and_leaves_the_mic_dry() {
    let mut rig = Rig::with_block(16_000);
    rig.enable(true, 1.0);
    rig.run_until("the failure", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Failed);
    rig.run(32_000);
    assert_eq!(rig.handle.shared().noise[0].status().delay_frames, 0);
    rig.assert_undelayed(0, rig.out.len());
}

#[test]
fn an_input_overflow_ends_in_failed_and_is_tried_again_only_after_off_and_on() {
    let mut rig = Rig::with_block(2048);
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.run_until("the failure", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Failed);
    rig.probe.hold.store(false, Ordering::Relaxed);
    rig.run(8 * 2048);
    let loads = rig.probe.loads.load(Ordering::Relaxed);
    for _ in 0..5 {
        rig.enable(true, 0.5);
        rig.run(2048);
    }
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Failed);
    assert_eq!(rig.probe.loads.load(Ordering::Relaxed), loads);
    assert_eq!(rig.handle.shared().noise[0].status().delay_frames, 0);
    rig.wait_for("the worker to stop", || rig.probe.dropped.load(Ordering::Relaxed));

    rig.enable(false, 1.0);
    rig.enable(true, 1.0);
    rig.engage();
    assert_eq!(rig.probe.loads.load(Ordering::Relaxed), loads + 1);
}

#[test]
fn the_worker_stops_after_a_disable_without_the_control_side_collecting_it() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.enable(false, 1.0);
    rig.run(2000);
    rig.wait_for("the worker to stop", || rig.probe.dropped.load(Ordering::Relaxed));
}

#[test]
fn turning_it_on_and_off_at_any_moment_ends_up_wanted_and_attached() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    let shared = Arc::clone(rig.handle.shared());
    let factory = Arc::clone(&rig.factory);
    let toggler = thread::spawn(move || {
        for i in 0..400 {
            shared.noise[0].set(i % 2 == 1, 1.0, &factory);
            thread::sleep(Duration::from_micros(150 + 37 * (i % 7)));
        }
        shared.noise[0].set(true, 1.0, &factory);
    });
    while !toggler.is_finished() {
        rig.step(true);
    }
    toggler.join().unwrap();
    rig.engage();
    assert_eq!(rig.handle.shared().noise[0].status().state, NoiseState::Active);
}

#[test]
fn a_denoiser_error_plays_the_delayed_dry_signal_and_counts_misses() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.fail.store(true, Ordering::Relaxed);
    rig.run(2 * rig.delay());
    assert!(rig.handle.shared().noise[0].status().misses > 0);
    let end = rig.out.len();
    rig.assert_dry_delayed(end - 1000, end);

    rig.probe.fail.store(false, Ordering::Relaxed);
    rig.run(rig.delay() + 3000);
    let end = rig.out.len();
    rig.assert_cleaned(end - 1500, end, 1.0);
    rig.assert_smooth(BLOCK * 2);
}

#[test]
fn the_warm_up_after_a_start_is_not_a_miss() {
    let mut rig = Rig::new();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.enable(true, 1.0);
    rig.run_until("the insert to run", |rig| rig.handle.shared().noise[0].status().delay_frames > 0);
    rig.run(2 * rig.delay());
    assert_eq!(rig.handle.shared().noise[0].status().misses, 0);
    rig.probe.hold.store(false, Ordering::Relaxed);
    rig.engage();
}

#[test]
fn an_off_and_on_during_the_fade_of_a_failed_insert_tries_again() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.run_until("the failure", |rig| rig.handle.shared().noise[0].status().state == NoiseState::Failed);
    let loads = rig.probe.loads.load(Ordering::Relaxed);
    rig.enable(false, 1.0);
    rig.enable(true, 1.0);
    rig.probe.hold.store(false, Ordering::Relaxed);
    rig.engage();
    assert_eq!(rig.probe.loads.load(Ordering::Relaxed), loads + 1);
    let from = rig.out.len();
    rig.run(3000);
    rig.assert_cleaned(from, rig.out.len(), 1.0);
}

#[test]
fn the_miss_count_starts_again_for_an_insert_given_to_another_effect() {
    let mut rig = Rig::new();
    rig.enable(true, 1.0);
    rig.engage();
    rig.probe.hold.store(true, Ordering::Relaxed);
    rig.run(4 * rig.delay());
    assert!(rig.handle.shared().noise[0].status().misses > 0);
    rig.handle.shared().noise[0].reset_misses();
    assert_eq!(rig.handle.shared().noise[0].status().misses, 0);
    rig.probe.hold.store(false, Ordering::Relaxed);
}
