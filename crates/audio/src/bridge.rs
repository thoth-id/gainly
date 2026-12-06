use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable, Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::drift::{DriftConfig, DriftController};
use crate::frames::CHANNELS;

/// Resampler output chunk, in frames. The consumer drains it in pieces of any size.
const CHUNK_FRAMES: usize = 64;

#[derive(Clone, Debug)]
pub struct BridgeConfig {
    /// Sample rate of the engine side (the master device's rate), used to time the control loop.
    pub engine_rate: f64,
    pub capacity_frames: usize,
    pub target_frames: usize,
    /// Output rate over input rate at the nominal speed of both clocks. Ignored when `resample` is false.
    pub nominal_ratio: f64,
    /// False for a producer on the same clock as the consumer (same driver): plain copy, no drift.
    pub resample: bool,
}

/// Extra fill so the resampler's lookahead never starves the ring.
const RESAMPLER_MARGIN_FRAMES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Endpoint {
    pub sample_rate: f64,
    pub buffer_frames: u32,
    pub same_clock: bool,
    /// True when the device produces audio for the engine, false when it plays the engine's output.
    pub produces: bool,
}

impl BridgeConfig {
    /// Sizes a bridge between the master and a device. The fill target is one burst of the
    /// device plus one of the master plus the resampler margin: less underruns, more adds latency.
    pub fn between(master_rate: f64, master_buffer_frames: u32, device: Endpoint) -> BridgeConfig {
        let resample = !device.same_clock || device.sample_rate != master_rate;
        let burst = (device.buffer_frames + master_buffer_frames) as usize;
        let target_frames = burst + if resample { RESAMPLER_MARGIN_FRAMES } else { 0 };
        let nominal_ratio = if device.produces {
            master_rate / device.sample_rate
        } else {
            device.sample_rate / master_rate
        };
        BridgeConfig {
            engine_rate: master_rate,
            capacity_frames: (target_frames * 4).max(4096),
            target_frames,
            nominal_ratio,
            resample,
        }
    }
}

#[derive(Debug)]
pub enum BridgeError {
    Resampler(String),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::Resampler(message) => write!(f, "resampler: {message}"),
        }
    }
}

impl std::error::Error for BridgeError {}

pub struct BridgeStats {
    fill_frames: AtomicU32,
    ratio_bits: AtomicU64,
    underruns: AtomicU64,
    overruns: AtomicU64,
    primed: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BridgeSnapshot {
    pub fill_frames: u32,
    pub ratio: f64,
    pub underruns: u64,
    pub overruns: u64,
    pub primed: bool,
}

impl BridgeStats {
    fn new(ratio: f64) -> BridgeStats {
        BridgeStats {
            fill_frames: AtomicU32::new(0),
            ratio_bits: AtomicU64::new(ratio.to_bits()),
            underruns: AtomicU64::new(0),
            overruns: AtomicU64::new(0),
            primed: AtomicBool::new(false),
        }
    }

