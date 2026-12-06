//! Soundboard voices: decoded clips mixed into one channel slot. Clips are decoded off the IO
//! thread and arrive as `Arc<[f32]>` (interleaved stereo at the engine rate); the IO thread only
//! reads them. Finished or replaced clips go back on a queue so the last `Arc` is never dropped
//! on the IO thread (ADR-0003, ADR-0015).

use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rtrb::{Consumer, Producer, PushError, RingBuffer};

use crate::frames::CHANNELS;

pub const MAX_SOUNDS: usize = 64;
pub const VOICES: usize = 12;
/// Voices that can play at once. Starting another fades out the oldest.
pub const MAX_LIVE_VOICES: usize = 8;
/// Length of the fade that ends a stopped or stolen voice, in frames (5 ms at 48 kHz).
const RELEASE_FRAMES: u32 = 240;
/// Length of the fade at the start of a clip, in frames.
const ATTACK_FRAMES: usize = 64;
const QUEUE_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMode {
    Overlap,
    Restart,
    Toggle,
}

/// Control to audio. Sent on a queue of its own: the control thread owns the producer, so a
/// button press never waits for the device worker.
pub enum SoundCommand {
    Play { sound: usize, clip: Arc<[f32]>, gain: f32, mode: PlayMode },
    Stop(usize),
    StopAll,
}

pub struct SoundControl {
    commands: Producer<SoundCommand>,
    retired: Consumer<Arc<[f32]>>,
}

impl SoundControl {
    pub fn send(&mut self, command: SoundCommand) -> Result<(), SoundCommand> {
        self.collect_retired();
        self.commands.push(command).map_err(|PushError::Full(command)| command)
    }

    pub fn collect_retired(&mut self) {
        while let Ok(clip) = self.retired.pop() {
            drop(clip);
        }
    }
}

/// Where each sound is in its clip, for the control side. Frames played plus one, or zero when
/// the sound is not playing; when a sound has several voices, the newest one is reported.
pub struct PlayingSounds {
    positions: [AtomicU32; MAX_SOUNDS],
}

impl PlayingSounds {
    pub fn new() -> PlayingSounds {
        PlayingSounds { positions: std::array::from_fn(|_| AtomicU32::new(0)) }
    }

    /// Frames of the newest voice already played, or none when the sound is silent.
    pub fn position(&self, sound: usize) -> Option<u32> {
        let value = self.positions.get(sound)?.load(Ordering::Relaxed);
        value.checked_sub(1)
    }
}

impl Default for PlayingSounds {
    fn default() -> PlayingSounds {
        PlayingSounds::new()
    }
}

#[derive(Default)]
struct Voice {
    clip: Option<Arc<[f32]>>,
    sound: usize,
    position: usize,
    gain: f32,
    /// Frames of release left once the voice was told to stop.
    release: Option<u32>,
    started: u64,
}

impl Voice {
    fn live(&self) -> bool {
        self.clip.is_some() && self.release.is_none()
    }
}

pub struct Voices {
    voices: [Voice; VOICES],
    commands: Consumer<SoundCommand>,
    retired: Producer<Arc<[f32]>>,
    clock: u64,
}

impl Voices {
    pub fn new() -> (Voices, SoundControl) {
        let (command_tx, command_rx) = RingBuffer::new(QUEUE_CAPACITY);
        let (retired_tx, retired_rx) = RingBuffer::new(QUEUE_CAPACITY);
        let voices = Voices {
            voices: std::array::from_fn(|_| Voice::default()),
            commands: command_rx,
            retired: retired_tx,
            clock: 0,
        };
        (voices, SoundControl { commands: command_tx, retired: retired_rx })
    }

