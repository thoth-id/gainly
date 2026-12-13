//! The noise suppression insert (ADR-0040), one of the fixed pool a chain can use (ADR-0042). The audio thread downmixes the mic to
//! mono, hands it to a worker thread that runs a `Denoiser` in hops, and plays the cleaned
//! samples back after a fixed delay. It never waits for the worker: when a cleaned sample is not
//! there in time it plays the equally delayed dry one, with a short crossfade on every switch.
//!
//! Timeline, in frames since the insert started running: the audio side writes input sample `t`
//! at time `t` and plays the cleaned input sample `t - delay_frames`, which is output sample
//! `t - lag` of the worker (`lag` is the hop plus the engine block plus a wake up allowance).
//! `delay_frames` is the denoiser's latency plus `lag`. The block is the one the engine runs
//! with when the insert starts; a bigger block later fades the insert out and restarts it with a
//! longer delay.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::denoiser::DenoiserFactory;
use crate::frames::{CHANNELS, MAX_BLOCK_FRAMES, SAMPLE_RATE};

const RING_FRAMES: usize = SAMPLE_RATE as usize;
const MAX_HOP_FRAMES: usize = 2048;
/// Frames of delay line allocated for the insert. A denoiser that needs more fails to load.
pub const MAX_DELAY_FRAMES: usize = 16_384;
/// Extra delay for the wake up of the worker, 2 ms.
pub const WAKE_FRAMES: usize = 96;
/// Block sizes are rounded up to this, so small changes in the block size do not restart the insert.
const BLOCK_STEP_FRAMES: usize = 64;
/// Length of every wet and dry switch, 8 ms.
const CROSSFADE_FRAMES: f32 = 384.0;
const WORKER_IDLE: Duration = Duration::from_millis(1);
const NOT_SYNCED: u32 = u32::MAX;
/// Output sample that stands for a hop the denoiser failed on. It keeps the output aligned with the input.
const GAP: f32 = f32::NAN;
const QUEUE_CAPACITY: usize = 4;

/// The delay the mic gets with a denoiser of `latency_frames` and `hop_frames` on an engine that
/// runs blocks of up to `block_frames`.
pub fn delay_frames(latency_frames: usize, hop_frames: usize, block_frames: usize) -> usize {
    latency_frames + lag_frames(hop_frames, block_frames)
}

