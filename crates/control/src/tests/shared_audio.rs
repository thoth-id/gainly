//! System and Alerts from the driver's shared memory, and the fall back to the tap devices
//! (ADR-0029), against the fake platform.

use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::Ordering;

use model::{CaptureReason, MixId};
use platform::Direction;

use super::*;

/// The driver is there with Virtual Output, Virtual Alerts and their taps, a mic and a speaker.
/// `supported` says whether the driver can publish shared memory.
fn shared_rig(supported: bool) -> Rig {
    let mut rig = Rig::new();
    rig.world.lock().unwrap().shared.supported = supported;
    rig.install_driver();
    rig.install_alerts();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    rig
}

fn tap_open(rig: &Rig, uid: &str) -> bool {
    rig.world.lock().unwrap().inputs.contains_key(uid)
}

fn opens(rig: &Rig) -> Vec<Option<String>> {
    rig.world.lock().unwrap().shared.opens.clone()
}

fn render(rig: &Rig) -> (bool, bool) {
    let mut out = vec![0.0_f32; FRAMES * 2];
    {
        let mut w = rig.world.lock().unwrap();
        let callback = w.outputs.get_mut(&rig.profile.mic_feed_uid).expect("the engine runs on the mic feed");
        assert_no_alloc(|| callback(&mut out));
    }
    let meters = rig.runtime.read_meters(&rig.state);
    let heard = |id: &str| meters.channels[id].iter().any(|db| *db > -100.0);
    (heard("system"), heard("alerts"))
}

#[test]
fn system_and_alerts_play_from_shared_memory_without_opening_a_tap() {
    let rig = shared_rig(true);
    assert_eq!(opens(&rig), [None]);
    set_in_use(&rig, &rig.profile.output_uid, true);
    set_in_use(&rig, &rig.profile.alerts_uid, true);
    assert!(!tap_open(&rig, &rig.profile.output_tap_uid));
    assert!(!tap_open(&rig, &rig.profile.alerts_tap_uid));

    // The engine reads a delay behind its clock: 1024 frames here, two blocks of 512. System's
    // frames sit at 136 to 199, which the block at time 1024 reads; Alerts at 1000 to 1019,
    // which the block at time 1536 reads.
    let heard: Vec<(bool, bool)> = (0..6).map(|_| render(&rig)).collect();
    assert_eq!(heard, [(false, false), (false, false), (true, false), (false, true), (false, false), (false, false)]);
}

#[test]
fn the_channels_stay_live_while_their_source_runs_with_nothing_opened() {
    let mut rig = shared_rig(true);
    let system = |rig: &Rig| rig.state.channel("system").unwrap().capture.clone();
    assert!(!system(&rig).active);

    set_in_use(&rig, &rig.profile.output_uid, true);
    rig.refresh();
    assert!(system(&rig).active, "live while an app plays to Virtual Output");
    assert_eq!(system(&rig).reasons, [CaptureReason::Personal]);
    assert!(!tap_open(&rig, &rig.profile.output_tap_uid), "and still no input device is open");

    set_in_use(&rig, &rig.profile.output_uid, false);
    rig.refresh();
    assert!(system(&rig).reasons.is_empty());
    assert!(!tap_open(&rig, &rig.profile.output_tap_uid));
}

#[test]
fn the_sends_and_meters_work_as_with_a_tap() {
    let mut rig = shared_rig(true);
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Personal, muted: true });
    let sends = rig.runtime.read_meters(&rig.state).sends;
    assert!(sends.contains_key("system"), "the channel keeps its slot and its send meters");
    let (system, _) = (0..4).map(|_| render(&rig)).fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1));
    assert!(system, "the channel meter shows it even when the send is muted");
}

#[test]
fn a_driver_that_cannot_publish_keeps_the_tap_devices() {
    let mut rig = shared_rig(false);
    assert!(opens(&rig).is_empty());
    set_in_use(&rig, &rig.profile.output_uid, true);
    rig.refresh();
    assert!(tap_open(&rig, &rig.profile.output_tap_uid), "opened on demand, as before");
    set_in_use(&rig, &rig.profile.output_uid, false);
}

