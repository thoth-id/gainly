//! Talk, push-to-talk, privacy and speech through the control thread against the fake platform.

use std::sync::Arc;
use std::time::{Duration, Instant};

use control::demand::CAPTURE_HOLD;
use control::driver::DriverProfile;
use control::testing::*;
use control::{Control, CoreHandle, Message, Request, submitter};
use feature_talk::Talk;
use model::{Command, MixId, State, StateStore, TalkTarget};

fn talk(open: &[MixId], close: &[MixId]) -> Command {
    Command::Talk { open: open.to_vec(), close: close.to_vec(), latched: false, target: None }
}

struct Running {
    world: Shared,
    profile: DriverProfile,
    tx: std::sync::mpsc::Sender<Message>,
    core: CoreHandle,
    thread: Option<std::thread::JoinHandle<()>>,
    dir: std::path::PathBuf,
}

impl Running {
    fn start(name: &str, prepare: impl FnOnce(&mut Rig)) -> Running {
        Running::start_with_call_hold(name, CAPTURE_HOLD, prepare)
    }

    fn start_with_call_hold(name: &str, call_hold: Duration, prepare: impl FnOnce(&mut Rig)) -> Running {
        use std::sync::mpsc;

        let dir = std::env::temp_dir().join(format!("app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut rig = quiet_mic_rig(CAPTURE_HOLD);
        prepare(&mut rig);
        let (world, profile) = (Arc::clone(&rig.world), rig.profile.clone());
        let (tx, rx) = mpsc::channel::<Message>();
        let core = CoreHandle::new(State::new(), submitter(tx.clone()));
        let control = Control::new(rig.state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new()).register(Talk::with_call_hold(call_hold));
        Running { world, profile, tx, core, thread: Some(control.spawn(rx).unwrap()), dir }
    }

    fn send(&self, command: Command, owner: Option<u64>) {
        let (reply, _) = tokio::sync::oneshot::channel();
        self.tx.send(Message::Command(Request { command, owner, reply })).unwrap();
    }

    fn pump_mic(&self) {
        let (mut chat, block) = (vec![0.0; FRAMES * 2], tone());
        let mut w = self.world.lock().unwrap();
        if let Some(callback) = w.inputs.get_mut("mic") {
            callback(&block);
        }
        if let Some(callback) = w.outputs.get_mut(&self.profile.mic_feed_uid) {
            callback(&mut chat);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn stop_keeps_the_open_mixes_for_200_ms_and_a_new_talk_cancels_the_release() {
    let run = Running::start("talk-hold", |rig| {
        set_in_use(rig, &chat_uid(rig), true);
        rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    });
    run.send(talk(&[MixId::Chat], &[MixId::Stream]), None);
    wait_until("the talk", || run.core.state().talk.active.is_some());
    run.send(Command::StopTalk, None);
    wait_until("the release", || run.core.state().talk.active.is_none());
    assert_eq!(run.core.state().talk.held, [MixId::Chat], "open stays held, close reopens at once");
    wait_until("the release hold to end", || run.core.state().talk.held.is_empty());

    run.send(talk(&[MixId::Chat], &[]), None);
    run.send(Command::StopTalk, None);
    run.send(talk(&[MixId::Stream], &[]), None);
    wait_until("the second talk", || run.core.state().talk.opens(MixId::Stream));
    std::thread::sleep(Duration::from_millis(400));
    assert!(run.core.state().talk.held.is_empty());
    assert!(run.core.state().talk.active.is_some(), "the pending release did not end the new talk");
}

#[test]
fn a_talk_ends_when_its_connection_closes() {
    let run = Running::start("talk-owner", |_| {});
    run.send(talk(&[MixId::Chat], &[]), Some(7));
    wait_until("the talk", || run.core.state().talk.active.is_some());
    run.tx.send(Message::Disconnected(8)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(run.core.state().talk.active.is_some(), "another connection's end changes nothing");
    run.tx.send(Message::Disconnected(7)).unwrap();
    wait_until("the talk to end", || run.core.state().talk.active.is_none());

    run.send(talk(&[MixId::Chat], &[]), None);
    wait_until("the HTTP talk", || run.core.state().talk.active.is_some());
    run.tx.send(Message::Disconnected(7)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(run.core.state().talk.active.is_some(), "a talk started over HTTP has no owner");

    run.send(talk(&[MixId::Chat], &[]), Some(9));
    run.send(talk(&[MixId::Stream], &[]), Some(10));
    std::thread::sleep(Duration::from_millis(100));
    run.tx.send(Message::Disconnected(9)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(run.core.state().talk.active.is_some(), "the last talk belongs to its own connection");
}

#[test]
fn speech_into_a_silent_chat_mix_sets_muted_speech() {
    let run = Running::start("talk-muted", |rig| {
        set_in_use(rig, &chat_uid(rig), true);
        rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    });
    wait_until("the mic", || run.world.lock().unwrap().inputs.contains_key("mic"));
    let started = Instant::now();
    while !run.core.state().talk.muted_speech {
        assert!(started.elapsed() < Duration::from_secs(5), "never reported");
        run.pump_mic();
        std::thread::sleep(Duration::from_millis(10));
    }
    run.send(talk(&[MixId::Chat], &[]), None);
    let started = Instant::now();
    while run.core.state().talk.muted_speech {
        assert!(started.elapsed() < Duration::from_secs(5), "never cleared");
        run.pump_mic();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(run.core.state().talk.active.is_some());
}

#[test]
fn the_end_of_a_call_ends_the_talk_but_not_privacy() {
    let run = Running::start_with_call_hold("talk-call", Duration::from_millis(500), |rig| {
        set_in_use(rig, &chat_uid(rig), true);
    });
    run.send(talk(&[MixId::Chat], &[]), None);
    wait_until("the talk", || run.core.state().talk.active.is_some());
    std::thread::sleep(Duration::from_millis(300));
    assert!(run.core.state().talk.active.is_some(), "the call goes on");

    {
        let mut w = run.world.lock().unwrap();
        w.in_use.clear();
    }
    fire_running(&run.world, &run.profile.mic_uid);
    std::thread::sleep(Duration::from_millis(250));
    assert!(run.core.state().talk.active.is_some(), "the hold comes first");
    wait_until("the call to end", || run.core.state().talk.active.is_none());

    run.send(Command::SetPrivacy { enabled: true }, None);
    wait_until("privacy", || run.core.state().privacy.enabled);
    std::thread::sleep(Duration::from_millis(1000));
    assert!(run.core.state().privacy.enabled, "Privacy stays on until the user turns it off");
    assert_eq!(run.core.state().video.active_scene_id, "brb");
}

#[test]
fn privacy_ends_the_talk_and_owner() {
    let run = Running::start("talk-privacy", |_| {});
    run.send(talk(&[MixId::Chat], &[]), Some(7));
    wait_until("the talk", || run.core.state().talk.active.is_some());
    run.send(Command::SetPrivacy { enabled: true }, None);
    wait_until("privacy", || run.core.state().privacy.enabled);
    assert!(run.core.state().talk.active.is_none() && run.core.state().talk.held.is_empty());
    run.send(talk(&[MixId::Stream], &[]), None);
    run.tx.send(Message::Disconnected(7)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(run.core.state().talk.active.is_some(), "the old owner no longer owns the new talk");
}

#[test]
fn speech_is_not_reported_while_a_talk_runs() {
    let run = Running::start("talk-muted-talking", |rig| {
        set_in_use(rig, &chat_uid(rig), true);
        rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    });
    wait_until("the mic", || run.world.lock().unwrap().inputs.contains_key("mic"));
    run.send(talk(&[MixId::Stream], &[MixId::Chat]), None);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1200) {
        run.pump_mic();
        assert!(!run.core.state().talk.muted_speech, "a talk is running");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_talk_on_another_channel_does_not_stop_the_muted_speech_check() {
    let run = Running::start("talk-muted-other", |rig| {
        set_in_use(rig, &chat_uid(rig), true);
        rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    });
    wait_until("the mic", || run.world.lock().unwrap().inputs.contains_key("mic"));
    run.send(
        Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::Channel("system".into())) },
        None,
    );
    let started = Instant::now();
    while !run.core.state().talk.muted_speech {
        assert!(started.elapsed() < Duration::from_secs(5), "never reported");
        run.pump_mic();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(run.core.state().talk.active.is_some());
}