    pub fn snapshot(&self) -> BridgeSnapshot {
        BridgeSnapshot {
            fill_frames: self.fill_frames.load(Ordering::Relaxed),
            ratio: f64::from_bits(self.ratio_bits.load(Ordering::Relaxed)),
            underruns: self.underruns.load(Ordering::Relaxed),
            overruns: self.overruns.load(Ordering::Relaxed),
            primed: self.primed.load(Ordering::Relaxed),
        }
    }
}

pub struct BridgeProducer {
    ring: Producer<f32>,
    stats: Arc<BridgeStats>,
}

impl BridgeProducer {
    /// Pushes interleaved stereo frames. Frames that do not fit are dropped and counted.
    pub fn push(&mut self, samples: &[f32]) {
        let (_, dropped) = self.ring.push_partial_slice(samples);
        if !dropped.is_empty() {
            self.stats.overruns.fetch_add((dropped.len() / CHANNELS) as u64, Ordering::Relaxed);
        }
    }
}

struct Resampling {
    resampler: Async<f32>,
    nominal: f64,
    controller: DriftController,
    input: Vec<f32>,
    staging: Vec<f32>,
    staged_from: usize,
    staged_to: usize,
}

/// Read side of a bridge, on the clock of the device that consumes the audio. Reading a bridge
/// whose producer stopped, or that has not filled yet, yields silence.
pub struct BridgeConsumer {
    ring: Consumer<f32>,
    stats: Arc<BridgeStats>,
    target_frames: usize,
    engine_rate: f32,
    priming: bool,
    resampling: Option<Resampling>,
}

pub fn bridge(
    config: &BridgeConfig,
) -> Result<(BridgeProducer, BridgeConsumer, Arc<BridgeStats>), BridgeError> {
    let (producer, consumer) = RingBuffer::new(config.capacity_frames * CHANNELS);
    let nominal = if config.resample { config.nominal_ratio } else { 1.0 };
    let stats = Arc::new(BridgeStats::new(nominal));

    let resampling = if config.resample {
        let parameters = SincInterpolationParameters {
            sinc_len: 64,
            f_cutoff: None,
            oversampling_factor: 64,
            interpolation: SincInterpolationType::Linear,
            window: WindowFunction::BlackmanHarris2,
        };
        let resampler = Async::<f32>::new_sinc(
            nominal,
            1.05,
            &parameters,
            CHUNK_FRAMES,
            CHANNELS,
            FixedAsync::Output,
        )
        .map_err(|e| BridgeError::Resampler(e.to_string()))?;
        let input_len = resampler.input_frames_max() * CHANNELS;
        Some(Resampling {
            resampler,
            nominal,
            controller: DriftController::new(
                DriftConfig::new(config.target_frames as f32),
                config.engine_rate as f32,
            ),
            input: vec![0.0; input_len],
            staging: vec![0.0; CHUNK_FRAMES * CHANNELS],
            staged_from: 0,
            staged_to: 0,
        })
    } else {
        None
    };

    Ok((
        BridgeProducer { ring: producer, stats: Arc::clone(&stats) },
        BridgeConsumer {
            ring: consumer,
            stats: Arc::clone(&stats),
            target_frames: config.target_frames,
            engine_rate: config.engine_rate as f32,
            priming: true,
            resampling,
        },
        stats,
    ))
}

impl BridgeConsumer {
    /// Fills `out` (interleaved stereo) with the next frames. Real-time safe.
    pub fn read(&mut self, out: &mut [f32]) {
        let frames = out.len() / CHANNELS;
        let fill = self.ring.slots() / CHANNELS;
        self.stats.fill_frames.store(fill as u32, Ordering::Relaxed);

        if self.priming {
            if fill < self.target_frames {
                out.fill(0.0);
                return;
            }
            self.priming = false;
            self.stats.primed.store(true, Ordering::Relaxed);
        }

        let served = match self.resampling.as_mut() {
            None => Self::read_direct(&mut self.ring, out),
            Some(resampling) => {
                let relative =
                    resampling.controller.update(fill as f32, frames as f32 / self.engine_rate);
                let _ = resampling.resampler.set_resample_ratio_relative(relative, true);
                self.stats.ratio_bits.store((resampling.nominal * relative).to_bits(), Ordering::Relaxed);
                Self::read_resampled(&mut self.ring, resampling, out)
            }
        };

        if served < out.len() {
            out[served..].fill(0.0);
            self.stats.underruns.fetch_add(1, Ordering::Relaxed);
            self.stats.primed.store(false, Ordering::Relaxed);
            self.priming = true;
            if let Some(resampling) = self.resampling.as_mut() {
                resampling.resampler.reset();
                resampling.controller.reset();
                resampling.staged_from = 0;
                resampling.staged_to = 0;
            }
        }
    }

    fn read_direct(ring: &mut Consumer<f32>, out: &mut [f32]) -> usize {
        match ring.pop_entire_slice(out) {
            Ok(()) => out.len(),
            Err(_) => 0,
        }
    }

