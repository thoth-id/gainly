//! The mic gates of talk, push-to-talk and privacy in the audio runtime, against the fake platform.

use super::*;

fn mic_gain(rig: &Rig, mix: audio::params::Mix) -> (f32, f32) {
    let params = &rig.runtime.shared().expect("engine").params;
    (params.target(0, mix), params.send_gains(0)[mix as usize])
}

fn talk(open: &[MixId], close: &[MixId]) -> Command {
    Command::Talk { open: open.to_vec(), close: close.to_vec(), latched: false }
}

#[test]
fn push_to_talk_silences_the_mic_send_but_keeps_the_mic_open_for_the_call() {
    use audio::params::Mix;

    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true });
    assert!(mic_open(&rig), "the mic is open before the key is pressed");
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Chat]);
    assert_eq!(mic_gain(&rig, Mix::Chat), (0.0, 0.0), "the send is silent, so is its meter");
    assert!(mic_gain(&rig, Mix::Stream).0 > 0.0, "only the push-to-talk mix is affected");

    rig.run(talk(&[MixId::Chat], &[]));
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0 && mic_gain(&rig, Mix::Chat).1 > 0.0);
    rig.run(Command::StopTalk);
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0, "held open for the release");
    rig.state.talk.held.clear();
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true });
    assert_eq!(mic_gain(&rig, Mix::Chat), (0.0, 0.0));
}

#[test]
fn a_stored_mute_does_not_open_the_mic_for_push_to_talk() {
    let mut rig = quiet_mic_rig(Duration::ZERO);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true });
    assert!(mic_open(&rig));
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true });
    assert!(rig.state.mic.reasons.is_empty());
    assert!(!mic_open(&rig));
}

#[test]
fn an_open_talk_plays_a_muted_send_and_opens_the_mic() {
    use audio::params::Mix;

    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetMute { channel: "mic".into(), mix: MixId::Chat, muted: true });
    assert!(!mic_open(&rig));
    rig.run(talk(&[MixId::Chat], &[]));
    assert!(mic_open(&rig));
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0);
    rig.run(talk(&[], &[MixId::Chat]));
    assert_eq!(mic_gain(&rig, Mix::Chat).0, 0.0);
}

#[test]
fn privacy_mutes_the_mic_in_every_mix_but_not_other_channels() {
    use audio::params::Mix;

    let mut rig = devices_rig();
    let system = rig.runtime.shared().unwrap().params.target(1, Mix::Personal);
    assert!(system > 0.0);
    rig.run(Command::SetPrivacy { enabled: true });
    for mix in Mix::ALL {
        assert_eq!(mic_gain(&rig, mix), (0.0, 0.0));
    }
    assert_eq!(rig.runtime.shared().unwrap().params.target(1, Mix::Personal), system);
    rig.run(talk(&[MixId::Personal], &[]));
    assert_eq!(mic_gain(&rig, Mix::Personal), (0.0, 0.0), "Privacy wins over an open");
    rig.run(Command::SetPrivacy { enabled: false });
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0);
}

#[test]
fn the_mic_ramps_over_15_ms() {
    let rig = devices_rig();
    let params = &rig.runtime.shared().unwrap().params;
    assert_eq!(params.ramps()[0], [720; 3]);
    assert_eq!(params.ramps()[1], [0; 3], "other channels keep the one block ramp");
}

#[test]
fn a_stored_state_change_of_talk_runtime_fields_is_not_saved() {
    use model::StateStore;

    let mut state = State::new();
    let saved = StateStore::snapshot(&state).unwrap();
    apply(&mut state, talk(&[MixId::Chat], &[MixId::Stream])).unwrap();
    apply(&mut state, Command::SetPrivacy { enabled: true }).unwrap();
    state.talk.muted_speech = true;
    assert_eq!(StateStore::snapshot(&state).unwrap(), saved, "the privacy scene is not stored either");
}
