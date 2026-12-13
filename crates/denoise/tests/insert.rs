//! DeepFilterNet3 behind the engine's mic insert, on a generated signal, played in real time.

use std::thread;
use std::time::{Duration, Instant};

use audio::bridge::{BridgeConfig, bridge};
use audio::chain::Stage;
use audio::engine::{Command, engine};
use audio::frames::{CHANNELS, SAMPLE_RATE};
use audio::noise::NoiseState;
use audio::params::{MIC_SLOT, Mix};

const BLOCK: usize = 256;

fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
}

#[test]
fn the_insert_turns_steady_noise_down_with_the_real_model() {
    let (mut engine, mut handle) = engine();
    let config = BridgeConfig { engine_rate: f64::from(SAMPLE_RATE), capacity_frames: 8192, target_frames: 0, nominal_ratio: 1.0, resample: false };
    let (mut mic, consumer, _) = bridge(&config).unwrap();
    assert!(handle.send(Command::SetInput(MIC_SLOT, Some(Box::new(consumer)))).is_ok());
    handle.shared().params.set_target(MIC_SLOT, Mix::Chat, 1.0);
    handle.shared().chains.set_layout(MIC_SLOT, &[Stage::Noise(0)]);
    handle.shared().chains.set_noise_used(0, true);
    handle.shared().noise[0].set(true, 1.0, &denoise::factory());

    let mut state = 0x2545_f491_u32;
    let (mut heard, mut played) = (Vec::new(), Vec::new());
    let started = Instant::now();
    let mut active_at = None;
    while active_at.is_none_or(|at| heard.len() < at + SAMPLE_RATE as usize) {
        assert!(started.elapsed() < Duration::from_secs(20), "the insert never became active");
        if active_at.is_none() && handle.shared().noise[0].status().state == NoiseState::Active {
            active_at = Some(heard.len());
        }
        let block: Vec<f32> = (0..BLOCK)
            .flat_map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let v = 0.2 * ((state >> 8) as f32 / (1_u32 << 24) as f32 - 0.5);
                [v, v]
            })
            .collect();
        mic.push(&block);
        let mut chat = vec![0.0_f32; BLOCK * CHANNELS];
        engine.process(&mut chat);
        played.extend(block.chunks_exact(CHANNELS).map(|frame| frame[0]));
        heard.extend(chat.chunks_exact(CHANNELS).map(|frame| frame[0]));
        thread::sleep(Duration::from_micros(BLOCK as u64 * 1_000_000 / u64::from(SAMPLE_RATE)));
    }
    let tail = heard.len() - SAMPLE_RATE as usize / 2;
    assert!(energy(&heard[tail..]) < 0.2 * energy(&played[tail..]), "{} vs {}", energy(&heard[tail..]), energy(&played[tail..]));
}