#[test]
fn an_unsupported_driver_is_asked_once_not_at_every_look() {
    let mut rig = shared_rig(false);
    let asked = rig.world.lock().unwrap().shared.support_checks;
    assert_eq!(asked, 1);
    for _ in 0..5 {
        rig.refresh();
    }
    assert_eq!(rig.world.lock().unwrap().shared.support_checks, asked);

    // A new driver (new device IDs after coreaudiod restarted) is asked again.
    for uid in [rig.profile.mic_feed_uid.clone(), rig.profile.output_uid.clone()] {
        remove_device(&rig.world, &uid);
    }
    rig.refresh();
    add_device(&rig.world, &rig.profile.mic_feed_uid, "feed", Direction::Output);
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    rig.refresh();
    rig.world.lock().unwrap().shared.supported = true;
    rig.refresh();
    assert_eq!(rig.world.lock().unwrap().shared.support_checks, asked + 1);
}

#[test]
fn a_refused_name_falls_back_to_the_taps_and_tries_again_later() {
    let mut rig = shared_rig_refusing();
    assert_eq!(opens(&rig).len(), 1, "tried once");
    set_in_use(&rig, &rig.profile.output_uid, true);
    rig.refresh();
    assert!(tap_open(&rig, &rig.profile.output_tap_uid), "reads the tap while shared memory is out");
    assert_eq!(opens(&rig).len(), 1, "not retried before the delay");
}

fn shared_rig_refusing() -> Rig {
    let mut rig = Rig::new();
    {
        let mut w = rig.world.lock().unwrap();
        w.shared.supported = true;
        w.shared.fail = Some("the driver refused".to_string());
    }
    rig.install_driver();
    rig.install_alerts();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    rig
}

#[test]
fn a_damaged_object_falls_back_to_the_taps() {
    let mut rig = Rig::new();
    {
        let mut w = rig.world.lock().unwrap();
        w.shared.supported = true;
        w.shared.corrupt = true;
    }
    rig.install_driver();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    set_in_use(&rig, &rig.profile.output_uid, true);
    rig.refresh();
    assert!(tap_open(&rig, &rig.profile.output_tap_uid));
    assert_eq!(rig.runtime.read_meters(&rig.state).channels.len(), rig.state.channels.len());
}

#[test]
fn the_link_is_made_again_when_the_driver_comes_back_with_new_device_ids() {
    let mut rig = shared_rig(true);
    let first = rig.world.lock().unwrap().shared.names;
    assert_eq!(first, 1);
    assert_eq!(render(&rig), (false, false));

    // coreaudiod restarted: the same devices, new IDs.
    for uid in [rig.profile.mic_feed_uid.clone(), rig.profile.output_uid.clone(), rig.profile.output_tap_uid.clone()] {
        remove_device(&rig.world, &uid);
    }
    rig.refresh();
    rig.install_driver();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    rig.refresh();

    let w = rig.world.lock().unwrap();
    assert_eq!(w.shared.names, 2, "a new object was asked for");
    assert_eq!(w.shared.opens[1].as_deref(), Some("/mx.fake00000000000000000001"), "the driver is told what to clean up");
    drop(w);
    assert!(!tap_open(&rig, &rig.profile.output_tap_uid));
    let heard: Vec<(bool, bool)> = (0..4).map(|_| render(&rig)).collect();
    assert!(heard.iter().any(|h| h.0), "System plays from the new object: {heard:?}");
}

#[test]
fn an_object_that_lost_its_generation_is_replaced() {
    let mut rig = shared_rig(true);
    let object = rig.world.lock().unwrap().shared.object.clone().unwrap();
    // The generation is the first half of the fourth word of the header.
    object[3].store(0, Ordering::SeqCst);
    rig.refresh();
    assert_eq!(rig.world.lock().unwrap().shared.names, 2);
    let heard: Vec<(bool, bool)> = (0..4).map(|_| render(&rig)).collect();
    assert!(heard.iter().any(|h| h.0), "System plays from the new object");
}

#[test]
fn losing_the_object_for_good_goes_back_to_the_taps_without_dropping_the_channel() {
    let mut rig = shared_rig(true);
    rig.world.lock().unwrap().shared.fail = Some("the driver refused".to_string());
    let object = rig.world.lock().unwrap().shared.object.clone().unwrap();
    object[3].store(0, Ordering::SeqCst);
    set_in_use(&rig, &rig.profile.output_uid, true);
    rig.refresh();
    assert!(tap_open(&rig, &rig.profile.output_tap_uid));
    assert_eq!(render(&rig), (false, false));
}