    pub fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                SoundCommand::Play { sound, clip, gain, mode } => self.play(sound, clip, gain, mode),
                SoundCommand::Stop(sound) => self.stop_sound(sound),
                SoundCommand::StopAll => self.voices.iter_mut().for_each(begin_release),
            }
        }
    }

    fn retire(&mut self, clip: Arc<[f32]>) {
        // Dropping here could free memory on the IO thread; leaking is the lesser harm and the
        // queue is sized so this does not happen.
        if let Err(PushError::Full(clip)) = self.retired.push(clip) {
            mem::forget(clip);
        }
    }

    fn stop_sound(&mut self, sound: usize) {
        for voice in self.voices.iter_mut().filter(|v| v.sound == sound) {
            begin_release(voice);
        }
    }

    fn play(&mut self, sound: usize, clip: Arc<[f32]>, gain: f32, mode: PlayMode) {
        if sound >= MAX_SOUNDS || clip.len() < CHANNELS {
            self.retire(clip);
            return;
        }
        if mode == PlayMode::Toggle && self.voices.iter().any(|v| v.live() && v.sound == sound) {
            self.stop_sound(sound);
            self.retire(clip);
            return;
        }
        if mode == PlayMode::Restart {
            self.stop_sound(sound);
        }
        if self.voices.iter().filter(|v| v.live()).count() >= MAX_LIVE_VOICES {
            if let Some(oldest) = self.voices.iter_mut().filter(|v| v.live()).min_by_key(|v| v.started) {
                begin_release(oldest);
            }
        }
        let slot = match self.voices.iter().position(|v| v.clip.is_none()) {
            Some(slot) => slot,
            // Every voice is busy: take the one closest to the end of its release.
            None => self
                .voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.release.unwrap_or(u32::MAX))
                .map_or(0, |(slot, _)| slot),
        };
        self.clock += 1;
        let old = mem::replace(
            &mut self.voices[slot],
            Voice { clip: Some(clip), sound, position: 0, gain, release: None, started: self.clock },
        );
        if let Some(old) = old.clip {
            self.retire(old);
        }
    }

    pub fn render(&mut self, out: &mut [f32], playing: &PlayingSounds) {
        out.fill(0.0);
        let mut newest = [(0_u64, 0_u32); MAX_SOUNDS];
        let mut finished = [false; VOICES];
        for (index, voice) in self.voices.iter_mut().enumerate() {
            let Some(clip) = voice.clip.as_ref() else { continue };
            let total = clip.len() / CHANNELS;
            let mut position = voice.position;
            for frame in out.chunks_exact_mut(CHANNELS) {
                if position >= total {
                    break;
                }
                let mut gain = voice.gain;
                if position < ATTACK_FRAMES {
                    gain *= (position + 1) as f32 / ATTACK_FRAMES as f32;
                }
                if let Some(left) = voice.release.as_mut() {
                    if *left == 0 {
                        break;
                    }
                    gain *= *left as f32 / RELEASE_FRAMES as f32;
                    *left -= 1;
                }
                frame[0] += clip[position * CHANNELS] * gain;
                frame[1] += clip[position * CHANNELS + 1] * gain;
                position += 1;
            }
            voice.position = position;
            if position >= total || voice.release == Some(0) {
                finished[index] = true;
            } else if voice.live() && voice.sound < MAX_SOUNDS && voice.started >= newest[voice.sound].0 {
                newest[voice.sound] = (voice.started, position as u32 + 1);
            }
        }
        for (index, done) in finished.iter().enumerate() {
            if *done {
                if let Some(clip) = self.voices[index].clip.take() {
                    self.retire(clip);
                }
            }
        }
        for (cell, (_, value)) in playing.positions.iter().zip(newest) {
            cell.store(value, Ordering::Relaxed);
        }
    }

    pub fn active(&self) -> usize {
        self.voices.iter().filter(|v| v.clip.is_some()).count()
    }
}

fn begin_release(voice: &mut Voice) {
    if voice.live() {
        voice.release = Some(RELEASE_FRAMES);
    }
}

#[cfg(test)]
mod tests {
    use assert_no_alloc::assert_no_alloc;

    use super::*;

    const BLOCK: usize = 256;

    fn clip(frames: usize, value: f32) -> Arc<[f32]> {
        vec![value; frames * CHANNELS].into()
    }

    fn block(voices: &mut Voices, playing: &PlayingSounds) -> Vec<f32> {
        let mut out = vec![9.0_f32; BLOCK * CHANNELS];
        assert_no_alloc(|| {
            voices.apply_commands();
            voices.render(&mut out, playing);
        });
        out
    }

    fn send(control: &mut SoundControl, command: SoundCommand) {
        assert!(control.send(command).is_ok());
    }

    fn play(sound: usize, clip: &Arc<[f32]>, mode: PlayMode) -> SoundCommand {
        SoundCommand::Play { sound, clip: Arc::clone(clip), gain: 1.0, mode }
    }

    fn settle(voices: &mut Voices, playing: &PlayingSounds) {
        for _ in 0..16 {
            block(voices, playing);
        }
    }

