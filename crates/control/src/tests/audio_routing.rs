//! Mic and app capture, holds, taps, mutes and volumes in the engine against the fake platform.

use super::*;

#[test]
fn the_mic_stays_closed_until_an_app_uses_virtual_chat() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    assert!(!mic_open(&rig), "nothing can hear the mic");
    assert!(!rig.state.mic.active);
    assert!(rig.state.mic.reasons.is_empty());
    assert_eq!(rig.state.engine.message, None, "an idle mic is not a problem");

    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    assert!(mic_open(&rig));
    assert!(rig.state.mic.active);
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Chat]);
    let (chat, _) = rig.pump(&["mic"], 30);
    assert!(peak(&chat) > 0.1);
}

#[test]
fn a_muted_chat_send_keeps_the_mic_closed_even_when_an_app_listens() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true });
    assert!(!mic_open(&rig));
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: false });
    assert!(mic_open(&rig));

    rig.run(Command::SetMixMute { mix: MixId::Chat, muted: true });
    assert!(rig.state.mic.reasons.is_empty(), "a muted chat mix is not heard either");
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: 0.0 });
    assert!(!mic_open(&rig), "a send at zero is not heard");
}

#[test]
fn the_personal_send_opens_the_mic_when_an_output_is_selected() {
    let mut rig = Rig::new();
    rig.install_driver();
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    rig.refresh();
    assert!(!mic_open(&rig), "personal is on but there is no output to hear it");

    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    assert!(mic_open(&rig));
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);

    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Personal, muted: true });
    assert!(rig.state.mic.reasons.is_empty());
}

#[test]
fn a_mic_send_change_reaches_the_worker_without_the_periodic_refresh() {
    use std::sync::mpsc;
    use api::CoreHandle;
    use model::StateStore;

    use crate::{Control, Message, submitter};

    let dir = std::env::temp_dir().join(format!("app-gate-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::with_hold(CAPTURE_HOLD);
    for command in [
        Command::SetMute { channel: "mic".into(), mix: MixId::Personal, muted: true },
        Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true },
    ] {
        apply(&mut rig.state, command).unwrap();
    }
    rig.install_driver();
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    rig.refresh();
    set_in_use(&rig, &chat_uid(&rig), true);
    let world = Arc::clone(&rig.world);

    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(rig.state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new());
    let thread = control.spawn(rx).unwrap();
    assert!(!world.lock().unwrap().inputs.contains_key("mic"));

    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let started = Instant::now();
    runtime.block_on(async {
        let unmute = Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: false };
        assert_eq!(core.execute(unmute).await, Ok(()));
    });
    wait_until("the mic to open", || world.lock().unwrap().inputs.contains_key("mic"));
    assert!(started.elapsed() < Duration::from_millis(1500), "opened by the command, not by the 2 s refresh");

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    assert!(!core.state().channels.last().unwrap().sends.personal.muted, "a quit while paused unmutes");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mic_closes_only_after_the_hold() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    let mic_open = || world.lock().unwrap().inputs.contains_key("mic");
    let chat_only = Wish { enabled: true, chat: true, stream: false, personal: false };
    let topology = mic_topology(Some(chat_only));
    let t0 = Instant::now();
    world.lock().unwrap().in_use.push(profile.mic_uid.clone());
    worker.apply_at(&topology, t0);
    assert!(mic_open());

    world.lock().unwrap().in_use.clear();
    assert!(worker.gates_changed(t0 + secs(1)), "the reason is gone");
    assert!(mic_open(), "a short gap does not close it");
    assert_eq!(worker.next_wake(t0 + secs(1)), APPS_EVERY.min(secs(3)));
    assert!(!worker.gates_changed(t0 + secs(3)));
    assert!(mic_open(), "the hold ends 3 s after the need did, at t0 + 4 s");
    assert!(worker.gates_changed(t0 + secs(4)));
    assert!(!mic_open());

    world.lock().unwrap().in_use.push(profile.mic_uid.clone());
    assert!(worker.gates_changed(t0 + secs(5)));
    assert!(mic_open(), "opening does not wait");
}

