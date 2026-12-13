use assert_no_alloc::assert_no_alloc;

use crate::bridge::{BridgeConfig, bridge};
use crate::chain::Stage;
use crate::engine::{Command, engine};
use crate::frames::{CHANNELS, SAMPLE_RATE, peak};
use crate::gain::to_dbfs;
use crate::dynamics::{CEILING, LOOKAHEAD_FRAMES, MAX_GAIN_DB, GainBlock, db_to_gain};
use crate::params::{MIC_SLOT, Mix};

const BLOCK: usize = 480;

fn sine(frames: usize, amplitude: f32, offset: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let v = ((i + offset) as f32 * 0.05).sin() * amplitude;
            [v, v]
        })
        .collect()
}

fn run(dynamics: &mut GainBlock, input: &[f32], target: f32) -> (Vec<f32>, f32) {
    let mut out = input.to_vec();
    let mut reduction = 0.0_f32;
    for block in out.chunks_mut(BLOCK * CHANNELS) {
        reduction = reduction.max(dynamics.process(block, target));
    }
    (out, reduction)
}

fn loudest(samples: &[f32]) -> f32 {
    let [left, right] = peak(samples);
    left.max(right)
}

#[test]
fn db_maps_to_linear_gain_inside_the_range() {
    assert_eq!(db_to_gain(0.0), 1.0);
    assert!((db_to_gain(6.0) - 1.9953).abs() < 1e-3);
    assert!((db_to_gain(MAX_GAIN_DB) - 10.0).abs() < 1e-4);
    assert_eq!(db_to_gain(-5.0), 1.0);
    assert!((db_to_gain(40.0) - 10.0).abs() < 1e-4);
    assert_eq!(db_to_gain(f32::NAN), 1.0);
}

#[test]
fn applies_the_gain_below_the_ceiling() {
    let mut dynamics = GainBlock::new();
    let target = db_to_gain(6.0);
    let input = sine(SAMPLE_RATE as usize, 0.1, 0);
    let (out, reduction) = run(&mut dynamics, &input, target);
    assert_eq!(reduction, 0.0);
    let settled = &out[SAMPLE_RATE as usize / 2 * CHANNELS..];
    assert!((loudest(settled) - 0.1 * target).abs() < 1e-3);
}

#[test]
fn passes_signals_below_the_ceiling_unchanged_after_the_lookahead() {
    let mut dynamics = GainBlock::new();
    let input = sine(10_000, 0.8, 0);
    let (out, reduction) = run(&mut dynamics, &input, 1.0);
    assert_eq!(reduction, 0.0);
    let shift = LOOKAHEAD_FRAMES * CHANNELS;
    assert!(out[..shift].iter().all(|s| *s == 0.0));
    assert_eq!(&out[shift..], &input[..input.len() - shift]);
}

#[test]
fn returns_to_unity_after_limiting() {
    let mut dynamics = GainBlock::new();
    let loud = sine(4_800, 1.0, 0);
    let (_, reduction) = run(&mut dynamics, &loud, db_to_gain(MAX_GAIN_DB));
    assert!(reduction > 10.0);
    let quiet = sine(96_000, 0.5, 0);
    let (_, reduction) = run(&mut dynamics, &quiet, 1.0);
    assert!(reduction > 0.0);
    let (out, settled) = run(&mut dynamics, &quiet, 1.0);
    assert_eq!(settled, 0.0);
    let shift = LOOKAHEAD_FRAMES * CHANNELS;
    assert_eq!(&out[shift..], &quiet[..quiet.len() - shift]);
}

#[test]
fn never_exceeds_the_ceiling_with_a_boosted_full_scale_input() {
    let mut dynamics = GainBlock::new();
    let target = db_to_gain(MAX_GAIN_DB);
    let mut input = sine(48_000, 1.0, 0);
    input[20_000..20_004].fill(1.0);
    input[30_001] = -1.0;
    let (out, reduction) = run(&mut dynamics, &input, target);
    assert!(loudest(&out) <= CEILING);
    assert!(reduction > 10.0);
}

