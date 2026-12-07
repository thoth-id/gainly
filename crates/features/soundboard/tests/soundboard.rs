//! Sounds played through the control thread against the fake platform.

use std::sync::Arc;
use std::time::Duration;

use control::testing::{FRAMES, devices_rig, peak, tone};
use control::{Control, CoreHandle, Mailbox, Message, SoundUpload, submitter};
use feature_soundboard::Soundboard;
use model::{Command, Sound, SoundMode, State, StateStore};
use tokio::sync::oneshot;

#[test]
fn sounds_play_stop_and_go_away_through_the_control_thread() {
    use std::sync::mpsc;

    let dir = std::env::temp_dir().join(format!("app-sound-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sounds")).unwrap();
    std::fs::write(dir.join("sounds/a1.wav"), b"x").unwrap();
    let rig = devices_rig();
    let world = Arc::clone(&rig.world);
    let feed = rig.profile.mic_feed_uid.clone();
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(State::new(), rig.runtime, StateStore::new(&dir), core.clone(), Vec::new())
        .register(Soundboard::new(dir.join("sounds")));
    let thread = control.spawn(rx).unwrap();

    let pump = |blocks: usize| {
        let mut chat = vec![0.0; FRAMES * 2];
        for _ in 0..blocks {
            if let Some(callback) = world.lock().unwrap().outputs.get_mut(&feed) {
                callback(&mut chat);
            }
        }
        peak(&chat)
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let (reply, outcome) = oneshot::channel();
        let sound = Sound {
            id: "a1".into(),
            name: "Horn".into(),
            emoji: None,
            category: None,
            volume: 1.0,
            mode: SoundMode::Play,
            duration_ms: 1000,
            file: "a1.wav".into(),
        };
        Mailbox::new(tx.clone(), feature_soundboard::ID).send(SoundUpload { sound, clip: tone().repeat(100).into(), reply });
        outcome.await.unwrap().unwrap();
        assert_eq!(core.state().sounds.len(), 1);

        let play = Command::PlaySound { sound: "a1".into() };
        assert_eq!(core.execute(Command::PlaySound { sound: "nope".into() }).await, Err("unknown sound: nope".to_string()));
        assert_eq!(core.execute(play).await, Ok(()));
        let mut heard = 0.0_f32;
        for _ in 0..200 {
            heard = heard.max(pump(2));
            if core.state().playing == ["a1"] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(core.state().playing, ["a1"]);
        assert!(heard.max(pump(4)) > 0.1, "the sound did not reach the chat mix");

        assert_eq!(core.execute(Command::StopAllSounds).await, Ok(()));
        for _ in 0..200 {
            pump(2);
            if core.state().playing.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(core.state().playing.is_empty());

        assert_eq!(core.execute(Command::RemoveSound { sound: "a1".into() }).await, Ok(()));
        assert!(core.state().sounds.is_empty());
        assert!(!dir.join("sounds/a1.wav").exists(), "the file goes with the sound");
        assert_eq!(core.execute(Command::PlaySound { sound: "a1".into() }).await, Err("unknown sound: a1".to_string()));
    });

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
