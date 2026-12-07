//! Pause media through the control thread against the fake platform.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use control::testing::{FakeApps, devices_rig};
use control::{Control, CoreHandle, Mailbox, Message, submitter};
use feature_media::MediaRuntime;
use model::{Command, PauseHow, SkipReason, State, StateStore, apply};

struct FakeMedia {
    resumed: Mutex<Vec<String>>,
}

impl platform::SoundAttribution for FakeMedia {}

impl platform::PauseMedia for FakeMedia {
    fn pause(&self, _playing: &[String]) -> Vec<platform::MediaReport> {
        use platform::{MediaOutcome, MediaProblem, MediaReport};
        let report = |id: &str, outcome| MediaReport { bundle_id: id.to_string(), name: id.to_string(), outcome };
        vec![
            report("com.spotify.client", MediaOutcome::Done),
            report("com.google.Chrome", MediaOutcome::Problem(MediaProblem::JavascriptOff)),
        ]
    }

    fn resume(&self, bundle_ids: &[String]) -> Vec<platform::MediaReport> {
        self.resumed.lock().unwrap().extend(bundle_ids.iter().cloned());
        Vec::new()
    }
}

#[test]
fn pause_media_runs_off_the_control_thread_and_resume_undoes_only_its_own_changes() {
    let dir = std::env::temp_dir().join(format!("app-media-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rig = devices_rig();
    {
        let mut w = rig.world.lock().unwrap();
        w.processes = vec![("org.mozilla.firefox".into(), 7), ("com.google.Chrome".into(), 8)];
        w.outputting = vec!["org.mozilla.firefox".into(), "com.google.Chrome".into()];
    }
    let mut state = State::new();
    apply(&mut state, Command::AddChannel { name: "Browser".into() }).unwrap();
    let channel = state.channels.last().unwrap().id.clone();
    for (bundle_id, app_name) in [("org.mozilla.firefox", "Firefox"), ("com.google.Chrome", "Chrome")] {
        let command = Command::SetOverride { bundle_id: bundle_id.into(), app_name: app_name.into(), channel: Some(channel.clone()) };
        apply(&mut state, command).unwrap();
    }
    let media = Arc::new(FakeMedia { resumed: Mutex::new(Vec::new()) });
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(state.clone(), submitter(tx.clone()));
    let worker = MediaRuntime::spawn(media.clone(), Arc::new(FakeApps(Arc::clone(&rig.world))), Mailbox::new(tx.clone(), feature_media::ID)).unwrap();
    let control = Control::new(state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new()).register(worker);
    let thread = control.spawn(rx).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        assert_eq!(core.execute(Command::PauseMedia).await, Ok(()));
        for _ in 0..200 {
            if !core.state().media_pause.paused.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let snapshot = core.state();
        let paused: Vec<_> = snapshot.media_pause.paused.iter().map(|p| (p.bundle_id.as_str(), p.how)).collect();
        assert_eq!(paused, [("com.spotify.client", PauseHow::Paused), ("org.mozilla.firefox", PauseHow::Muted)]);
        let skipped = &snapshot.media_pause.skipped;
        assert_eq!((skipped.len(), skipped[0].reason), (1, SkipReason::JavascriptOff));
        assert!(snapshot.channels.last().unwrap().sends.personal.muted, "the shared channel is muted");

        assert_eq!(core.execute(Command::ResumeMedia).await, Ok(()));
        assert!(!core.state().channels.last().unwrap().sends.personal.muted, "the channel is unmuted at once");
        for _ in 0..200 {
            if core.state().media_pause == Default::default() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(core.state().media_pause, Default::default());
        assert_eq!(*media.resumed.lock().unwrap(), ["com.spotify.client"]);

        assert_eq!(core.execute(Command::PauseMedia).await, Ok(()));
        for _ in 0..200 {
            if core.state().channels.last().unwrap().sends.personal.muted {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(core.state().channels.last().unwrap().sends.personal.muted);
    });
    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