#[test]
fn never_exceeds_the_ceiling_on_a_sudden_burst_after_silence() {
    let mut dynamics = GainBlock::new();
    let mut input = vec![0.0_f32; 4_000];
    input.extend(std::iter::repeat_n(1.0_f32, 2_000));
    input.extend(std::iter::repeat_n(0.0_f32, 4_000));
    let (out, _) = run(&mut dynamics, &input, db_to_gain(MAX_GAIN_DB));
    assert!(loudest(&out) <= CEILING);
    assert!(loudest(&out) > 0.8);
}

#[test]
fn the_two_channels_are_reduced_together() {
    let mut dynamics = GainBlock::new();
    let input: Vec<f32> = (0..10_000).flat_map(|_| [1.0_f32, 0.1]).collect();
    let (out, _) = run(&mut dynamics, &input, 1.0);
    let tail = &out[out.len() - 2 * CHANNELS..];
    assert!((tail[0] / tail[1] - 10.0).abs() < 0.01);
    assert!(tail[0] <= CEILING);
}

#[test]
fn recovers_after_a_peak() {
    let mut dynamics = GainBlock::new();
    let mut input = sine(2_000, 1.0, 0);
    input.extend(sine(48_000, 0.3, 0));
    let (out, _) = run(&mut dynamics, &input, 1.0);
    let end = &out[out.len() - 4_800 * CHANNELS..];
    assert!((loudest(end) - 0.3).abs() < 0.003);
}

#[test]
fn gain_changes_are_smooth() {
    let mut dynamics = GainBlock::new();
    let steady = vec![0.05_f32; 4_000 * CHANNELS];
    let (before, _) = run(&mut dynamics, &steady, 1.0);
    let (after, _) = run(&mut dynamics, &steady, db_to_gain(MAX_GAIN_DB));
    let all: Vec<f32> = before.iter().skip(LOOKAHEAD_FRAMES * CHANNELS).chain(after.iter()).copied().collect();
    let step = all.chunks_exact(CHANNELS).zip(all.chunks_exact(CHANNELS).skip(1)).map(|(a, b)| (b[0] - a[0]).abs()).fold(0.0_f32, f32::max);
    assert!(step < 0.01, "largest step {step}");
    assert!((all[all.len() - 2] - 0.5).abs() < 0.01);
}

#[test]
fn non_finite_input_stays_silent_and_bounded() {
    let mut dynamics = GainBlock::new();
    let mut input = sine(2_000, 0.5, 0);
    input[100] = f32::NAN;
    input[200] = f32::INFINITY;
    let (out, _) = run(&mut dynamics, &input, 1.0);
    assert!(out.iter().all(|s| s.is_finite() && s.abs() <= CEILING));
}

#[test]
fn the_engine_limits_the_mic_without_allocating() {
    let (mut engine, mut handle) = engine();
    let config = BridgeConfig { engine_rate: f64::from(SAMPLE_RATE), capacity_frames: 8192, target_frames: 0, nominal_ratio: 1.0, resample: false };
    let (mut producer, consumer, _) = bridge(&config).unwrap();
    assert!(handle.send(Command::SetInput(MIC_SLOT, Some(Box::new(consumer)))).is_ok());
    let shared = std::sync::Arc::clone(handle.shared());
    shared.params.set_target(MIC_SLOT, Mix::Chat, 1.0);
    shared.params.set_send_gain(MIC_SLOT, Mix::Chat, 1.0);
    shared.chains.set_layout(MIC_SLOT, &[Stage::Gain]);
    shared.chains.set_gain(MIC_SLOT, 0, db_to_gain(MAX_GAIN_DB));

    let mut out = vec![0.0_f32; BLOCK * CHANNELS];
    let mut loudest_out = 0.0_f32;
    for n in 0..100 {
        producer.push(&sine(BLOCK, 0.9, n * BLOCK));
        assert_no_alloc(|| engine.process(&mut out));
        loudest_out = loudest_out.max(loudest(&out));
    }
    assert!(loudest_out <= CEILING);
    assert!(loudest_out > 0.5);
    assert!(shared.meters.take_limiter(MIC_SLOT, 0) > 10.0);
    let processed = shared.meters.take_effect(MIC_SLOT, 0);
    assert!(processed[0] <= CEILING && processed[0] > 0.5);
    assert!(to_dbfs(processed[0]) <= -0.99);
    assert_eq!(shared.meters.take_limiter(MIC_SLOT, 0), 0.0);
}
