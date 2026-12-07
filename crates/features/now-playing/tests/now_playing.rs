//! Now playing through the control thread against the fake platform.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use control::testing::{FakeApps, devices_rig};
use control::{Control, CoreHandle, Mailbox, Message, Request, submitter};
use feature_now_playing::NowPlayingRuntime;
use model::{Command, MediaAction, PlayerSource, State, StateStore};

struct FakePlayers {
    allowed: Mutex<Vec<String>>,
    acted: Mutex<Vec<(String, platform::MediaAction, Option<f64>)>>,
}

impl platform::SoundAttribution for FakePlayers {}

impl platform::NowPlaying for FakePlayers {
    fn allow_access(&self, bundle_id: &str) -> std::result::Result<(), platform::MediaProblem> {
        self.allowed.lock().unwrap().push(bundle_id.to_string());
        Ok(())
    }

    fn snapshot(&self, _artwork_dir: &std::path::Path) -> platform::NowPlayingSnapshot {
        use platform::{PlayerCapabilities, PlayerInfo, PlayerKind};
        let players = vec![PlayerInfo {
            id: "com.apple.Music".into(),
            kind: PlayerKind::Music,
            bundle_id: "com.apple.Music".into(),
            app_name: "Music".into(),
            title: Some("Song".into()),
            artist: None,
            album: None,
            host: None,
            artwork: None,
            playing: true,
            position: 4.0,
            duration: Some(90.0),
            rate: 1.0,
            volume: None,
            muted: None,
            capabilities: PlayerCapabilities { play: true, pause: true, next: true, previous: true, seek: true, ..Default::default() },
            hint: None,
        }, PlayerInfo {
            id: "org.mozilla.firefox".into(),
            kind: PlayerKind::Browser,
            bundle_id: "org.mozilla.firefox".into(),
            app_name: "Firefox".into(),
            title: None,
            artist: None,
            album: None,
            host: None,
            artwork: None,
            playing: false,
            position: 0.0,
            duration: None,
            rate: 1.0,
            volume: None,
            muted: None,
            capabilities: PlayerCapabilities::default(),
            hint: Some(platform::MediaProblem::NotAsked),
        }];
        platform::NowPlayingSnapshot { players, unsettled: Vec::new() }
    }

    fn control(
        &self,
        player: &str,
        action: platform::MediaAction,
        position: Option<f64>,
    ) -> std::result::Result<(), platform::MediaProblem> {
        self.acted.lock().unwrap().push((player.to_string(), action, position));
        Ok(())
    }
}

#[test]
fn now_playing_is_read_only_while_a_connection_watches_and_never_saved() {
    use std::sync::mpsc;

    let dir = std::env::temp_dir().join(format!("app-now-playing-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rig = devices_rig();
    {
        let mut w = rig.world.lock().unwrap();
        w.processes = vec![("org.mozilla.firefox".into(), 7)];
        w.outputting = vec!["org.mozilla.firefox".into()];
    }
    let media = Arc::new(FakePlayers { allowed: Mutex::new(Vec::new()), acted: Mutex::new(Vec::new()) });
    let (tx, rx) = mpsc::channel::<Message>();
    let state = State::new();
    let core = CoreHandle::new(state.clone(), submitter(tx.clone()));
    let worker = NowPlayingRuntime::spawn(media.clone(), Arc::new(FakeApps(Arc::clone(&rig.world))), dir.join("artwork"), Mailbox::new(tx.clone(), feature_now_playing::ID)).unwrap();
    let control = Control::new(state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new()).register(worker);
    let thread = control.spawn(rx).unwrap();
    let send = |command: Command, owner: Option<u64>| {
        let (reply, outcome) = tokio::sync::oneshot::channel();
        tx.send(Message::Command(Request { command, owner, reply })).unwrap();
        outcome.blocking_recv().unwrap()
    };
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        for _ in 0..300 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    };

    std::thread::sleep(Duration::from_millis(150));
    assert!(core.state().now_playing.players.is_empty(), "nothing is read before a watch");
    assert!(send(Command::WatchNowPlaying { enabled: true }, None).is_err(), "HTTP has no connection to own the watch");
    assert_eq!(send(Command::WatchNowPlaying { enabled: true }, Some(3)), Ok(()));
    wait("the first reading", &|| core.state().now_playing.players.len() == 2);
    let players = core.state().now_playing.players.clone();
    assert_eq!((players[0].source, players[0].title.as_deref()), (PlayerSource::Music, Some("Song")));
    assert_eq!((players[1].id.as_str(), players[1].hint), ("org.mozilla.firefox", Some(model::PlayerHint::NotAsked)));
    assert!(core.state().now_playing.watching && core.state().now_playing.updated_at > 0);

    let control_command = |player: &str, action, position| Command::MediaControl { player: player.into(), action, position, volume: None, muted: None, seconds: None, rate: None };
    assert!(send(control_command("nope", MediaAction::Pause, None), Some(3)).is_err());
    assert!(send(control_command("org.mozilla.firefox", MediaAction::Pause, None), Some(3)).is_err(), "a hint entry has no controls");
    assert!(send(Command::AllowMediaAccess { bundle_id: "com.apple.Music".into() }, Some(3)).is_err(), "only an app that was not asked");
    assert_eq!(send(Command::AllowMediaAccess { bundle_id: "org.mozilla.firefox".into() }, Some(3)), Ok(()));
    wait("the prompt", &|| !media.allowed.lock().unwrap().is_empty());
    assert_eq!(*media.allowed.lock().unwrap(), ["org.mozilla.firefox"]);
    assert_eq!(send(control_command("com.apple.Music", MediaAction::Seek, Some(30.0)), Some(3)), Ok(()));
    wait("the action", &|| !media.acted.lock().unwrap().is_empty());
    assert_eq!(*media.acted.lock().unwrap(), [("com.apple.Music".to_string(), MediaAction::Seek, Some(30.0))]);

    tx.send(Message::Disconnected(3)).unwrap();
    wait("the watch to end", &|| !core.state().now_playing.watching);
    assert!(core.state().now_playing.players.is_empty());

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let saved = std::fs::read_to_string(dir.join("state.json")).unwrap_or_default();
    assert!(!saved.contains("nowPlaying") && !saved.contains("Song"));
    let _ = std::fs::remove_dir_all(&dir);
}