#[test]
fn a_need_that_returns_during_the_hold_keeps_the_mic_open() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    let chat_only = Wish { enabled: true, chat: true, stream: false, personal: false };
    let topology = mic_topology(Some(chat_only));
    let t0 = Instant::now();
    world.lock().unwrap().in_use.push(profile.mic_uid.clone());
    worker.apply_at(&topology, t0);
    world.lock().unwrap().in_use.clear();
    worker.gates_changed(t0 + secs(1));
    world.lock().unwrap().in_use.push(profile.mic_uid.clone());
    worker.gates_changed(t0 + secs(2));
    world.lock().unwrap().in_use.clear();
    worker.gates_changed(t0 + secs(3));
    worker.gates_changed(t0 + secs(5));
    assert!(world.lock().unwrap().inputs.contains_key("mic"), "the quiet time started over at t0 + 3 s");
    worker.gates_changed(t0 + secs(7));
    assert!(!world.lock().unwrap().inputs.contains_key("mic"));
}

#[test]
fn the_system_tap_closes_only_after_the_hold() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    let tap_open = || world.lock().unwrap().inputs.contains_key(&profile.output_tap_uid);
    let plan = gated(1, "System", Spec::Device(profile.output_tap_uid.clone()), personal_only(), Source::VirtualOutput);
    let topology = topology_of(vec![plan]);
    let t0 = Instant::now();
    worker.apply_at(&topology, t0);
    assert!(!tap_open(), "nothing plays to Virtual Output");

    world.lock().unwrap().in_use.push(profile.output_uid.clone());
    assert!(worker.gates_changed(t0 + secs(1)));
    assert!(tap_open());

    world.lock().unwrap().in_use.clear();
    worker.gates_changed(t0 + secs(2));
    assert!(tap_open(), "a short gap does not close it");
    worker.gates_changed(t0 + secs(4));
    assert!(tap_open());
    assert!(worker.gates_changed(t0 + secs(5)));
    assert!(!tap_open());
}

#[test]
fn an_app_stops_being_read_after_the_hold_but_stays_muted() {
    let (mut worker, world, _) = reconciler(CAPTURE_HOLD);
    let plan = gated(2, "Voice", Spec::Apps(vec!["com.example.app".into()]), personal_only(), Source::Apps(vec!["com.example.app".into()]));
    let topology = topology_of(vec![plan]);
    let t0 = Instant::now();
    world.lock().unwrap().processes.push(("com.example.app".into(), 4242));
    worker.apply_at(&topology, t0);
    {
        let w = world.lock().unwrap();
        assert!(w.muted.contains(&4242) && !w.taps.contains_key(&4242), "muted, not read, while it is silent");
    }

    world.lock().unwrap().outputting.push("com.example.app".into());
    assert!(worker.gates_changed(t0 + secs(1)));
    assert!(world.lock().unwrap().taps.contains_key(&4242));

    world.lock().unwrap().outputting.clear();
    worker.gates_changed(t0 + secs(2));
    assert!(world.lock().unwrap().taps.contains_key(&4242), "held for a moment");
    assert!(worker.gates_changed(t0 + secs(5)));
    let w = world.lock().unwrap();
    assert!(!w.taps.contains_key(&4242), "no longer read");
    assert!(w.muted.contains(&4242), "still muted: the channel owns the app's sound");
}

