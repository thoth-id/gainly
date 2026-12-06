//! Device lists, smart switch, sleep, Bluetooth and the driver's listeners against the fake platform.

use super::*;

#[test]
fn refreshes_are_ignored_while_the_system_sleeps() {
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::StateStore;

    use crate::{Control, Message, submitter};

    let dir = std::env::temp_dir().join(format!("app-sleep-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rig = devices_rig();
    let world = Arc::clone(&rig.world);
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(rig.state, rig.runtime, StateStore::new(&dir), core, Vec::new());
    let thread = control.spawn(rx).unwrap();
    let mic_open = || world.lock().unwrap().inputs.contains_key("mic");
    assert!(mic_open());

    tx.send(Message::Power(PowerEvent::WillSleep)).unwrap();
    wait_until("the mic to be released", || !mic_open());
    for _ in 0..5 {
        tx.send(Message::Refresh).unwrap();
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(!mic_open(), "nothing is rebuilt while asleep");

    tx.send(Message::Power(PowerEvent::DidWake)).unwrap();
    wait_until("the mic to come back", mic_open);

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn suspend_forgets_the_topology_so_nothing_reopens_while_asleep() {
    let (mut worker, world, _) = reconciler(CAPTURE_HOLD);
    let now = Instant::now();
    worker.apply_at(&mic_topology(Some(personal_only())), now);
    assert!(world.lock().unwrap().inputs.contains_key("mic"));

    worker.suspend();
    assert!(!world.lock().unwrap().inputs.contains_key("mic"));
    assert!(!worker.gates_changed(now), "no topology, nothing to apply");
    assert_eq!(worker.next_wake(now), APPS_EVERY);
    assert!(!world.lock().unwrap().inputs.contains_key("mic"));

    worker.apply_at(&mic_topology(Some(personal_only())), now);
    assert!(world.lock().unwrap().inputs.contains_key("mic"), "the next topology brings it back");
}

#[test]
fn a_topology_without_a_gate_never_leaves_the_worker_spinning() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    let now = Instant::now();
    world.lock().unwrap().in_use.push(profile.mic_uid.clone());
    let chat_only = Wish { enabled: true, chat: true, stream: false, personal: false };
    worker.apply_at(&mic_topology(Some(chat_only)), now);
    world.lock().unwrap().in_use.clear();
    worker.apply_at(&mic_topology(Some(chat_only)), now);
    assert!(worker.next_wake(now) <= APPS_EVERY && worker.next_wake(now) > Duration::ZERO, "holding, so it wakes for the hold");

    worker.apply_at(&mic_topology(None), now);
    assert_eq!(worker.next_wake(now), APPS_EVERY);
    assert!(!worker.gates_changed(now + CAPTURE_HOLD * 2));
}

#[test]
fn missing_driver_is_reported_and_recovers() {
    let mut rig = Rig::new();
    rig.refresh();
    assert!(!rig.state.engine.running);
    assert!(!rig.state.engine.driver_installed);
    assert!(rig.state.engine.message.as_deref().unwrap().contains("driver is not installed"));

    rig.install_driver();
    rig.refresh();
    assert!(rig.state.engine.running);
    assert!(rig.state.engine.driver_installed);
    assert_eq!(rig.state.engine.message, None);
    assert_eq!(rig.state.engine.sample_rate, 48_000);
}

#[test]
fn device_lists_exclude_driver_devices_and_remember_the_ones_that_left() {
    let mut rig = devices_rig();
    let uids = |d: &[model::Device]| d.iter().map(|d| d.uid.clone()).collect::<Vec<_>>();
    assert_eq!(uids(&rig.state.devices.inputs), ["mic"]);
    assert_eq!(uids(&rig.state.devices.outputs), ["speaker"]);
    assert_eq!(rig.state.selection.mic_uid.as_deref(), Some("mic"));
    remove_device(&rig.world, "mic");
    rig.refresh();
    assert_eq!(rig.state.selection.mic_uid.as_deref(), Some("mic"), "one report is not enough to drop a device");
    rig.refresh();
    let remembered = &rig.state.devices.inputs[0];
    assert!(!remembered.present);
    assert_eq!(remembered.name, "Mic Device");
    assert_eq!(rig.state.selection.mic_uid, None);
}

#[test]
fn own_devices_are_listed_apart_from_the_priority_lists() {
    let mut rig = devices_rig();
    let own = |rig: &Rig| rig.state.devices.own.iter().map(|d| (d.uid.clone(), d.present)).collect::<Vec<_>>();
    let stream_uid = rig.profile.stream_uid.clone().unwrap();
    assert_eq!(
        own(&rig),
        [(rig.profile.mic_uid.clone(), false), (stream_uid.clone(), false), (rig.profile.output_uid.clone(), false)],
        "listed even while the driver devices are missing"
    );

    add_device(&rig.world, &rig.profile.mic_uid, "Virtual Chat", Direction::Input);
    add_device(&rig.world, &stream_uid, "Virtual Stream", Direction::Input);
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    add_device(&rig.world, &rig.profile.output_tap_uid, "Tap", Direction::Input);
    rig.refresh();
    assert_eq!(own(&rig), [(rig.profile.mic_uid.clone(), true), (stream_uid.clone(), true), (rig.profile.output_uid.clone(), true)]);
    let uids = |d: &[model::Device]| d.iter().map(|d| d.uid.clone()).collect::<Vec<_>>();
    assert_eq!(uids(&rig.state.devices.inputs), ["mic"]);
    assert_eq!(uids(&rig.state.devices.outputs), ["speaker"]);
    let uid = rig.profile.mic_uid.clone();
    let command = Command::SelectDevice { role: model::DeviceRole::Mic, uid };
    assert!(matches!(apply(&mut rig.state, command), Err(model::CommandError::OwnDevice(_))));
}

#[test]
fn smart_switch_follows_the_priority_list_and_rewires_the_bridges() {
    let mut rig = devices_rig();
    add_device(&rig.world, "mic-2", "Mic Two", Direction::Input);
    rig.refresh();
    assert_eq!(rig.state.selection.mic_uid.as_deref(), Some("mic"), "a new device never takes the role");
    assert!(!rig.world.lock().unwrap().inputs.contains_key("mic-2"));

    remove_device(&rig.world, "mic");
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.selection.mic_uid.as_deref(), Some("mic-2"));
    assert!(rig.world.lock().unwrap().inputs.contains_key("mic-2"));
    assert_eq!(rig.state.engine.message, None);

    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    rig.refresh();
    assert_eq!(rig.state.selection.mic_uid.as_deref(), Some("mic"));
    let w = rig.world.lock().unwrap();
    assert!(w.inputs.contains_key("mic") && !w.inputs.contains_key("mic-2"));
}

#[test]
fn suspend_releases_devices_and_refresh_brings_them_back() {
    let mut rig = devices_rig();
    rig.run(Command::SelectDevice { role: model::DeviceRole::Mic, uid: "mic".into() });
    assert!(rig.world.lock().unwrap().inputs.contains_key("mic"));
    rig.suspend();
    assert!(!rig.world.lock().unwrap().inputs.contains_key("mic"));
    rig.refresh();
    assert!(rig.world.lock().unwrap().inputs.contains_key("mic"));
}

#[test]
fn paired_bluetooth_headphones_are_listed_absent_and_connect_on_the_same_entry() {
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::StateStore;

    use crate::{Control, Message, submitter};

    let mut rig = devices_rig();
    let headphones = BluetoothDevice {
        address: "0A:1B:2C:3D:4E:53".to_string(),
        name: "Studio Headset".to_string(),
        minor_type: Some("Headphones".to_string()),
        ..BluetoothDevice::default()
    };
    rig.world.lock().unwrap().paired = vec![headphones];
    rig.refresh();
    let uids = |list: &[model::Device]| list.iter().map(|d| (d.uid.clone(), d.present)).collect::<Vec<_>>();
    assert_eq!(uids(&rig.state.devices.outputs), [("speaker".to_string(), true), ("0A-1B-2C-3D-4E-53:output".to_string(), false)]);
    assert_eq!(uids(&rig.state.devices.inputs), [("mic".to_string(), true), ("0A-1B-2C-3D-4E-53:input".to_string(), false)]);
    assert_eq!(rig.state.selection.personal_output_uid.as_deref(), Some("speaker"));

    let dir = std::env::temp_dir().join(format!("app-paired-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let world = Arc::clone(&rig.world);
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(rig.state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new());
    let thread = control.spawn(rx).unwrap();
    let uid = "0A-1B-2C-3D-4E-53:output".to_string();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    assert_eq!(runtime.block_on(core.execute(Command::ConnectDevice { uid })), Ok(()));
    assert_eq!(world.lock().unwrap().connected, ["0A:1B:2C:3D:4E:53"]);
    let unknown = Command::ConnectDevice { uid: "nope".to_string() };
    assert_eq!(runtime.block_on(core.execute(unknown)), Err("device not found: nope".to_string()));
    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A worker that is woken by the virtual devices' listeners, like the real one.
fn listening_reconciler() -> (Reconciler, Shared, DriverProfile, Arc<AtomicU32>) {
    let (worker, world, profile) = reconciler(CAPTURE_HOLD);
    let woken = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&woken);
    let worker = worker.with_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    (worker, world, profile, woken)
}

#[test]
fn the_running_listeners_are_made_again_when_the_driver_devices_get_new_ids() {
    let (mut worker, world, profile, woken) = listening_reconciler();
    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    add_device(&world, &profile.output_uid, "Virtual Output", Direction::Output);
    let topology = mic_topology(None);
    let now = Instant::now();
    worker.apply_at(&topology, now);
    assert_eq!(live_running_watches(&world), 1);
    assert_eq!(fire_running(&world, &profile.alerts_uid), 1);
    assert_eq!(woken.load(Ordering::SeqCst), 1);

    worker.apply_at(&topology, now);
    assert_eq!(world.lock().unwrap().running_watches.len(), 1, "nothing changed, so the listener stays");

    // coreaudiod restarts: the driver's devices come back with new IDs.
    for uid in [&profile.alerts_uid, &profile.output_uid] {
        remove_device(&world, uid);
        add_device(&world, uid, uid, Direction::Output);
    }
    assert_eq!(fire_running(&world, &profile.alerts_uid), 0, "the old listener is deaf to the new device");
    worker.apply_at(&topology, now);
    assert_eq!(live_running_watches(&world), 1, "the old listener is gone");
    assert_eq!(fire_running(&world, &profile.alerts_uid), 1, "Virtual Alerts is heard again");
    assert_eq!(fire_running(&world, &profile.output_uid), 1, "so is Virtual Output (ADR-0019)");
}

#[test]
fn a_device_that_is_missing_while_the_driver_restarts_is_listened_to_once_it_is_back() {
    let (mut worker, world, profile, _woken) = listening_reconciler();
    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    let topology = mic_topology(None);
    let now = Instant::now();
    worker.apply_at(&topology, now);
    remove_device(&world, &profile.alerts_uid);
    worker.apply_at(&topology, now);
    assert_eq!(fire_running(&world, &profile.alerts_uid), 0);
    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    worker.apply_at(&topology, now);
    assert_eq!(fire_running(&world, &profile.alerts_uid), 1);
}

#[test]
fn a_short_alert_after_a_driver_restart_opens_the_alerts_tap_without_waiting_for_the_poll() {
    let mut rig = devices_rig();
    rig.install_alerts();
    rig.refresh();
    let alerts = rig.profile.alerts_uid.clone();
    assert_eq!(fire_running(&rig.world, &alerts), 1);

    for uid in [alerts.clone(), rig.profile.alerts_tap_uid.clone()] {
        remove_device(&rig.world, &uid);
    }
    rig.install_alerts();
    rig.refresh();

    set_in_use(&rig, &alerts, true);
    let started = Instant::now();
    assert_eq!(fire_running(&rig.world, &alerts), 1, "the listener knows the new device");
    wait_until("the alerts tap to open", || alerts_tap_open(&rig));
    assert!(started.elapsed() < Duration::from_millis(1500), "opened by the listener, not by the 2 s poll");
}