fn lag_frames(hop_frames: usize, block_frames: usize) -> usize {
    hop_frames + block_frames.next_multiple_of(BLOCK_STEP_FRAMES) + WAKE_FRAMES
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseState {
    Off,
    /// Wanted, but the model is loading or the first cleaned audio has not arrived.
    Loading,
    Active,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoiseStatus {
    pub state: NoiseState,
    /// Delay the mic has now, in frames. Zero while the insert is off or not yet playing.
    pub delay_frames: u32,
    /// Frames played dry because the worker was late, since the app started.
    pub misses: u64,
}

struct Settings {
    wanted: AtomicBool,
    strength: AtomicU32,
    attached: AtomicBool,
    /// Id of the latest insert spawned, and of the latest one that failed (0 for none). Only the
    /// latest insert's failure counts, so a stale worker cannot spoil a newer insert.
    generation: AtomicU64,
    failed_generation: AtomicU64,
    engaged: AtomicBool,
    misses: AtomicU64,
    delay_frames: AtomicU32,
}

/// The control side of the insert, in `Shared`. `set` is idempotent: call it again with the
/// same values to attach an insert that went away, for example after the engine was rebuilt.
pub struct NoiseSuppression {
    settings: Arc<Settings>,
    queue: Mutex<Producer<Box<MicInsert>>>,
}

impl Settings {
    fn failed(&self) -> bool {
        let failed = self.failed_generation.load(Ordering::Acquire);
        failed != 0 && failed == self.generation.load(Ordering::Acquire)
    }
}

impl NoiseSuppression {
    pub(crate) fn new() -> (NoiseSuppression, Consumer<Box<MicInsert>>) {
        let (queue, inserts) = RingBuffer::new(QUEUE_CAPACITY);
        let settings = Arc::new(Settings {
            wanted: AtomicBool::new(false),
            strength: AtomicU32::new(1.0_f32.to_bits()),
            attached: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            failed_generation: AtomicU64::new(0),
            engaged: AtomicBool::new(false),
            misses: AtomicU64::new(0),
            delay_frames: AtomicU32::new(0),
        });
        (NoiseSuppression { settings, queue: Mutex::new(queue) }, inserts)
    }

    /// Turns the insert on or off and sets its strength (0 to 1). Turning it on attaches a new
    /// insert whose worker loads the model; turning it off fades the insert out and detaches it.
    /// A load that failed is tried again only after an off and on.
    pub fn set(&self, enabled: bool, strength: f32, factory: &DenoiserFactory) {
        let settings = &self.settings;
        let strength = if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 0.0 };
        settings.strength.store(strength.to_bits(), Ordering::Relaxed);
        let was_enabled = settings.wanted.swap(enabled, Ordering::SeqCst);
        let retry = !was_enabled;
        let failed = settings.failed();
        let attached = settings.attached.load(Ordering::SeqCst);
        // An off and on always tries again, even over a failed insert that is still fading out:
        // the new insert then replaces it in the engine.
        if !enabled || (attached && !(retry && failed)) || (failed && !retry) {
            return;
        }
        let id = settings.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let Ok(insert) = MicInsert::spawn(Arc::clone(settings), Arc::clone(factory), id) else {
            settings.failed_generation.fetch_max(id, Ordering::Release);
            return;
        };
        settings.attached.store(true, Ordering::SeqCst);
        let mut queue = self.queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if queue.push(insert).is_err() {
            settings.attached.store(false, Ordering::SeqCst);
        }
    }

    /// Starts the miss count again, for an insert that now works for another effect.
    pub fn reset_misses(&self) {
        self.settings.misses.store(0, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn attached(&self) -> bool {
        self.settings.attached.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> NoiseStatus {
        let settings = &self.settings;
        let state = if !settings.wanted.load(Ordering::Acquire) {
            NoiseState::Off
        } else if settings.failed() {
            NoiseState::Failed
        } else if settings.engaged.load(Ordering::Relaxed) {
            NoiseState::Active
        } else {
            NoiseState::Loading
        };
        NoiseStatus {
            state,
            delay_frames: settings.delay_frames.load(Ordering::Relaxed),
            misses: settings.misses.load(Ordering::Relaxed),
        }
    }
}

/// What the worker tells the audio thread and the other way round.
struct Link {
    id: u64,
    failed: AtomicBool,
    /// Bumped by the audio thread when the signal stops. The worker flushes and answers in `synced`.
    epoch: AtomicU32,
    synced: AtomicU32,
    stop: AtomicBool,
    hop: AtomicU32,
    latency: AtomicU32,
    processed: AtomicU64,
}

/// The audio side of the insert plus the handle of its worker. Dropping it stops the worker
/// without waiting for it, so it is safe to drop where a model may still be loading.
pub struct MicInsert {
    settings: Arc<Settings>,
    link: Arc<Link>,
    input: Producer<f32>,
    output: Consumer<f32>,
    mono: Vec<f32>,
    delay: Vec<f32>,
    epoch: u32,
    running: bool,
    delay_frames: usize,
    lag: usize,
    block_frames: usize,
    regrow: bool,
    delay_pos: usize,
    time: usize,
    next_wet: usize,
    wet_gain: f32,
    bypass_gain: f32,
    held: f32,
    wet_seen: bool,
    block_misses: u64,
}

impl Drop for MicInsert {
    fn drop(&mut self) {
        self.link.stop.store(true, Ordering::Release);
    }
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target { (value + step).min(target) } else { (value - step).max(target) }
}

impl MicInsert {
    fn spawn(settings: Arc<Settings>, factory: DenoiserFactory, id: u64) -> io::Result<Box<MicInsert>> {
        let (input_tx, input_rx) = RingBuffer::new(RING_FRAMES);
        let (output_tx, output_rx) = RingBuffer::new(RING_FRAMES);
        let link = Arc::new(Link {
            id,
            failed: AtomicBool::new(false),
            epoch: AtomicU32::new(0),
            synced: AtomicU32::new(NOT_SYNCED),
            stop: AtomicBool::new(false),
            hop: AtomicU32::new(0),
            latency: AtomicU32::new(0),
            processed: AtomicU64::new(0),
        });
        let worker = Worker { factory, input: input_rx, output: output_tx, settings: Arc::clone(&settings), link: Arc::clone(&link) };
        thread::Builder::new().name("noise-suppression".to_string()).spawn(move || worker.run())?;
        Ok(Box::new(MicInsert {
            settings,
            link,
            input: input_tx,
            output: output_rx,
            mono: vec![0.0; MAX_BLOCK_FRAMES],
            delay: vec![0.0; MAX_DELAY_FRAMES * CHANNELS],
            epoch: 0,
            running: false,
            delay_frames: 0,
            lag: 0,
            block_frames: 0,
            regrow: false,
            delay_pos: 0,
            time: 0,
            next_wet: 0,
            wet_gain: 0.0,
            bypass_gain: 0.0,
            held: 0.0,
            wet_seen: false,
            block_misses: 0,
        }))
    }

    /// Tells the worker to stop. Called when the audio side lets go of the insert, which may sit
    /// in the retired queue for a while.
    pub(crate) fn release(&self) {
        self.link.stop.store(true, Ordering::Release);
    }

    fn fail(&self) {
        self.link.failed.store(true, Ordering::Release);
        self.settings.failed_generation.fetch_max(self.link.id, Ordering::Release);
    }

    fn wanted(&self) -> bool {
        self.settings.wanted.load(Ordering::SeqCst) && !self.link.failed.load(Ordering::Acquire)
    }

    /// Cleans `buffer` (interleaved stereo) in place. `open` is false while the mic input is
    /// closed (ADR-0018): the insert then flushes and waits for the signal to come back.
    /// Returns true when the insert is off and faded out, so it can be detached. Real-time safe.
    pub(crate) fn process(&mut self, buffer: &mut [f32], open: bool) -> bool {
        let wanted = self.wanted();
        if !open {
            self.stop_running();
        } else {
            let frames = buffer.len() / CHANNELS;
            if self.running && frames > self.block_frames {
                self.regrow = true;
            }
            if !self.running {
                self.start(frames);
            }
        }
        let want = if self.running { self.run(buffer, wanted) } else { wanted };
        if self.regrow && self.bypass_gain == 0.0 {
            self.stop_running();
        }
        let mut done = !want && self.bypass_gain == 0.0;
        if done {
            self.settings.attached.store(false, Ordering::SeqCst);
            if self.wanted() {
                // Turned on again while this insert was going away: keep it.
                self.settings.attached.store(true, Ordering::SeqCst);
                done = false;
            } else {
                self.detach();
            }
        }
        done
    }

    /// Lets go of the insert: the worker stops and the control side may attach a new one. Called
    /// when the insert is retired, which happens while its channel plays nothing through it.
    pub(crate) fn detach(&self) {
        self.settings.attached.store(false, Ordering::SeqCst);
        self.stop();
    }

    /// Stops the worker and clears the status, without touching `attached`: the control side may
    /// have attached a new insert since it was cleared.
    fn stop(&self) {
        self.release();
        self.settings.engaged.store(false, Ordering::Relaxed);
        self.settings.delay_frames.store(0, Ordering::Relaxed);
    }

    /// Retires an insert the control side no longer uses, unless it takes it again meanwhile.
    /// `used` is read after the insert is marked as not attached: `NoiseSuppression::set` only
    /// skips attaching a new insert when it still sees the old one as attached, and the control
    /// side marks the insert as used before it calls `set`, so one of the two always sees the other.
    /// Returns whether the insert was detached.
    pub(crate) fn detach_unless(&self, used: impl FnOnce() -> bool) -> bool {
        self.settings.attached.store(false, Ordering::SeqCst);
        if used() {
            self.settings.attached.store(true, Ordering::SeqCst);
            return false;
        }
        self.stop();
        true
    }

    /// Forgets the signal heard so far, as when the input closes. For an insert that moves to
    /// another channel.
    pub(crate) fn restart(&mut self) {
        self.stop_running();
    }

    fn start(&mut self, frames: usize) {
        if self.link.synced.load(Ordering::Acquire) != self.epoch {
            return;
        }
        let hop = self.link.hop.load(Ordering::Relaxed) as usize;
        let latency = self.link.latency.load(Ordering::Relaxed) as usize;
        self.block_frames = frames.next_multiple_of(BLOCK_STEP_FRAMES);
        self.lag = lag_frames(hop, frames);
        self.delay_frames = latency + self.lag;
        if self.delay_frames > MAX_DELAY_FRAMES {
            self.fail();
            return;
        }
        while self.output.pop().is_ok() {}
        self.delay[..self.delay_frames * CHANNELS].fill(0.0);
        self.delay_pos = 0;
        self.time = 0;
        self.next_wet = 0;
        self.wet_gain = 0.0;
        self.bypass_gain = 0.0;
        self.held = 0.0;
        self.wet_seen = false;
        self.running = true;
        self.settings.delay_frames.store(self.delay_frames as u32, Ordering::Relaxed);
    }

    fn stop_running(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.regrow = false;
        self.epoch = self.epoch.wrapping_add(1);
        self.link.epoch.store(self.epoch, Ordering::Release);
        self.bypass_gain = 0.0;
        self.wet_gain = 0.0;
        self.settings.engaged.store(false, Ordering::Relaxed);
        self.settings.delay_frames.store(0, Ordering::Relaxed);
    }

    /// Returns whether the insert is still wanted.
    fn run(&mut self, buffer: &mut [f32], wanted: bool) -> bool {
        let frames = buffer.len() / CHANNELS;
        for (mono, frame) in self.mono.iter_mut().zip(buffer.chunks_exact(CHANNELS)) {
            *mono = 0.5 * (frame[0] + frame[1]);
        }
        let (_, dropped) = self.input.push_partial_slice(&self.mono[..frames]);
        if !dropped.is_empty() {
            self.fail();
        }
        let want = wanted && !self.link.failed.load(Ordering::Acquire);

        let step = 1.0 / CROSSFADE_FRAMES;
        for frame in buffer.chunks_exact_mut(CHANNELS) {
            let slot = self.delay_pos * CHANNELS;
            let dry = [self.delay[slot], self.delay[slot + 1]];
            self.delay[slot] = frame[0];
            self.delay[slot + 1] = frame[1];
            self.delay_pos += 1;
            if self.delay_pos == self.delay_frames {
                self.delay_pos = 0;
            }

            let wet = self.pull_wet();
            if let Some(sample) = wet {
                self.held = sample;
                self.wet_seen = true;
            }
            self.wet_gain = approach(self.wet_gain, if wet.is_some() { 1.0 } else { 0.0 }, step);
            let engage = want && !self.regrow && self.wet_seen && self.time >= self.delay_frames;
            self.bypass_gain = approach(self.bypass_gain, if engage { 1.0 } else { 0.0 }, step);
            for (sample, dry) in frame.iter_mut().zip(dry) {
                let cleaned = self.wet_gain * self.held + (1.0 - self.wet_gain) * dry;
                *sample = (1.0 - self.bypass_gain) * *sample + self.bypass_gain * cleaned;
            }
            self.time += 1;
        }
        if self.block_misses > 0 {
            self.settings.misses.fetch_add(self.block_misses, Ordering::Relaxed);
            self.block_misses = 0;
        }
        self.settings.engaged.store(want && !self.regrow && self.wet_seen && self.time >= self.delay_frames, Ordering::Relaxed);
        want
    }

    /// The cleaned sample for this frame, if the worker has it. Samples the worker made too late
    /// are dropped here so the stream catches up.
    fn pull_wet(&mut self) -> Option<f32> {
        if self.time < self.lag {
            return None;
        }
        let index = self.time - self.lag;
        while self.next_wet < index {
            if self.output.pop().is_err() {
                break;
            }
            self.next_wet += 1;
        }
        let popped = if self.next_wet == index { self.output.pop().ok() } else { None };
        if popped.is_some() {
            self.next_wet += 1;
        }
        let wet = popped.filter(|sample| !sample.is_nan());
        if wet.is_none() && self.wet_seen {
            self.block_misses += 1;
        }
        wet
    }
}

struct Worker {
    factory: DenoiserFactory,
    input: Consumer<f32>,
    output: Producer<f32>,
    settings: Arc<Settings>,
    link: Arc<Link>,
}

impl Worker {
    fn run(mut self) {
        let loaded = (self.factory)().ok().filter(|denoiser| {
            let hop = denoiser.hop_size();
            hop > 0 && hop <= MAX_HOP_FRAMES && denoiser.latency_frames() + hop + WAKE_FRAMES <= MAX_DELAY_FRAMES
        });
        if self.link.stop.load(Ordering::Acquire) {
            return;
        }
        let Some(mut denoiser) = loaded else {
            self.link.failed.store(true, Ordering::Release);
            self.settings.failed_generation.fetch_max(self.link.id, Ordering::Release);
            return;
        };
        let hop = denoiser.hop_size();
        self.link.hop.store(hop as u32, Ordering::Relaxed);
        self.link.latency.store(denoiser.latency_frames() as u32, Ordering::Relaxed);
        let mut strength = self.settings.strength.load(Ordering::Relaxed);
        denoiser.set_strength(f32::from_bits(strength));
        let mut epoch = self.link.epoch.load(Ordering::Acquire);
        self.link.synced.store(epoch, Ordering::Release);

        let mut block = vec![0.0_f32; hop];
        let mut cleaned = vec![0.0_f32; hop];
        while !self.link.stop.load(Ordering::Acquire) {
            let current = self.link.epoch.load(Ordering::Acquire);
            if current != epoch {
                epoch = current;
                while self.input.pop().is_ok() {}
                denoiser.reset();
                self.link.synced.store(epoch, Ordering::Release);
            }
            let wanted = self.settings.strength.load(Ordering::Relaxed);
            if wanted != strength {
                strength = wanted;
                denoiser.set_strength(f32::from_bits(strength));
            }
            let mut idle = true;
            while self.input.slots() >= hop && !self.link.stop.load(Ordering::Relaxed) {
                if self.input.pop_entire_slice(&mut block).is_err() {
                    break;
                }
                if denoiser.process(&block, &mut cleaned).is_err() {
                    cleaned.fill(GAP);
                }
                let _ = self.output.push_partial_slice(&cleaned);
                self.link.processed.fetch_add(hop as u64, Ordering::Release);
                idle = false;
            }
            if idle {
                thread::sleep(WORKER_IDLE);
            }
        }
    }
}