#[test]
fn each_app_has_its_own_hold() {
    let (mut worker, world, _) = reconciler(CAPTURE_HOLD);
    let app = |slot, id: &str| gated(slot, id, Spec::Apps(vec![id.into()]), personal_only(), Source::Apps(vec![id.into()]));
    let topology = topology_of(vec![app(2, "com.one"), app(3, "com.two")]);
    let t0 = Instant::now();
    {
        let mut w = world.lock().unwrap();
        w.processes = vec![("com.one".into(), 1), ("com.two".into(), 2)];
        w.outputting = vec!["com.one".into(), "com.two".into()];
    }
    worker.apply_at(&topology, t0);
    assert!(world.lock().unwrap().taps.contains_key(&1) && world.lock().unwrap().taps.contains_key(&2));

    world.lock().unwrap().outputting = vec!["com.two".into()];
    worker.gates_changed(t0 + secs(1));
    worker.gates_changed(t0 + secs(3));
    assert!(world.lock().unwrap().taps.contains_key(&1), "one is still held");
    worker.gates_changed(t0 + secs(4));
    let w = world.lock().unwrap();
    assert!(!w.taps.contains_key(&1) && w.taps.contains_key(&2));
}

#[test]
fn the_manual_switch_closes_the_mic_at_once_and_wins_over_every_reason() {
    let mut rig = devices_rig();
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    assert!(mic_open(&rig));

    rig.run(Command::SetMicEnabled { enabled: false });
    assert!(!mic_open(&rig), "no hold when switched off");
    assert!(!rig.state.mic.enabled && !rig.state.mic.active);
    assert!(rig.state.mic.reasons.is_empty());
    rig.refresh();
    assert!(!mic_open(&rig));

    rig.run(Command::SetMicEnabled { enabled: true });
    assert!(mic_open(&rig));
    assert!(rig.state.mic.active);
}

#[test]
fn mic_reaches_chat_and_personal_and_hot_plug_only_silences_it() {
    let mut rig = devices_rig();
    rig.run(Command::SelectDevice { role: model::DeviceRole::Mic, uid: "mic".into() });
    rig.run(Command::SelectDevice { role: model::DeviceRole::PersonalOutput, uid: "speaker".into() });
    assert_eq!(rig.state.engine.message, None);

    let (chat, personal) = rig.pump(&["mic"], 30);
    assert!(peak(&chat) > 0.1, "mic missing from chat mix");
    assert!(peak(&personal) > 0.1, "mic missing from personal output");

    remove_device(&rig.world, "mic");
    rig.refresh();
    rig.refresh();
    assert!(rig.state.engine.running);
    assert_eq!(rig.state.selection.mic_uid, None);
    let (chat, _) = rig.pump(&[], 30);
    assert_eq!(peak(&chat), 0.0, "removed mic still audible");

    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    rig.refresh();
    assert_eq!(rig.state.engine.message, None);
    let (chat, _) = rig.pump(&["mic"], 30);
    assert!(peak(&chat) > 0.1, "returned mic is silent");
}

#[test]
fn the_mic_is_needed_by_the_mix_the_headphones_play() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    assert!(!mic_open(&rig), "the personal send is muted and Personal is listened");

    rig.run(Command::SetListen { listen: Listen::Chat });
    assert!(mic_open(&rig), "the chat send is heard in the headphones although no app uses Virtual Chat");
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);

    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true });
    assert!(rig.state.mic.reasons.is_empty(), "a muted chat send is not heard");
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: false });
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: true });
    assert!(rig.state.mic.reasons.is_empty(), "the Personal mute silences the headphones");
    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: false });

    rig.run(Command::SetListen { listen: Listen::Stream });
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);

    rig.run(Command::SetListen { listen: Listen::None });
    assert!(rig.state.mic.reasons.is_empty(), "nothing is heard in the headphones");
}

#[test]
fn listening_to_none_gives_no_personal_reason_even_with_the_personal_send_on() {
    let mut rig = devices_rig();
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);
    rig.run(Command::SetListen { listen: Listen::None });
    assert!(rig.state.mic.reasons.is_empty());
    rig.run(Command::SetListen { listen: Listen::Personal });
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Personal]);
}

