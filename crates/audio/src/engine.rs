use std::array;
use std::mem;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::bridge::{BridgeConsumer, BridgeProducer};
use crate::frames::{CHANNELS, MAX_BLOCK_FRAMES, peak};
use crate::mic_dynamics::MicDynamics;
use crate::mixer::Mixer;
use crate::noise::{MicInsert, NoiseSuppression};
use crate::params::{MAX_CHANNELS, MIC_SLOT, MIX_COUNT, Meters, Mix, MixerParams, SOUNDBOARD_SLOT};
use crate::shm::SharedInput;
use crate::soundboard::{PlayingSounds, SoundControl, Voices};

const QUEUE_CAPACITY: usize = 64;

/// State shared between the IO thread and the control side. Everything here is atomic.
pub struct Shared {
    pub params: MixerParams,
    pub meters: Meters,
    pub blocks: AtomicU64,
    pub playing: PlayingSounds,
    /// Soundboard commands. Only the control side locks it; the IO thread never does.
    pub sounds: Mutex<SoundControl>,
    pub noise: NoiseSuppression,
}

impl Shared {
    fn new(sounds: SoundControl, noise: NoiseSuppression) -> Shared {
        Shared {
            params: MixerParams::new(),
            meters: Meters::new(),
            blocks: AtomicU64::new(0),
            playing: PlayingSounds::new(),
            sounds: Mutex::new(sounds),
            noise,
        }
    }
}

/// Control to audio. Bridges are built off-thread and swapped in here.
pub enum Command {
    SetInput(usize, Option<Box<BridgeConsumer>>),
    /// A channel that reads the driver's shared memory instead of a bridge (ADR-0029). It takes
    /// precedence over the slot's bridge while it is set.
    SetShared(usize, Option<Box<SharedInput>>),
    SetPersonal(Option<Box<BridgeProducer>>),
    SetStream(Option<Box<BridgeProducer>>),
}

/// Audio to control. Replaced bridges travel back so they are freed off the IO thread.
pub enum Retired {
    Input(Box<BridgeConsumer>),
    Shared(Box<SharedInput>),
    Output(Box<BridgeProducer>),
    Insert(Box<MicInsert>),
}

/// The chat mix is returned to the caller (it is the master device's output); the personal and
/// stream mixes are pushed into their bridges.
pub struct Engine {
    shared: Arc<Shared>,
    commands: Consumer<Command>,
    retired: Producer<Retired>,
    inserts: Consumer<Box<MicInsert>>,
    insert: Option<Box<MicInsert>>,
    mic_dynamics: MicDynamics,
    inputs: [Option<Box<BridgeConsumer>>; MAX_CHANNELS],
    memory: [Option<Box<SharedInput>>; MAX_CHANNELS],
    /// Sample time after the last block, for callers that do not pass a time.
    clock: i64,
    personal: Option<Box<BridgeProducer>>,
    stream: Option<Box<BridgeProducer>>,
    voices: Voices,
    mixer: Mixer,
    input_buffers: Vec<f32>,
    mix_buffers: [Vec<f32>; 3],
    monitor_buffer: Vec<f32>,
    monitor_applied: [f32; MIX_COUNT],
}

pub struct EngineHandle {
    commands: Producer<Command>,
    retired: Consumer<Retired>,
    shared: Arc<Shared>,
}

pub fn engine() -> (Engine, EngineHandle) {
    let (voices, sounds) = Voices::new();
    let (noise, inserts) = NoiseSuppression::new();
    let shared = Arc::new(Shared::new(sounds, noise));
    let (command_tx, command_rx) = RingBuffer::new(QUEUE_CAPACITY);
    let (retired_tx, retired_rx) = RingBuffer::new(QUEUE_CAPACITY);
    let block = || vec![0.0_f32; MAX_BLOCK_FRAMES * CHANNELS];
    let engine = Engine {
        shared: Arc::clone(&shared),
        commands: command_rx,
        retired: retired_tx,
        inserts,
        insert: None,
        mic_dynamics: MicDynamics::new(),
        inputs: array::from_fn(|_| None),
        memory: array::from_fn(|_| None),
        clock: 0,
        personal: None,
        stream: None,
        voices,
        mixer: Mixer::new(),
        input_buffers: vec![0.0_f32; MAX_CHANNELS * MAX_BLOCK_FRAMES * CHANNELS],
        mix_buffers: [block(), block(), block()],
        monitor_buffer: block(),
        monitor_applied: [1.0, 0.0, 0.0],
    };
    (engine, EngineHandle { commands: command_tx, retired: retired_rx, shared })
}

impl EngineHandle {
    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        self.collect_retired();
        self.commands.push(command).map_err(|rtrb::PushError::Full(command)| command)
    }

    #[cfg(test)]
    pub(crate) fn retired_for_tests(&mut self) -> Result<Retired, rtrb::PopError> {
        self.retired.pop()
    }

    pub fn collect_retired(&mut self) {
        while let Ok(retired) = self.retired.pop() {
            drop(retired);
        }
    }
}

