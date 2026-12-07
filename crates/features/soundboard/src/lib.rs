//! The soundboard on the control side: the decoded clips, which engine slot each sound uses,
//! and the files under `<support>/sounds/`. Playing a sound is a command on the engine's own
//! queue (`Shared::sounds`), so it never waits for the device worker (ADR-0015).

use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use audio::engine::Shared;
use audio::frames::SAMPLE_RATE;
use audio::soundboard::{self, PlayMode, SoundCommand};
use control::files;
use control::{Context, DecodeSound, DecodedSound, Descriptor, Feature, Mailbox, Request, SoundUpload};
use model::{Command, MAX_SOUND_MS, Meters, Sound, SoundMode, State};
use platform::sync::lock;
use platform::{AudioDecoder, DECODED_SAMPLE_RATE};

pub const ID: &str = "builtin.soundboard";

const _: () = assert!(soundboard::MAX_SOUNDS == model::MAX_SOUNDS);
const _: () = assert!(DECODED_SAMPLE_RATE == SAMPLE_RATE);

const MAX_FRAMES: usize = (MAX_SOUND_MS as usize / 1000) * DECODED_SAMPLE_RATE as usize;

/// A stored sound the loader finished decoding at startup. The feature's mailbox also receives
/// `SoundUpload`: a sound the API already stored and decoded.
pub struct Clip {
    pub id: String,
    pub clip: Arc<[f32]>,
}

pub fn decoder(platform: Arc<dyn AudioDecoder>) -> DecodeSound {
    Arc::new(move |path: &Path| {
        let audio = platform.decode(path, MAX_FRAMES).map_err(|e| e.to_string())?;
        let duration_ms = (audio.frames() as u64 * 1000).div_ceil(u64::from(DECODED_SAMPLE_RATE));
        Ok(DecodedSound { samples: audio.samples.into(), duration_ms: u32::try_from(duration_ms).unwrap_or(MAX_SOUND_MS) })
    })
}