#[test]
fn the_personal_output_plays_the_listened_mix_and_the_virtual_devices_keep_theirs() {
    let mut rig = devices_rig();
    rig.run(Command::SelectDevice { role: model::DeviceRole::Mic, uid: "mic".into() });
    rig.run(Command::SelectDevice { role: model::DeviceRole::PersonalOutput, uid: "speaker".into() });
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Personal, muted: true });
    let (chat, personal) = rig.pump(&["mic"], 30);
    assert!(peak(&chat) > 0.1);
    assert_eq!(peak(&personal), 0.0, "Personal is listened and the mic is muted in it");

    rig.run(Command::SetListen { listen: Listen::Chat });
    let (chat, personal) = rig.pump(&["mic"], 30);
    assert!(peak(&personal) > 0.1, "the chat mix reaches the headphones");
    assert!((peak(&personal) - peak(&chat)).abs() < 0.02);

    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.5 });
    let (chat_after, personal) = rig.pump(&["mic"], 10);
    let level = 10.0_f32.powf(-30.0 / 20.0);
    assert!((peak(&chat_after) - peak(&chat)).abs() < 0.02, "chat device is untouched by the monitor level");
    assert!((peak(&personal) - peak(&chat) * level).abs() < 0.02, "got {}", peak(&personal));

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: true });
    let (chat_after, personal) = rig.pump(&["mic"], 10);
    assert_eq!(peak(&personal), 0.0, "Personal mute silences the headphones");
    assert!(peak(&chat_after) > 0.1);

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: false });
    rig.run(Command::SetListen { listen: Listen::None });
    let (chat_after, personal) = rig.pump(&["mic"], 10);
    assert_eq!(peak(&personal), 0.0);
    assert!(peak(&chat_after) > 0.1);
}

#[test]
fn mutes_and_volumes_reach_the_engine() {
    let mut rig = devices_rig();
    rig.run(Command::SelectDevice { role: model::DeviceRole::Mic, uid: "mic".into() });
    rig.run(Command::SelectDevice { role: model::DeviceRole::PersonalOutput, uid: "speaker".into() });
    rig.pump(&["mic"], 30);

    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true });
    let (chat, personal) = rig.pump(&["mic"], 10);
    assert_eq!(peak(&chat), 0.0);
    assert!(peak(&personal) > 0.1);

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: true });
    let (_, personal) = rig.pump(&["mic"], 10);
    assert_eq!(peak(&personal), 0.0);

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: false });
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.5 });
    let (_, personal) = rig.pump(&["mic"], 10);
    let expected = 0.5 * 10.0_f32.powf(-30.0 / 20.0);
    assert!((peak(&personal) - expected).abs() < 0.02, "got {}", peak(&personal));
}

#[test]
fn system_channel_reads_the_output_tap() {
    let mut rig = devices_rig();
    set_in_use(&rig, &rig.profile.output_uid.clone(), true);
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Chat, muted: false });
    let tap_uid = rig.profile.output_tap_uid.clone();
    let (chat, _) = rig.pump(&[tap_uid.as_str()], 30);
    assert!(peak(&chat) > 0.1);
    let meters = rig.runtime.read_meters(&rig.state);
    assert!(meters.channels["system"][0] > -20.0);
    assert_eq!(meters.channels["mic"], [-120.0, -120.0]);
}

fn system_capture(rig: &Rig) -> &model::CaptureStatus {
    &rig.state.channel("system").unwrap().capture
}

#[test]
fn the_system_tap_opens_only_while_an_app_plays_to_virtual_output() {
    let mut rig = devices_rig();
    assert!(!tap_open(&rig), "nothing plays to Virtual Output");
    assert!(!system_capture(&rig).active);

    set_in_use(&rig, &output_uid(&rig), true);
    rig.refresh();
    assert!(tap_open(&rig));
    assert!(system_capture(&rig).active);
    assert_eq!(system_capture(&rig).reasons, [CaptureReason::Personal]);
    let (_, personal) = rig.pump(&[rig.profile.output_tap_uid.clone().as_str()], 30);
    assert!(peak(&personal) > 0.1);
}