/// Sums the mixes into `out` with a gain ramp per mix, so switching what the headphones play
/// crossfades over the block instead of stepping.
fn monitor_mix(out: &mut [f32], mixes: [&[f32]; MIX_COUNT], applied: &mut [f32; MIX_COUNT], targets: [f32; MIX_COUNT]) {
    out.fill(0.0);
    let frames = out.len() / CHANNELS;
    if frames == 0 {
        return;
    }
    for ((mix, start), end) in mixes.into_iter().zip(applied.iter_mut()).zip(targets) {
        let from = mem::replace(start, end);
        if from == 0.0 && end == 0.0 {
            continue;
        }
        let step = (end - from) / frames as f32;
        for (i, (dst, src)) in out.chunks_exact_mut(CHANNELS).zip(mix.chunks_exact(CHANNELS)).enumerate() {
            let gain = from + step * (i + 1) as f32;
            dst[0] += src[0] * gain;
            dst[1] += src[1] * gain;
        }
    }
    for sample in out.iter_mut() {
        *sample = sample.clamp(-1.0, 1.0);
    }
}

impl Engine {
    /// Renders the next block when the caller has no clock of its own: the time is the frames
    /// served so far.
    pub fn process(&mut self, chat_out: &mut [f32]) {
        self.process_at(self.clock, chat_out);
    }

    /// Renders the chat mix into `chat_out` (interleaved stereo) and pushes the other mixes to
    /// their bridges. `sample_time` is the master device's sample time of the first frame, which
    /// the shared memory inputs are indexed by. Real-time safe: no locks, no allocation, no
    /// syscalls.
    pub fn process_at(&mut self, sample_time: i64, chat_out: &mut [f32]) {
        self.apply_commands();

        let frames = (chat_out.len() / CHANNELS).min(MAX_BLOCK_FRAMES);
        self.clock = sample_time + frames as i64;
        let samples = frames * CHANNELS;
        let (served, rest) = chat_out.split_at_mut(samples);
        rest.fill(0.0);

        let stride = MAX_BLOCK_FRAMES * CHANNELS;
        let mut insert_done = false;
        for (slot, (input, buffer)) in
            self.inputs.iter_mut().zip(self.input_buffers.chunks_exact_mut(stride)).enumerate()
        {
            let buffer = &mut buffer[..samples];
            let open = input.is_some() || self.memory[slot].is_some();
            match (input, &self.memory[slot]) {
                _ if slot == SOUNDBOARD_SLOT => self.voices.render(buffer, &self.shared.playing),
                (_, Some(memory)) => memory.read(sample_time, buffer),
                (Some(bridge), None) => bridge.read(buffer),
                (None, None) => buffer.fill(0.0),
            }
            let level = peak(buffer);
            self.shared.meters.record_channel(slot, level);
            let sent = if slot == MIC_SLOT {
                if let Some(insert) = self.insert.as_mut() {
                    insert_done = insert.process(buffer, open);
                }
                self.shared.meters.record_mic_denoised(peak(buffer));
                let reduction = self.mic_dynamics.process(buffer, self.shared.params.mic_gain());
                self.shared.meters.record_mic_limiter(reduction);
                let processed = peak(buffer);
                self.shared.meters.record_mic_processed(processed);
                processed
            } else {
                level
            };
            self.shared.meters.record_sends(slot, sent, self.shared.params.send_gains(slot));
        }
        if insert_done {
            if let Some(insert) = self.insert.take() {
                self.retire(Retired::Insert(insert));
            }
        }

        let buffers = &self.input_buffers;
        let inputs: [&[f32]; MAX_CHANNELS] = array::from_fn(|slot| &buffers[slot * stride..slot * stride + samples]);
        let [personal, chat, stream] = &mut self.mix_buffers;
        let (personal, chat, stream) = (&mut personal[..samples], &mut chat[..samples], &mut stream[..samples]);
        self.mixer.process_ramped(&self.shared.params.targets(), &self.shared.params.ramps(), inputs, [&mut *personal, &mut *chat, &mut *stream]);

        self.shared.meters.record_mix(Mix::Personal, peak(personal));
        self.shared.meters.record_mix(Mix::Chat, peak(chat));
        self.shared.meters.record_mix(Mix::Stream, peak(stream));
        served.copy_from_slice(chat);
        if let Some(bridge) = self.personal.as_mut() {
            let monitor = &mut self.monitor_buffer[..samples];
            monitor_mix(monitor, [&*personal, &*chat, &*stream], &mut self.monitor_applied, self.shared.params.monitor_gains());
            bridge.push(monitor);
        }
        if let Some(bridge) = self.stream.as_mut() {
            bridge.push(stream);
        }
        self.shared.blocks.fetch_add(1, Ordering::Relaxed);
    }

    fn apply_commands(&mut self) {
        self.voices.apply_commands();
        while let Ok(insert) = self.inserts.pop() {
            if let Some(old) = self.insert.replace(insert) {
                old.release();
                self.retire(Retired::Insert(old));
            }
        }
        while let Ok(command) = self.commands.pop() {
            let retired = match command {
                Command::SetInput(slot, bridge) => match self.inputs.get_mut(slot) {
                    Some(current) => mem::replace(current, bridge).map(Retired::Input),
                    None => bridge.map(Retired::Input),
                },
                Command::SetShared(slot, input) => match self.memory.get_mut(slot) {
                    Some(current) => mem::replace(current, input).map(Retired::Shared),
                    None => input.map(Retired::Shared),
                },
                Command::SetPersonal(bridge) => mem::replace(&mut self.personal, bridge).map(Retired::Output),
                Command::SetStream(bridge) => mem::replace(&mut self.stream, bridge).map(Retired::Output),
            };
            if let Some(retired) = retired {
                self.retire(retired);
            }
        }
    }

    fn retire(&mut self, retired: Retired) {
        // Dropping here would free memory on the IO thread; leaking is the lesser harm
        // and the queue is sized so this does not happen.
        if let Err(rtrb::PushError::Full(retired)) = self.retired.push(retired) {
            mem::forget(retired);
        }
    }
}
