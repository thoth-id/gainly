//! The control thread and the worker's calls that hang or run slow against the fake platform.

use super::*;

#[test]
fn control_thread_applies_publishes_and_saves() {
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::StateStore;

    use crate::{Control, Message, submitter};

    let dir = std::env::temp_dir().join(format!("app-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rig = devices_rig();
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(State::new(), rig.runtime, StateStore::new(&dir), core.clone(), Vec::new());
    assert_eq!(core.state().revision, 1);
    assert!(core.state().engine.running);
    let thread = control.spawn(rx).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let mut changes = core.subscribe_state();
        let set = Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: 0.25 };
        assert_eq!(core.execute(set.clone()).await, Ok(()));
        assert_eq!(changes.recv().await.unwrap().revision, 2);
        assert_eq!(core.state().channel("mic").unwrap().sends.chat.volume, 0.25);

        assert_eq!(core.execute(set).await, Ok(()));
        let bad = Command::SetVolume { channel: "nope".into(), mix: MixId::Chat, volume: 0.5 };
        assert_eq!(core.execute(bad).await, Err("unknown channel: nope".to_string()));
        assert_eq!(core.state().revision, 2, "no change, no new revision");
    });

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let saved = StateStore::new(&dir).load();
    assert_eq!(saved.state.channel("mic").unwrap().sends.chat.volume, 0.25);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hung_open_never_blocks_the_control_thread() {
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::{DeviceRole, StateStore};

    use crate::{Control, Message, submitter};

    let dir = std::env::temp_dir().join(format!("app-hang-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = devices_rig();
    add_device(&rig.world, "mic-2", "Mic Two", Direction::Input);
    add_device(&rig.world, "speaker-2", "Speaker Two", Direction::Output);
    rig.refresh();
    let gate = Arc::new(Gate::default());
    rig.world.lock().unwrap().hang_on = Some(("mic-2".to_string(), Arc::clone(&gate)));
    let world = Arc::clone(&rig.world);

    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let runtime = rig.runtime.with_watchdog(Duration::from_millis(200));
    let control = Control::new(State::new(), runtime, StateStore::new(&dir), core.clone(), Vec::new());
    let thread = control.spawn(rx).unwrap();

    let async_runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    async_runtime.block_on(async {
        let select_mic = Command::SelectDevice { role: DeviceRole::Mic, uid: "mic-2".into() };
        assert_eq!(core.execute(select_mic).await, Ok(()));
        wait_until("the worker to hang in open", || world.lock().unwrap().waiting);

        let started = Instant::now();
        let personal = Command::SelectDevice { role: DeviceRole::PersonalOutput, uid: "speaker-2".into() };
        assert_eq!(core.execute(personal).await, Ok(()));
        assert_eq!(core.execute(Command::AddChannel { name: "Voice".into() }).await, Ok(()));
        let volume = Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: 0.25 };
        assert_eq!(core.execute(volume).await, Ok(()));
        assert!(started.elapsed() < Duration::from_millis(100), "commands waited for the hung call: {:?}", started.elapsed());

        let mut stuck = None;
        for _ in 0..200 {
            stuck = core.state().engine.message.clone().filter(|m| m.contains("not responding"));
            if stuck.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let message = stuck.expect("stuck message never appeared");
        assert!(message.contains("Mic") && message.contains("device mic-2"), "unhelpful message: {message}");
        assert_eq!(core.state().channel("mic").unwrap().sends.chat.volume, 0.25);

        gate.release();
        for _ in 0..200 {
            let state = core.state();
            let attached = world.lock().unwrap().outputs.contains_key("speaker-2");
            if attached && state.engine.message.is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("worker did not recover: {:?}", core.state().engine.message);
    });

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn topology_updates_during_a_slow_call_are_coalesced() {
    use model::DeviceRole;

    let mut rig = devices_rig();
    for uid in ["speaker-a", "speaker-b", "speaker-c"] {
        add_device(&rig.world, uid, uid, Direction::Output);
    }
    add_device(&rig.world, "mic-2", "Mic Two", Direction::Input);
    rig.refresh();
    let gate = Arc::new(Gate::default());
    rig.world.lock().unwrap().hang_on = Some(("mic-2".to_string(), Arc::clone(&gate)));
    rig.world.lock().unwrap().opened.clear();

    apply(&mut rig.state, Command::SelectDevice { role: DeviceRole::Mic, uid: "mic-2".into() }).unwrap();
    rig.runtime.refresh(&mut rig.state);
    let world = Arc::clone(&rig.world);
    wait_until("the worker to hang in open", || world.lock().unwrap().waiting);

    for uid in ["speaker-a", "speaker-b", "speaker-c"] {
        apply(&mut rig.state, Command::SelectDevice { role: DeviceRole::PersonalOutput, uid: uid.into() }).unwrap();
        rig.runtime.refresh(&mut rig.state);
    }
    gate.release();
    assert!(rig.runtime.wait_settled(Duration::from_secs(5)));

    let w = rig.world.lock().unwrap();
    assert_eq!(w.opened, ["mic-2", "speaker-c"], "only the latest topology may be applied");
}

/// A control thread over a rig whose worker hangs when it opens `mic-2`, with the hang handler
/// sending what it was told.
fn hanging_control(
    dir: &std::path::Path,
    hang_after: Duration,
) -> (Arc<Gate>, api::CoreHandle, std::sync::mpsc::Sender<crate::Message>, std::thread::JoinHandle<()>, std::sync::mpsc::Receiver<crate::runtime::Hang>)
{
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::StateStore;

    use crate::{Control, Message, submitter};

    let _ = std::fs::remove_dir_all(dir);
    let mut rig = devices_rig();
    add_device(&rig.world, "mic-2", "Mic Two", Direction::Input);
    rig.refresh();
    let gate = Arc::new(Gate::default());
    rig.world.lock().unwrap().hang_on = Some(("mic-2".to_string(), Arc::clone(&gate)));

    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let runtime = rig.runtime.with_watchdog(Duration::from_millis(50)).with_hang_after(hang_after);
    let (hangs_tx, hangs) = mpsc::channel();
    let control = Control::new(State::new(), runtime, StateStore::new(dir), core.clone(), Vec::new())
        .with_hang_handler(move |hang| {
            let _ = hangs_tx.send(hang.clone());
        });
    let thread = control.spawn(rx).unwrap();
    (gate, core, tx, thread, hangs)
}

#[test]
fn a_worker_that_stays_in_one_call_too_long_saves_the_state_and_asks_to_exit_once() {
    use model::{DeviceRole, StateStore};

    let dir = std::env::temp_dir().join(format!("app-hang-exit-test-{}", std::process::id()));
    let (gate, core, tx, thread, hangs) = hanging_control(&dir, Duration::from_millis(400));
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        assert_eq!(core.execute(Command::AddChannel { name: "Voice".into() }).await, Ok(()));
        let select_mic = Command::SelectDevice { role: DeviceRole::Mic, uid: "mic-2".into() };
        assert_eq!(core.execute(select_mic).await, Ok(()));
    });

    assert!(hangs.recv_timeout(Duration::from_millis(200)).is_err(), "too early: the call is only slow");
    let hang = hangs.recv_timeout(Duration::from_secs(5)).expect("the hang was never reported");
    assert!(hang.operation.contains("device mic-2"), "says which call: {}", hang.operation);
    assert!(hang.waited >= Duration::from_millis(400));
    let saved = StateStore::new(&dir).load().state;
    assert!(saved.channels.iter().any(|c| c.name == "Voice"), "the state is on disk before the handler runs");
    assert!(hangs.recv_timeout(Duration::from_millis(300)).is_err(), "asked only once");

    gate.release();
    tx.send(crate::Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slow_call_that_comes_back_before_the_limit_is_not_a_hang() {
    use model::DeviceRole;

    let dir = std::env::temp_dir().join(format!("app-slow-call-test-{}", std::process::id()));
    let (gate, core, tx, thread, hangs) = hanging_control(&dir, Duration::from_secs(30));
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let select_mic = Command::SelectDevice { role: DeviceRole::Mic, uid: "mic-2".into() };
        assert_eq!(core.execute(select_mic).await, Ok(()));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(core.state().engine.message.as_deref().is_some_and(|m| m.contains("not responding")), "reported as stuck");
        gate.release();
        tokio::time::sleep(Duration::from_millis(300)).await;
    });
    assert!(hangs.try_recv().is_err());

    tx.send(crate::Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