#[test]
fn the_system_tap_stays_closed_when_none_of_its_sends_can_be_heard() {
    let mut rig = devices_rig();
    set_in_use(&rig, &output_uid(&rig), true);
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Personal, muted: true });
    assert!(!tap_open(&rig), "chat is muted by default and personal was just muted");

    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Stream, muted: false });
    assert!(!tap_open(&rig), "nothing uses Virtual Stream, so it does not carry the system sound");
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Personal, muted: false });
    assert!(tap_open(&rig));
    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: true });
    assert!(system_capture(&rig).reasons.is_empty(), "a muted mix is not heard either");
}

#[test]
fn the_mic_switch_does_not_touch_the_system_tap() {
    let mut rig = devices_rig();
    set_in_use(&rig, &output_uid(&rig), true);
    rig.refresh();
    rig.run(Command::SetMicEnabled { enabled: false });
    assert!(!mic_open(&rig));
    assert!(tap_open(&rig));
    rig.run(Command::SetMicEnabled { enabled: true });
    assert!(mic_open(&rig) && tap_open(&rig));
}

fn capturing(rig: &Rig, pid: u32) -> bool {
    rig.world.lock().unwrap().taps.contains_key(&pid)
}

#[test]
fn app_override_follows_the_app() {
    let mut rig = devices_rig();
    let channel = route_to_new_channel(&mut rig, "Voice", "com.example.app");
    assert!(!rig.state.overrides[0].active, "app is not running yet");
    assert!(rig.world.lock().unwrap().muted.is_empty());

    launch(&rig, "com.example.app", 4242);
    set_playing(&rig, "com.example.app", true);
    rig.refresh();
    assert!(rig.state.overrides[0].active);
    assert_eq!(rig.state.running_apps.len(), 1);
    assert!(capturing(&rig, 4242));

    let block = tone();
    for _ in 0..30 {
        let mut w = rig.world.lock().unwrap();
        w.taps.get_mut(&4242).unwrap()(&block);
        let mut chat = vec![0.0; FRAMES * 2];
        let feed = rig.profile.mic_feed_uid.clone();
        w.outputs.get_mut(&feed).unwrap()(&mut chat);
    }
    let meters = rig.runtime.read_meters(&rig.state);
    assert!(meters.channels[&channel][0] > -20.0, "app audio missing from its channel");

    rig.world.lock().unwrap().processes.clear();
    rig.refresh();
    assert!(!rig.state.overrides[0].active);
    assert!(!muted(&rig, 4242) && !capturing(&rig, 4242), "tap should stop with the app");

    launch(&rig, "com.example.app", 4343);
    rig.refresh();
    assert!(rig.state.overrides[0].active, "override must apply again on relaunch");
    assert!(capturing(&rig, 4343));

    rig.run(Command::RemoveChannel { channel });
    assert!(rig.world.lock().unwrap().taps.is_empty(), "removing the channel stops its tap");
    assert!(rig.world.lock().unwrap().muted.is_empty());
}

#[test]
fn an_app_is_muted_while_it_runs_and_read_once_it_plays() {
    let mut rig = devices_rig();
    let channel = route_to_new_channel(&mut rig, "Voice", "com.example.app");
    launch(&rig, "com.example.app", 4242);
    rig.refresh();
    assert!(muted(&rig, 4242), "the app must not be heard past the app, even before it plays");
    assert!(!capturing(&rig, 4242), "nothing to read until it plays");
    assert!(!rig.state.channel(&channel).unwrap().capture.active);
    assert!(rig.state.overrides[0].active);

    set_playing(&rig, "com.example.app", true);
    rig.refresh();
    assert!(capturing(&rig, 4242));
    let capture = &rig.state.channel(&channel).unwrap().capture;
    assert!(capture.active);
    assert_eq!(capture.reasons, [CaptureReason::Personal]);
}