    #[test]
    fn a_clip_plays_to_its_end_then_goes_back_to_the_control_side() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let short = clip(300, 0.5);
        send(&mut control, play(3, &short, PlayMode::Overlap));
        let first = block(&mut voices, &playing);
        assert!(first[0] > 0.0 && first[0] < 0.5, "attack ramp");
        assert!((first[(ATTACK_FRAMES + 1) * CHANNELS] - 0.5).abs() < 1e-6);
        assert_eq!(playing.position(3), Some(BLOCK as u32));
        let second = block(&mut voices, &playing);
        assert!((second[0] - 0.5).abs() < 1e-6);
        assert_eq!(second[(300 - BLOCK) * CHANNELS], 0.0, "silent after the last frame");
        assert_eq!(playing.position(3), None);
        assert_eq!(voices.active(), 0);
        assert_eq!(Arc::strong_count(&short), 2);
        control.collect_retired();
        assert_eq!(Arc::strong_count(&short), 1);
    }

    #[test]
    fn overlap_adds_voices_and_the_oldest_is_stolen_when_full() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(10_000, 0.01);
        for sound in 0..MAX_LIVE_VOICES + 2 {
            send(&mut control, play(sound, &long, PlayMode::Overlap));
        }
        block(&mut voices, &playing);
        settle(&mut voices, &playing);
        assert_eq!(voices.active(), MAX_LIVE_VOICES);
        assert_eq!(playing.position(0), None, "oldest was stolen");
        assert_eq!(playing.position(1), None);
        assert!(playing.position(2).is_some());
        assert!(playing.position(MAX_LIVE_VOICES + 1).is_some());
        let out = block(&mut voices, &playing);
        assert!((out[0] - 0.01 * MAX_LIVE_VOICES as f32).abs() < 1e-5);
    }

    #[test]
    fn the_same_sound_can_overlap_itself() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(10_000, 0.1);
        send(&mut control, play(1, &long, PlayMode::Overlap));
        block(&mut voices, &playing);
        send(&mut control, play(1, &long, PlayMode::Overlap));
        let out = block(&mut voices, &playing);
        assert_eq!(voices.active(), 2);
        assert!(out[ATTACK_FRAMES * CHANNELS] > 0.19, "two voices add up");
        assert_eq!(playing.position(1), Some(BLOCK as u32), "newest voice is reported");
    }

    #[test]
    fn restart_replaces_the_voice_and_starts_from_the_top() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(10_000, 0.1);
        send(&mut control, play(1, &long, PlayMode::Restart));
        block(&mut voices, &playing);
        block(&mut voices, &playing);
        assert_eq!(playing.position(1), Some(2 * BLOCK as u32));
        send(&mut control, play(1, &long, PlayMode::Restart));
        block(&mut voices, &playing);
        assert_eq!(playing.position(1), Some(BLOCK as u32));
        settle(&mut voices, &playing);
        assert_eq!(voices.active(), 1, "the old voice faded out");
    }

    #[test]
    fn toggle_stops_a_playing_sound_and_starts_a_silent_one() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(10_000, 0.1);
        send(&mut control, play(5, &long, PlayMode::Toggle));
        block(&mut voices, &playing);
        assert!(playing.position(5).is_some());
        send(&mut control, play(5, &long, PlayMode::Toggle));
        block(&mut voices, &playing);
        settle(&mut voices, &playing);
        assert_eq!(playing.position(5), None);
        assert_eq!(voices.active(), 0);
        send(&mut control, play(5, &long, PlayMode::Toggle));
        block(&mut voices, &playing);
        assert!(playing.position(5).is_some(), "a third press starts it again");
        control.collect_retired();
        assert_eq!(Arc::strong_count(&long), 2, "the unused clip of the second press came back");
    }

    #[test]
    fn stop_and_stop_all_fade_out_without_a_step() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(10_000, 0.5);
        send(&mut control, play(1, &long, PlayMode::Overlap));
        send(&mut control, play(2, &long, PlayMode::Overlap));
        block(&mut voices, &playing);
        send(&mut control, SoundCommand::Stop(1));
        let out = block(&mut voices, &playing);
        let halfway = 0.5 + 0.5 * (240.0 - 100.0) / 240.0;
        assert!((out[100 * CHANNELS] - halfway).abs() < 1e-4, "one voice at full level, the other fading");
        assert!(playing.position(1).is_none());
        assert!(playing.position(2).is_some());
        send(&mut control, SoundCommand::StopAll);
        let out = block(&mut voices, &playing);
        let largest_step = out.chunks_exact(CHANNELS).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
        assert!(largest_step < 0.01, "release is a ramp, not a cut: {largest_step}");
        settle(&mut voices, &playing);
        assert_eq!(voices.active(), 0);
        assert_eq!(playing.position(2), None);
    }

    #[test]
    fn gain_scales_and_bad_input_is_ignored() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(1000, 1.0);
        send(&mut control, SoundCommand::Play { sound: 0, clip: Arc::clone(&long), gain: 0.25, mode: PlayMode::Overlap });
        send(&mut control, play(MAX_SOUNDS, &long, PlayMode::Overlap));
        send(&mut control, SoundCommand::Play { sound: 1, clip: Vec::new().into(), gain: 1.0, mode: PlayMode::Overlap });
        let out = block(&mut voices, &playing);
        assert!((out[ATTACK_FRAMES * CHANNELS] - 0.25).abs() < 1e-6);
        assert_eq!(voices.active(), 1);
        assert_eq!(playing.position(MAX_SOUNDS), None);
    }

    #[test]
    fn a_full_voice_set_still_accepts_a_new_sound() {
        let (mut voices, mut control) = Voices::new();
        let playing = PlayingSounds::new();
        let long = clip(100_000, 0.01);
        for round in 0..VOICES * 3 {
            send(&mut control, play(round % MAX_SOUNDS, &long, PlayMode::Overlap));
            block(&mut voices, &playing);
        }
        assert!(voices.active() <= VOICES);
        assert!(playing.position((VOICES * 3 - 1) % MAX_SOUNDS).is_some());
    }
}
