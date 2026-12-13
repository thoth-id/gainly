//! The mic gates of talk, push-to-talk and privacy in the audio runtime, against the fake platform.

use model::TalkTarget;

use super::*;

fn mic_gain(rig: &Rig, mix: audio::params::Mix) -> (f32, f32) {
    let params = &rig.runtime.shared().expect("engine").params;
    (params.target(0, mix), params.send_gains(0)[mix as usize])
}

fn talk(open: &[MixId], close: &[MixId]) -> Command {
    Command::Talk { open: open.to_vec(), close: close.to_vec(), latched: false, target: None }
}

#[test]
fn push_to_talk_silences_the_mic_send_but_keeps_the_mic_open_for_the_call() {
    use audio::params::Mix;

    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    assert!(mic_open(&rig), "the mic is open before the key is pressed");
    assert_eq!(rig.state.mic.reasons, [CaptureReason::Chat]);
    assert_eq!(mic_gain(&rig, Mix::Chat), (0.0, 0.0), "the send is silent, so is its meter");
    assert!(mic_gain(&rig, Mix::Stream).0 > 0.0, "only the push-to-talk mix is affected");

    rig.run(talk(&[MixId::Chat], &[]));
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0 && mic_gain(&rig, Mix::Chat).1 > 0.0);
    rig.run(Command::StopTalk);
    assert!(mic_gain(&rig, Mix::Chat).0 > 0.0, "held open for the release");
    rig.state.talk.clear_held();
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
    assert_eq!(mic_gain(&rig, Mix::Chat), (0.0, 0.0));
}

#[test]
fn a_stored_mute_does_not_open_the_mic_for_push_to_talk() {
    let mut rig = quiet_mic_rig(Duration::ZERO);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetPushToTalk { mix: MixId::Chat, enabled: true, channel: None });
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

fn system_gain(rig: &Rig, mix: audio::params::Mix) -> (f32, f32) {
    let params = &rig.runtime.shared().expect("engine").params;
    (params.target(1, mix), params.send_gains(1)[mix as usize])
}

#[test]
fn push_to_talk_on_another_channel_silences_only_that_send_and_a_talk_opens_it() {
    use audio::params::Mix;

    let mut rig = devices_rig();
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0);
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: Some("system".into()) });
    assert_eq!(system_gain(&rig, Mix::Stream), (0.0, 0.0));
    assert!(mic_gain(&rig, Mix::Stream).0 > 0.0, "the mic is not affected");
    assert_eq!(rig.runtime.shared().unwrap().params.ramps()[1], [720; 3], "the send ramps like the mic");

    rig.run(Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: None });
    assert_eq!(system_gain(&rig, Mix::Stream).0, 0.0, "a talk for the mic leaves it alone");
    rig.run(Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::Channel("system".into())) });
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0 && system_gain(&rig, Mix::Stream).1 > 0.0);
    rig.run(Command::StopTalk);
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0, "held open for the release");
    rig.state.talk.clear_held();
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: Some("system".into()) });
    assert_eq!(system_gain(&rig, Mix::Stream), (0.0, 0.0));
}

#[test]
fn a_push_to_talk_send_keeps_its_ramp_through_the_release_hold() {
    let mut rig = devices_rig();
    let ramps = |rig: &Rig| rig.runtime.shared().unwrap().params.ramps()[1];
    assert_eq!(ramps(&rig), [0; 3]);
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: Some("system".into()) });
    assert_eq!(ramps(&rig), [720; 3]);
    rig.run(Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::Channel("system".into())) });
    rig.run(Command::StopTalk);
    assert_eq!(ramps(&rig), [720; 3]);
    rig.state.talk.clear_held();
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Stream, muted: false });
    assert_eq!(ramps(&rig), [720; 3], "still push-to-talk, so still ramped");
}

#[test]
fn a_talk_for_all_push_to_talk_channels_opens_the_mic_and_every_channel_that_has_it() {
    use audio::params::Mix;

    let mut rig = devices_rig();
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: Some("system".into()) });
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: None });
    assert_eq!((system_gain(&rig, Mix::Stream).0, mic_gain(&rig, Mix::Stream).0), (0.0, 0.0));
    rig.run(Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::AllPushToTalk) });
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0 && mic_gain(&rig, Mix::Stream).0 > 0.0);
    rig.run(Command::Talk { open: vec![], close: vec![MixId::Personal], latched: false, target: Some(TalkTarget::AllPushToTalk) });
    assert_eq!(system_gain(&rig, Mix::Personal).0, 0.0);
    assert_eq!(mic_gain(&rig, Mix::Personal).0, 0.0);
    assert!(system_gain(&rig, Mix::Chat).0 == 0.0, "system is muted into chat by default");
}

#[test]
fn a_talk_for_all_push_to_talk_channels_leaves_muted_sends_without_it_alone() {
    use audio::params::Mix;

    let mut rig = devices_rig();
    rig.run(Command::SetPushToTalk { mix: MixId::Stream, enabled: true, channel: Some("system".into()) });
    rig.run(Command::SetMute { channel: "system".into(), mix: MixId::Personal, muted: true });
    rig.run(Command::Talk { open: vec![MixId::Personal, MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::AllPushToTalk) });
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0, "the push-to-talk send opens");
    assert_eq!(system_gain(&rig, Mix::Personal), (0.0, 0.0), "the muted send without it stays muted");
    assert!(mic_gain(&rig, Mix::Personal).0 > 0.0, "an unmuted send is not touched");
    rig.run(Command::Talk { open: vec![MixId::Personal], close: vec![], latched: false, target: Some(TalkTarget::Channel("system".into())) });
    assert!(system_gain(&rig, Mix::Personal).0 > 0.0, "a single channel still opens a muted send");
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

#[test]
fn a_channel_mute_silences_the_gains_through_a_talk_and_closes_the_source() {
    use audio::params::Mix;

    let mut rig = devices_rig();
    rig.run(Command::SetChannelMute { channel: "system".into(), muted: true });
    for mix in Mix::ALL {
        assert_eq!(system_gain(&rig, mix), (0.0, 0.0));
    }
    assert!(mic_gain(&rig, Mix::Stream).0 > 0.0, "other channels are not affected");
    rig.run(Command::Talk { open: vec![MixId::Stream], close: vec![], latched: false, target: Some(TalkTarget::Channel("system".into())) });
    assert_eq!(system_gain(&rig, Mix::Stream), (0.0, 0.0), "a talk does not open a muted channel");
    rig.run(Command::StopTalk);
    rig.state.talk.clear_held();
    rig.run(Command::SetChannelMute { channel: "system".into(), muted: false });
    assert!(system_gain(&rig, Mix::Stream).0 > 0.0, "off restores the sends");
    assert_eq!(system_gain(&rig, Mix::Chat), (0.0, 0.0), "the system chat send is still muted");
}

#[test]
fn a_muted_mic_channel_does_not_keep_the_mic_open_and_counts_as_silent_in_chat() {
    let mut rig = quiet_mic_rig(Duration::ZERO);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetChannelMute { channel: "mic".into(), muted: false });
    assert!(mic_open(&rig));
    rig.run(Command::SetChannelMute { channel: "mic".into(), muted: true });
    assert!(rig.state.mic.reasons.is_empty());
    assert!(!mic_open(&rig));
    assert!(rig.state.mic_silent_in(MixId::Chat));
    rig.run(Command::SetChannelMute { channel: "mic".into(), muted: false });
    assert!(mic_open(&rig));
}