#[test]
fn a_muted_app_channel_is_never_read_and_never_heard() {
    let mut rig = devices_rig();
    let channel = route_to_new_channel(&mut rig, "Voice", "com.example.app");
    launch(&rig, "com.example.app", 4242);
    set_playing(&rig, "com.example.app", true);
    for mix in MixId::ALL {
        rig.run(Command::SetMute { channel: channel.clone(), mix, muted: true });
    }
    assert!(!capturing(&rig, 4242), "no send reaches a listener");
    assert!(muted(&rig, 4242), "the app stays silent instead of leaking past its muted channel");
}

#[test]
fn each_app_opens_and_closes_on_its_own() {
    let mut rig = devices_rig();
    route_to_new_channel(&mut rig, "One", "com.example.one");
    route_to_new_channel(&mut rig, "Two", "com.example.two");
    launch(&rig, "com.example.one", 1);
    launch(&rig, "com.example.two", 2);
    set_playing(&rig, "com.example.one", true);
    rig.refresh();
    assert!(capturing(&rig, 1) && !capturing(&rig, 2));
    assert!(muted(&rig, 1) && muted(&rig, 2));

    set_playing(&rig, "com.example.two", true);
    rig.refresh();
    assert!(capturing(&rig, 1) && capturing(&rig, 2));
    set_playing(&rig, "com.example.one", false);
    assert!(capturing(&rig, 1) && capturing(&rig, 2), "the hold has not ended");
}

#[test]
fn suspend_releases_every_gated_source_and_the_next_refresh_restores_them() {
    let mut rig = devices_rig();
    route_to_new_channel(&mut rig, "Voice", "com.example.app");
    launch(&rig, "com.example.app", 4242);
    set_playing(&rig, "com.example.app", true);
    set_in_use(&rig, &output_uid(&rig), true);
    rig.refresh();
    assert!(capturing(&rig, 4242) && tap_open(&rig));

    rig.suspend();
    assert!(!capturing(&rig, 4242) && !muted(&rig, 4242) && !tap_open(&rig) && !mic_open(&rig));
    rig.refresh();
    assert!(capturing(&rig, 4242) && tap_open(&rig));
}

#[test]
fn replaced_master_rebuilds_every_bridge() {
    let mut rig = devices_rig();
    rig.run(Command::SelectDevice { role: model::DeviceRole::Mic, uid: "mic".into() });
    rig.pump(&["mic"], 30);
    let feed = rig.profile.mic_feed_uid.clone();
    remove_device(&rig.world, &feed);
    rig.refresh();
    assert!(!rig.state.engine.running);
    assert!(rig.world.lock().unwrap().inputs.is_empty(), "bridges must go with the engine");

    add_device(&rig.world, &feed, "feed", Direction::Output);
    rig.refresh();
    assert!(rig.state.engine.running);
    let (chat, _) = rig.pump(&["mic"], 30);
    assert!(peak(&chat) > 0.1);
}

fn alerts_capture(rig: &Rig) -> &model::CaptureStatus {
    &rig.state.channel("alerts").unwrap().capture
}

#[test]
fn the_alerts_tap_opens_only_while_a_sound_plays_to_virtual_alerts() {
    let mut rig = devices_rig();
    rig.install_alerts();
    rig.refresh();
    assert!(!alerts_tap_open(&rig), "nothing plays to Virtual Alerts");
    assert!(!alerts_capture(&rig).active);

    set_in_use(&rig, &rig.profile.alerts_uid.clone(), true);
    rig.refresh();
    assert!(alerts_tap_open(&rig));
    assert!(alerts_capture(&rig).active);
    assert_eq!(alerts_capture(&rig).reasons, [CaptureReason::Personal]);
    assert!(!tap_open(&rig), "the system channel stays closed");
    let (chat, personal) = rig.pump(&[rig.profile.alerts_tap_uid.clone().as_str()], 30);
    assert!(peak(&personal) > 0.1, "alerts are heard in personal");
    assert_eq!(peak(&chat), 0.0, "and kept out of chat");
}