    /// Returns how many samples of `out` were written; less than `out.len()` means the ring ran dry.
    fn read_resampled(ring: &mut Consumer<f32>, state: &mut Resampling, out: &mut [f32]) -> usize {
        let mut written = 0;
        while written < out.len() {
            if state.staged_from == state.staged_to {
                if !Self::produce_chunk(ring, state) {
                    break;
                }
            }
            let available = state.staged_to - state.staged_from;
            let count = available.min(out.len() - written);
            out[written..written + count]
                .copy_from_slice(&state.staging[state.staged_from..state.staged_from + count]);
            state.staged_from += count;
            written += count;
        }
        written
    }

    fn produce_chunk(ring: &mut Consumer<f32>, state: &mut Resampling) -> bool {
        let needed = state.resampler.input_frames_next();
        let samples = needed * CHANNELS;
        if ring.slots() < samples || state.input.len() < samples {
            return false;
        }
        if ring.pop_entire_slice(&mut state.input[..samples]).is_err() {
            return false;
        }
        let Ok(input) = InterleavedSlice::new(&state.input[..samples], CHANNELS, needed) else {
            return false;
        };
        let Ok(mut output) = InterleavedSlice::new_mut(&mut state.staging[..], CHANNELS, CHUNK_FRAMES)
        else {
            return false;
        };
        match state.resampler.process_into_buffer(&input, &mut output, None) {
            Ok((_, produced)) => {
                state.staged_from = 0;
                state.staged_to = produced * CHANNELS;
                produced > 0
            }
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(resample: bool) -> BridgeConfig {
        BridgeConfig { engine_rate: 48_000.0, capacity_frames: 8192, target_frames: 512, nominal_ratio: 1.0, resample }
    }

    fn tone(frames: usize) -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let v = (i as f32 * 0.05).sin() * 0.5;
            [v, v]
        }).collect()
    }

    #[test]
    fn config_between_master_and_device() {
        let device = Endpoint { sample_rate: 44_100.0, buffer_frames: 512, same_clock: false, produces: true };
        let config = BridgeConfig::between(48_000.0, 256, device);
        assert!(config.resample);
        assert_eq!(config.target_frames, 512 + 256 + 128);
        assert!((config.nominal_ratio - 48_000.0 / 44_100.0).abs() < 1e-12);

        let output = BridgeConfig::between(48_000.0, 256, Endpoint { produces: false, ..device });
        assert!((output.nominal_ratio - 44_100.0 / 48_000.0).abs() < 1e-12);

        let driver = Endpoint { sample_rate: 48_000.0, buffer_frames: 512, same_clock: true, produces: true };
        let plain = BridgeConfig::between(48_000.0, 512, driver);
        assert!(!plain.resample);
        assert_eq!(plain.target_frames, 1024);
        assert_eq!(plain.capacity_frames, 4096);
    }

    #[test]
    fn silent_until_primed_then_passes_audio() {
        let (mut producer, mut consumer, stats) = bridge(&config(false)).unwrap();
        let mut out = vec![1.0; 256 * 2];
        consumer.read(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(stats.snapshot().underruns, 0);

        producer.push(&tone(1024));
        consumer.read(&mut out);
        assert!(out.iter().any(|s| s.abs() > 0.1));
        assert!(stats.snapshot().primed);
    }

    #[test]
    fn silence_after_producer_stops() {
        for resample in [false, true] {
            let (mut producer, mut consumer, stats) = bridge(&config(resample)).unwrap();
            producer.push(&tone(1024));
            let mut out = vec![0.0; 256 * 2];
            for _ in 0..40 {
                consumer.read(&mut out);
            }
            assert!(out.iter().all(|s| *s == 0.0), "resample={resample}");
            let snapshot = stats.snapshot();
            assert!(snapshot.underruns >= 1);
            assert!(!snapshot.primed);
        }
    }

    #[test]
    fn full_ring_counts_overruns() {
        let (mut producer, _consumer, stats) = bridge(&config(false)).unwrap();
        producer.push(&tone(8192 + 100));
        assert_eq!(stats.snapshot().overruns, 100);
    }
}