/// Decodes every stored sound on a thread of its own and sends each clip to the control thread
/// as it is ready, so a large library never delays startup.
pub fn spawn_loader(dir: PathBuf, decode: DecodeSound, sounds: Vec<Sound>, mailbox: Mailbox) {
    if sounds.is_empty() {
        return;
    }
    let spawned = thread::Builder::new().name("sound-loader".to_string()).spawn(move || {
        for sound in sounds {
            match decode(&dir.join(&sound.file)) {
                Ok(decoded) => {
                    if !mailbox.send(Clip { id: sound.id, clip: decoded.samples }) {
                        return;
                    }
                }
                Err(error) => tracing::warn!(sound = %sound.name, %error, "cannot load a sound"),
            }
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "cannot start the sound loader");
    }
}

fn play_mode(mode: SoundMode) -> PlayMode {
    match mode {
        SoundMode::Play => PlayMode::Overlap,
        SoundMode::Restart => PlayMode::Restart,
        SoundMode::Toggle => PlayMode::Toggle,
    }
}

pub struct Soundboard {
    dir: PathBuf,
    clips: HashMap<String, Arc<[f32]>>,
    slots: HashMap<String, usize>,
}

impl Soundboard {
    pub fn new(dir: PathBuf) -> Soundboard {
        Soundboard { dir, clips: HashMap::new(), slots: HashMap::new() }
    }

    pub fn add_clip(&mut self, id: String, clip: Arc<[f32]>) {
        self.clips.insert(id, clip);
    }

    fn slot(&mut self, id: &str) -> Option<usize> {
        if let Some(slot) = self.slots.get(id) {
            return Some(*slot);
        }
        let slot = (0..soundboard::MAX_SOUNDS).find(|s| !self.slots.values().any(|used| used == s))?;
        self.slots.insert(id.to_string(), slot);
        Some(slot)
    }

    fn send(shared: &Shared, command: SoundCommand) -> Result<(), String> {
        let mut queue = lock(&shared.sounds);
        queue.send(command).map_err(|_| "the sound queue is full".to_string())
    }

    pub fn play(&mut self, shared: Option<&Arc<Shared>>, sound: &Sound) -> Result<(), String> {
        let shared = shared.ok_or("the audio engine is not running")?;
        let clip = self.clips.get(&sound.id).cloned().ok_or("the sound is not loaded")?;
        let slot = self.slot(&sound.id).ok_or("no free sound slot")?;
        Self::send(shared, SoundCommand::Play { sound: slot, clip, gain: sound.volume, mode: play_mode(sound.mode) })
    }

    pub fn stop(&mut self, shared: Option<&Arc<Shared>>, id: &str) -> Result<(), String> {
        let (Some(shared), Some(slot)) = (shared, self.slots.get(id)) else { return Ok(()) };
        Self::send(shared, SoundCommand::Stop(*slot))
    }

    pub fn stop_all(&mut self, shared: Option<&Arc<Shared>>) -> Result<(), String> {
        match shared {
            Some(shared) => Self::send(shared, SoundCommand::StopAll),
            None => Ok(()),
        }
    }

    pub fn remove(&mut self, shared: Option<&Arc<Shared>>, sound: &Sound) {
        let _ = self.stop(shared, &sound.id);
        self.clips.remove(&sound.id);
        self.slots.remove(&sound.id);
        files::remove_file(&self.dir.join(&sound.file), "sound");
    }

    pub fn collect_retired(&self, shared: &Shared) {
        lock(&shared.sounds).collect_retired();
    }

    /// Ids of the sounds playing now, in the state's order, with how far each one is (0 to 1).
    pub fn playing(&self, shared: Option<&Arc<Shared>>, state: &State) -> (Vec<String>, HashMap<String, f32>) {
        let (mut ids, mut progress) = (Vec::new(), HashMap::new());
        let Some(shared) = shared else { return (ids, progress) };
        for sound in &state.sounds {
            let (Some(slot), Some(clip)) = (self.slots.get(&sound.id), self.clips.get(&sound.id)) else { continue };
            let Some(position) = shared.playing.position(*slot) else { continue };
            let frames = (clip.len() / 2).max(1);
            ids.push(sound.id.clone());
            progress.insert(sound.id.clone(), (position as f32 / frames as f32).clamp(0.0, 1.0));
        }
        (ids, progress)
    }
}

impl Feature for Soundboard {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["soundboard"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(
            command,
            Command::PlaySound { .. }
                | Command::StopSound { .. }
                | Command::StopAllSounds
                | Command::UpdateSound { .. }
                | Command::RemoveSound { .. }
                | Command::MoveSound { .. }
        )
    }

    /// The audio side of a sound command, once the model accepted it. An error becomes the command's result.
    fn after_command(&mut self, ctx: &mut Context, request: &Request, before: &State) -> Result<(), String> {
        let shared = ctx.shared();
        match &request.command {
            Command::PlaySound { sound } => match ctx.state().sound(sound) {
                Some(sound) => self.play(shared, sound),
                None => Ok(()),
            },
            Command::StopSound { sound } => self.stop(shared, sound),
            Command::StopAllSounds => self.stop_all(shared),
            Command::RemoveSound { sound } => {
                if let Some(removed) = before.sound(sound) {
                    self.remove(shared, removed);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn on_report(&mut self, ctx: &mut Context, report: Box<dyn Any + Send>) {
        let report = match control::downcast_report::<SoundUpload>(report) {
            Ok(upload) => {
                let before = ctx.state().clone();
                let result = ctx.state_mut().add_sound(upload.sound).map_err(|e| e.to_string());
                if let Ok(sound) = &result {
                    self.add_clip(sound.id.clone(), upload.clip);
                }
                ctx.commit(&before);
                let _ = upload.reply.send(result);
                return;
            }
            Err(report) => report,
        };
        match control::downcast_report::<Clip>(report) {
            Ok(Clip { id, clip }) => {
                if ctx.state().sound(&id).is_some() {
                    self.add_clip(id, clip);
                }
            }
            Err(_) => control::warn_unexpected_report(ID, "SoundUpload or Clip"),
        }
    }

    fn tick(&mut self, ctx: &mut Context, _now: Instant, meters: &mut Meters) {
        let shared = ctx.shared().cloned();
        if let Some(shared) = &shared {
            self.collect_retired(shared);
        }
        let (playing, progress) = self.playing(shared.as_ref(), ctx.state());
        if playing != ctx.state().playing {
            let before = ctx.state().clone();
            ctx.state_mut().playing = playing;
            ctx.commit(&before);
        }
        meters.sounds = progress;
    }
}

/// Deletes every file in `dir` that the state no longer lists, such as uploads that were never
/// registered or sounds removed while the app was not running. Returns how many it removed.
pub fn remove_unreferenced(dir: &Path, state: &State) -> usize {
    files::remove_unreferenced(dir, "sound", |path| {
        path.file_name().and_then(|n| n.to_str()).is_some_and(|name| state.sounds.iter().any(|s| s.file == name))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use audio::engine::engine;
    use platform::{DecodedAudio, PlatformError};

    use super::*;

    fn sound(id: &str, mode: SoundMode) -> Sound {
        Sound {
            id: id.to_string(),
            name: id.to_string(),
            emoji: None,
            category: None,
            volume: 0.5,
            mode,
            duration_ms: 100,
            file: format!("{id}.wav"),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("app-sounds-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state_with(sounds: &[Sound]) -> State {
        let mut state = State::new();
        state.sounds = sounds.to_vec();
        state
    }

    #[test]
    fn playing_a_sound_that_is_not_loaded_or_without_an_engine_fails() {
        let (_engine, handle) = engine();
        let mut board = Soundboard::new(temp_dir("fails"));
        let horn = sound("a1", SoundMode::Play);
        assert_eq!(board.play(Some(handle.shared()), &horn), Err("the sound is not loaded".to_string()));
        board.add_clip(horn.id.clone(), vec![0.1; 400].into());
        assert_eq!(board.play(None, &horn), Err("the audio engine is not running".to_string()));
        assert!(board.stop(None, "a1").is_ok() && board.stop_all(None).is_ok());
    }

    #[test]
    fn a_played_sound_reports_playing_and_progress_until_it_ends() {
        let (mut engine, handle) = engine();
        let shared = Arc::clone(handle.shared());
        let mut board = Soundboard::new(temp_dir("playing"));
        let (horn, bell) = (sound("a1", SoundMode::Play), sound("b2", SoundMode::Toggle));
        let state = state_with(&[horn.clone(), bell.clone()]);
        board.add_clip(horn.id.clone(), vec![0.1; 2 * 1000].into());
        board.add_clip(bell.id.clone(), vec![0.1; 2 * 100_000].into());
        board.play(Some(&shared), &horn).unwrap();
        board.play(Some(&shared), &bell).unwrap();
        let mut out = vec![0.0_f32; 2 * 500];
        engine.process(&mut out);
        let (ids, progress) = board.playing(Some(&shared), &state);
        assert_eq!(ids, ["a1", "b2"]);
        assert!((progress["a1"] - 0.5).abs() < 1e-3, "{progress:?}");
        engine.process(&mut out);
        engine.process(&mut out);
        let (ids, _) = board.playing(Some(&shared), &state);
        assert_eq!(ids, ["b2"], "the short clip ended");
        board.stop(Some(&shared), "b2").unwrap();
        for _ in 0..3 {
            engine.process(&mut out);
        }
        assert!(board.playing(Some(&shared), &state).0.is_empty());
        board.collect_retired(&shared);
    }

    #[test]
    fn removing_a_sound_stops_it_and_deletes_its_file() {
        let (mut engine, handle) = engine();
        let shared = Arc::clone(handle.shared());
        let dir = temp_dir("remove");
        let mut board = Soundboard::new(dir.clone());
        let horn = sound("a1", SoundMode::Play);
        fs::write(dir.join(&horn.file), b"x").unwrap();
        board.add_clip(horn.id.clone(), vec![0.1; 2 * 50_000].into());
        board.play(Some(&shared), &horn).unwrap();
        let mut out = vec![0.0_f32; 2 * 256];
        engine.process(&mut out);
        board.remove(Some(&shared), &horn);
        assert!(!board.clips.contains_key("a1"));
        assert!(!dir.join(&horn.file).exists());
        for _ in 0..3 {
            engine.process(&mut out);
        }
        assert_eq!(shared.playing.position(0), None);
        board.remove(Some(&shared), &horn);
    }

    #[test]
    fn slots_are_reused_after_a_sound_is_removed() {
        let (_engine, handle) = engine();
        let mut board = Soundboard::new(temp_dir("slots"));
        let (a, b) = (sound("a1", SoundMode::Play), sound("b2", SoundMode::Play));
        for sound in [&a, &b] {
            board.add_clip(sound.id.clone(), vec![0.1; 400].into());
            board.play(Some(handle.shared()), sound).unwrap();
        }
        assert_eq!((board.slots["a1"], board.slots["b2"]), (0, 1));
        board.remove(Some(handle.shared()), &a);
        let c = sound("c3", SoundMode::Play);
        board.add_clip(c.id.clone(), vec![0.1; 400].into());
        board.play(Some(handle.shared()), &c).unwrap();
        assert_eq!(board.slots["c3"], 0);
    }

    #[test]
    fn files_the_state_does_not_list_are_removed_on_startup() {
        let dir = temp_dir("cleanup");
        for name in ["a1.wav", "b2.m4a", "gone.wav", "partial.mp3"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let state = state_with(&[sound("a1", SoundMode::Play), Sound { file: "b2.m4a".into(), ..sound("b2", SoundMode::Play) }]);
        assert_eq!(remove_unreferenced(&dir, &state), 2);
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["a1.wav", "b2.m4a"]);
        assert_eq!(remove_unreferenced(Path::new("/nonexistent/app-sounds"), &state), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    struct FakeDecoder;

    impl AudioDecoder for FakeDecoder {
        fn decode(&self, path: &Path, max_frames: usize) -> platform::Result<DecodedAudio> {
            if path.extension().is_some_and(|e| e == "bad") {
                return Err(PlatformError::Failed("broken".to_string()));
            }
            Ok(DecodedAudio { samples: vec![0.0; 2 * max_frames.min(24_001)] })
        }
    }

    #[test]
    fn the_decoder_reports_the_duration_and_the_loader_sends_clips() {
        let decode = decoder(Arc::new(FakeDecoder));
        let decoded = decode(Path::new("a.wav")).unwrap();
        assert_eq!(decoded.duration_ms, 501, "24001 frames at 48 kHz, rounded up");
        assert_eq!(decode(Path::new("a.bad")).err().as_deref(), Some("broken"));

        let (messages, received) = std::sync::mpsc::channel();
        let mailbox = Mailbox::new(messages, ID);
        let sounds = vec![sound("a1", SoundMode::Play), Sound { file: "b2.bad".into(), ..sound("b2", SoundMode::Play) }, sound("c3", SoundMode::Play)];
        spawn_loader(PathBuf::from("."), decode, sounds, mailbox);
        let ids: Vec<String> = received
            .iter()
            .filter_map(|m| match m {
                control::Message::Feature { report, .. } => Some(report.downcast::<Clip>().ok()?.id),
                _ => None,
            })
            .collect();
        assert_eq!(ids, ["a1", "c3"], "a broken file is skipped");
    }
}