#[test]
fn the_alerts_tap_closes_only_after_the_hold() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    let tap_open = || world.lock().unwrap().inputs.contains_key(&profile.alerts_tap_uid);
    add_device(&world, &profile.alerts_tap_uid, "tap", Direction::Input);
    let plan = gated(3, "Alerts", Spec::Device(profile.alerts_tap_uid.clone()), personal_only(), Source::VirtualAlerts);
    let topology = topology_of(vec![plan]);
    let t0 = Instant::now();
    worker.apply_at(&topology, t0);
    assert!(!tap_open(), "nothing plays to Virtual Alerts");

    world.lock().unwrap().in_use.push(profile.alerts_uid.clone());
    assert!(worker.gates_changed(t0 + secs(1)));
    assert!(tap_open());

    world.lock().unwrap().in_use.clear();
    worker.gates_changed(t0 + secs(2));
    assert!(tap_open(), "a short gap does not close it");
    assert!(worker.gates_changed(t0 + secs(5)));
    assert!(!tap_open());
}

#[test]
fn the_system_sounds_go_to_virtual_alerts_and_come_back_when_they_drift() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    world.lock().unwrap().system_sounds = Some("speaker".to_string());
    let topology = mic_topology(None);
    let now = Instant::now();
    let system_sounds = || world.lock().unwrap().system_sounds.clone();

    worker.apply_at(&topology, now);
    assert_eq!(system_sounds().as_deref(), Some("speaker"), "no Virtual Alerts, nothing to point at");

    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    worker.apply_at(&topology, now);
    assert_eq!(system_sounds().as_deref(), Some(profile.alerts_uid.as_str()));

    world.lock().unwrap().system_sounds = Some("headphones".to_string());
    worker.apply_at(&topology, now);
    assert_eq!(system_sounds().as_deref(), Some(profile.alerts_uid.as_str()), "put back after a drift");

    worker.restore_system_sounds();
    assert_eq!(system_sounds().as_deref(), Some("speaker"), "given back to the first device when the app stops");
}

#[test]
fn the_system_sounds_check_costs_no_device_lookup_once_virtual_alerts_has_them() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    let topology = mic_topology(None);
    let now = Instant::now();
    worker.apply_at(&topology, now);
    assert_eq!(world.lock().unwrap().system_sounds.as_deref(), Some(profile.alerts_uid.as_str()));

    world.lock().unwrap().lookups.clear();
    worker.apply_at(&topology, now);
    let lookups = world.lock().unwrap().lookups.clone();
    assert!(!lookups.contains(&profile.alerts_uid), "a restarting audio service makes each lookup wait: {lookups:?}");
}

#[test]
fn a_failed_system_sounds_change_is_not_repeated_until_the_retry_delay_passes() {
    let (mut worker, world, profile) = reconciler(CAPTURE_HOLD);
    add_device(&world, &profile.alerts_uid, "Virtual Alerts", Direction::Output);
    world.lock().unwrap().system_sounds = Some("speaker".to_string());
    world.lock().unwrap().system_sounds_fail = true;
    let topology = mic_topology(None);
    let t0 = Instant::now();
    let sets = || world.lock().unwrap().system_sounds_sets;

    worker.apply_at(&topology, t0);
    worker.apply_at(&topology, t0 + secs(1));
    worker.apply_at(&topology, t0 + secs(4));
    assert_eq!(sets(), 1, "no hammering while the audio service is away");

    world.lock().unwrap().system_sounds_fail = false;
    worker.apply_at(&topology, t0 + secs(6));
    assert_eq!(sets(), 2);
    assert_eq!(world.lock().unwrap().system_sounds.as_deref(), Some(profile.alerts_uid.as_str()));
}