#[test]
fn the_name_of_the_last_object_survives_a_restart_of_the_core() {
    let dir = std::env::temp_dir().join(format!("app-shared-name-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shared-audio-name");

    let make = |file: &std::path::Path| {
        let (worker, world, profile) = reconciler(CAPTURE_HOLD);
        add_device(&world, &profile.output_uid, "Virtual Output", Direction::Output);
        world.lock().unwrap().shared.supported = true;
        (worker.with_shared_name_file(file.to_path_buf()), world, profile)
    };
    let topology = |profile: &DriverProfile| {
        let gate = Some(GatePlan { wish: personal_only(), source: Source::VirtualOutput });
        let plan = InputPlan { slot: 1, label: "System".into(), spec: Spec::Device(profile.output_tap_uid.clone()), gate };
        Topology { generation: 1, inputs: vec![plan], personal: Spec::Idle, stream: Spec::Idle, track_playing: false }
    };

    let (mut first, world, profile) = make(&file);
    first.apply_at(&topology(&profile), Instant::now());
    assert_eq!(world.lock().unwrap().shared.opens, [None]);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(saved, "/mx.fake00000000000000000001");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "only the user may read the name");
    drop(first);

    // The core crashed and starts again: the driver is told which object to remove.
    let (mut second, world, profile) = make(&file);
    second.apply_at(&topology(&profile), Instant::now());
    assert_eq!(world.lock().unwrap().shared.opens, [Some(saved)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_attempt_is_retried_after_the_delay_with_a_new_name() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    add_device(&world, &profile.output_uid, "Virtual Output", Direction::Output);
    {
        let mut w = world.lock().unwrap();
        w.shared.supported = true;
        w.shared.fail = Some("busy".to_string());
    }
    let gate = Some(GatePlan { wish: personal_only(), source: Source::VirtualOutput });
    let plan = InputPlan { slot: 1, label: "System".into(), spec: Spec::Device(profile.output_tap_uid.clone()), gate };
    let topology = Topology { generation: 1, inputs: vec![plan], personal: Spec::Idle, stream: Spec::Idle, track_playing: false };

    let t0 = Instant::now();
    worker.apply_at(&topology, t0);
    worker.apply_at(&topology, t0 + Duration::from_secs(2));
    assert_eq!(world.lock().unwrap().shared.opens.len(), 1, "the delay has not passed");

    world.lock().unwrap().shared.fail = None;
    worker.apply_at(&topology, t0 + Duration::from_secs(6));
    assert_eq!(world.lock().unwrap().shared.opens.len(), 2);
    worker.apply_at(&topology, t0 + Duration::from_secs(8));
    assert_eq!(world.lock().unwrap().shared.opens.len(), 2, "linked now, nothing more to ask");
}

#[test]
fn a_restart_that_keeps_the_device_ids_is_noticed_by_the_nonce() {
    let mut rig = shared_rig(true);
    assert_eq!(rig.world.lock().unwrap().shared.names, 1);
    rig.refresh();
    assert_eq!(rig.world.lock().unwrap().shared.names, 1, "nothing changed, nothing asked");

    // The driver restarted: same devices, same IDs, no writer in the old object.
    rig.world.lock().unwrap().shared.nonce += 1;
    rig.refresh();
    let w = rig.world.lock().unwrap();
    assert_eq!(w.shared.names, 2);
    assert_eq!(w.shared.opens[1].as_deref(), Some("/mx.fake00000000000000000001"));
    drop(w);
    let heard: Vec<(bool, bool)> = (0..4).map(|_| render(&rig)).collect();
    assert!(heard.iter().any(|h| h.0), "System plays from the new object: {heard:?}");
}

fn system_topology(profile: &DriverProfile, wish: Wish) -> Topology {
    let gate = Some(GatePlan { wish, source: Source::VirtualOutput });
    let plan = InputPlan { slot: 1, label: "System".into(), spec: Spec::Device(profile.output_tap_uid.clone()), gate };
    Topology { generation: 1, inputs: vec![plan], personal: Spec::Idle, stream: Spec::Idle, track_playing: false }
}

fn linked_worker() -> (Reconciler, Shared, DriverProfile) {
    let (worker, world, profile) = reconciler(CAPTURE_HOLD);
    add_device(&world, &profile.output_uid, "Virtual Output", Direction::Output);
    world.lock().unwrap().shared.supported = true;
    (worker, world, profile)
}

#[test]
fn a_running_source_whose_ring_does_not_move_goes_back_to_the_taps() {
    let (mut worker, world, profile) = linked_worker();
    let topology = system_topology(&profile, personal_only());
    world.lock().unwrap().in_use.push(profile.output_uid.clone());
    let t0 = Instant::now();
    // 3 s with the source running and the ring still is a dead writer.
    for seconds in [0, 1, 2] {
        worker.apply_at(&topology, t0 + Duration::from_secs(seconds));
        assert!(!world.lock().unwrap().inputs.contains_key(&profile.output_tap_uid), "still waiting for the writer");
    }
    worker.apply_at(&topology, t0 + Duration::from_secs(4));
    assert!(world.lock().unwrap().inputs.contains_key(&profile.output_tap_uid), "the tap carries the sound now");
    assert_eq!(world.lock().unwrap().shared.names, 1);

    worker.apply_at(&topology, t0 + Duration::from_secs(8));
    assert_eq!(world.lock().unwrap().shared.names, 1, "not asked again before the delay");
    worker.apply_at(&topology, t0 + Duration::from_secs(10));
    assert_eq!(world.lock().unwrap().shared.names, 2, "asked again with a new name");
}

#[test]
fn an_idle_source_is_never_a_stall() {
    let (mut worker, world, profile) = linked_worker();
    let topology = system_topology(&profile, personal_only());
    let t0 = Instant::now();
    for seconds in [0, 5, 30, 300] {
        worker.apply_at(&topology, t0 + Duration::from_secs(seconds));
    }
    assert_eq!(world.lock().unwrap().shared.names, 1);
    assert!(!world.lock().unwrap().inputs.contains_key(&profile.output_tap_uid));
}

#[test]
fn a_damaged_name_file_does_not_cost_the_link() {
    let dir = std::env::temp_dir().join(format!("app-shared-damaged-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shared-audio-name");

    for content in ["", "/mx.", "/mx.abc", "garbage with spaces", "/mx.abcdefghijklmnopqrstuvwx /etc/passwd", "/mx.ab/cdefghijklmnopqrstuvw"] {
        std::fs::write(&file, content).unwrap();
        let (worker, world, profile) = linked_worker();
        let mut worker = worker.with_shared_name_file(file.clone());
        worker.apply_at(&system_topology(&profile, personal_only()), Instant::now());
        assert_eq!(world.lock().unwrap().shared.opens, [None], "{content:?} is not handed to the driver");
        assert_eq!(world.lock().unwrap().shared.names, 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_name_file_is_replaced_whole_with_the_user_only_mode() {
    let dir = std::env::temp_dir().join(format!("app-shared-mode-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shared-audio-name");
    std::fs::write(&file, "/mx.abcdefghijklmnopqrstuvwx").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

    let (worker, world, profile) = linked_worker();
    let mut worker = worker.with_shared_name_file(file.clone());
    worker.apply_at(&system_topology(&profile, personal_only()), Instant::now());
    assert_eq!(world.lock().unwrap().shared.opens, [Some("/mx.abcdefghijklmnopqrstuvwx".to_string())]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "/mx.fake00000000000000000001");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "a looser file is not kept");
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "no temporary file stays: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_change_of_buffer_size_moves_the_read_delay() {
    let mut rig = shared_rig(true);
    // Virtual Output now buffers 2048 frames. The engine has to read further behind, or it asks
    // for frames the driver has not written yet.
    rig.world.lock().unwrap().timings.get_mut(&rig.profile.output_uid).unwrap().buffer_frames = 2048;
    rig.refresh();
    let heard: Vec<bool> = (0..8).map(|_| render(&rig).0).collect();
    // The frames at 136 to 199 are read at the engine's time plus 512 (master) plus 2048.
    assert_eq!(heard, [false, false, false, false, false, true, false, false]);
}
