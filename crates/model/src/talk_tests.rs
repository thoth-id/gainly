use std::fs;

use serde_json::{Value, json};

use crate::*;

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn talk(open: &[&str], close: &[&str]) -> Value {
    json!({"type": "talk", "open": open, "close": close})
}

#[test]
fn talk_replaces_the_one_in_progress_and_stop_clears_it() {
    let mut state = State::new();
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": ["stream"], "latched": true})).unwrap();
    let active = state.talk.active.clone().unwrap();
    assert_eq!((active.open, active.close, active.latched), (vec![MixId::Chat], vec![MixId::Stream], true));
    run(&mut state, talk(&["stream"], &[])).unwrap();
    assert_eq!(state.talk.active.as_ref().unwrap().open, [MixId::Stream]);
    assert!(!state.talk.active.as_ref().unwrap().latched);
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert!(state.talk.active.is_none());
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
}

#[test]
fn stop_keeps_the_open_mixes_held_and_a_new_talk_cancels_the_hold() {
    let mut state = State::new();
    run(&mut state, talk(&["chat"], &["stream"])).unwrap();
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert!(state.talk.opens(MixId::Chat));
    assert!(!state.talk.opens(MixId::Stream) && !state.talk.closes(MixId::Stream));
    run(&mut state, talk(&[], &["chat"])).unwrap();
    assert!(state.talk.held.is_empty());
    assert!(state.talk.closes(MixId::Chat) && !state.talk.opens(MixId::Chat));
}

#[test]
fn the_mic_send_follows_the_order_of_the_adr() {
    let mut state = State::new();
    let silent = |state: &State| MixId::ALL.map(|mix| state.mic_silent_in(mix));
    assert_eq!(silent(&state), [false; 3]);

    run(&mut state, json!({"type": "setMute", "channel": "mic", "mix": "chat", "muted": true})).unwrap();
    assert_eq!(silent(&state), [false, true, false]);
    run(&mut state, talk(&["chat"], &[])).unwrap();
    assert_eq!(silent(&state), [false; 3], "an open plays even when muted");
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    run(&mut state, talk(&[], &[])).unwrap();
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    state.talk.clear_held();

    run(&mut state, json!({"type": "setPushToTalk", "mix": "stream", "enabled": true})).unwrap();
    assert_eq!(silent(&state), [false, true, true]);
    run(&mut state, talk(&["stream"], &["chat"])).unwrap();
    assert_eq!(silent(&state), [false, true, false]);

    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    assert!(state.talk.active.is_none() && state.talk.held.is_empty(), "Privacy ends the talk at once");
    assert_eq!(silent(&state), [true; 3]);
    run(&mut state, talk(&["chat", "stream"], &[])).unwrap();
    assert_eq!(silent(&state), [true; 3], "Privacy wins over an open");
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(silent(&state), [false; 3]);
}

#[test]
fn a_close_wins_over_an_open_of_the_same_mix() {
    let mut state = State::new();
    run(&mut state, talk(&["chat"], &["chat"])).unwrap();
    assert!(state.mic_silent_in(MixId::Chat));
}

#[test]
fn push_to_talk_toggles_without_duplicates() {
    let mut state = State::new();
    for _ in 0..2 {
        run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true})).unwrap();
    }
    let ptt = |state: &State, id: &str| MixId::ALL.map(|mix| state.channel(id).unwrap().sends.get(mix).push_to_talk);
    assert_eq!(ptt(&state, "mic"), [false, true, false]);
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": false})).unwrap();
    assert_eq!(ptt(&state, "mic"), [false; 3]);
}

#[test]
fn push_to_talk_names_a_channel_and_defaults_to_the_mic() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "stream", "enabled": true, "channel": "system"})).unwrap();
    assert!(state.channel("system").unwrap().sends.stream.push_to_talk);
    assert!(!state.channel("mic").unwrap().sends.stream.push_to_talk);
    let error = run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true, "channel": "missing"}));
    assert_eq!(error, Err(CommandError::UnknownChannel("missing".into())));
}

#[test]
fn a_removed_channel_takes_its_push_to_talk_with_it() {
    let mut state = State::new();
    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    let id = state.channels.last().unwrap().id.clone();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true, "channel": id})).unwrap();
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": [], "target": {"channel": id}})).unwrap();
    run(&mut state, json!({"type": "removeChannel", "channel": id})).unwrap();
    assert!(state.channels.iter().all(|c| !c.sends.has_push_to_talk()));
    assert!(state.talk.active.is_none() && state.talk.target().is_none(), "the talk ends with its channel");

    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    let id = state.channels.last().unwrap().id.clone();
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": [], "target": {"channel": id}})).unwrap();
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert!(state.talk.target().is_some());
    run(&mut state, json!({"type": "removeChannel", "channel": id})).unwrap();
    assert!(state.talk.held.is_empty() && state.talk.target().is_none(), "the release hold ends too");

    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    let id = state.channels.last().unwrap().id.clone();
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": [], "target": "allPushToTalk"})).unwrap();
    run(&mut state, json!({"type": "removeChannel", "channel": id})).unwrap();
    assert!(state.talk.active.is_some(), "a talk for other channels goes on");
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": []})).unwrap();
    run(&mut state, json!({"type": "removeChannel", "channel": "missing"})).unwrap_err();
    assert!(state.talk.active.is_some());
}

#[test]
fn a_talk_without_a_target_is_the_mic_and_an_unknown_channel_is_refused() {
    let mut state = State::new();
    run(&mut state, talk(&["chat"], &[])).unwrap();
    assert_eq!(state.talk.active.as_ref().unwrap().target, TalkTarget::mic());
    let error = run(&mut state, json!({"type": "talk", "open": [], "close": [], "target": {"channel": "missing"}}));
    assert_eq!(error, Err(CommandError::UnknownChannel("missing".into())));
    run(&mut state, json!({"type": "talk", "open": [], "close": [], "target": "allPushToTalk"})).unwrap();
    assert_eq!(state.talk.active.as_ref().unwrap().target, TalkTarget::AllPushToTalk);
}

#[test]
fn a_non_mic_channel_follows_the_order_of_the_adr() {
    let mut state = State::new();
    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    let id = state.channels.last().unwrap().id.clone();
    let silent = |state: &State| MixId::ALL.map(|mix| state.send_silent(state.channel(&id).unwrap(), mix));
    assert_eq!(silent(&state), [false; 3]);

    run(&mut state, json!({"type": "setMute", "channel": id, "mix": "chat", "muted": true})).unwrap();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "stream", "enabled": true, "channel": id})).unwrap();
    assert_eq!(silent(&state), [false, true, true]);

    run(&mut state, talk(&["chat", "stream"], &[])).unwrap();
    assert_eq!(silent(&state), [false, true, true], "a talk for the Mic leaves the channel alone");
    run(&mut state, json!({"type": "talk", "open": ["chat", "stream"], "close": ["personal"], "target": {"channel": id}})).unwrap();
    assert_eq!(silent(&state), [true, false, false], "close silences, open plays muted and push-to-talk sends");
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert_eq!(silent(&state), [false; 3], "the release hold keeps the open mixes");
    state.talk.clear_held();
    assert_eq!(silent(&state), [false, true, true]);

    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    assert_eq!(silent(&state), [false, true, true], "Privacy is Mic only");
    assert_eq!(MixId::ALL.map(|mix| state.mic_silent_in(mix)), [true; 3]);
}

#[test]
fn all_push_to_talk_reaches_the_mic_and_the_channels_with_push_to_talk() {
    let mut state = State::new();
    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    run(&mut state, json!({"type": "addChannel", "name": "Game"})).unwrap();
    let (music, game) = (state.channels[state.channels.len() - 2].id.clone(), state.channels.last().unwrap().id.clone());
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true, "channel": music})).unwrap();
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": [], "target": "allPushToTalk"})).unwrap();
    let reached = |state: &State, id: &str| state.talk_reaches(state.channel(id).unwrap());
    assert!(reached(&state, "mic") && reached(&state, &music));
    assert!(!reached(&state, &game) && !reached(&state, "system"));
    run(&mut state, json!({"type": "setPushToTalk", "mix": "stream", "enabled": true, "channel": game})).unwrap();
    assert!(reached(&state, &game), "a channel that gets push-to-talk joins the talk");
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert!(reached(&state, &music), "the release hold keeps the target");
    state.talk.clear_held();
    assert!(!reached(&state, &music));
}

#[test]
fn privacy_switches_the_scene_and_restores_it() {
    let mut state = State::new();
    assert_eq!(state.privacy.scene_id.as_deref(), Some("brb"));
    assert_eq!(state.video.active_scene_id, "cam");
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    assert!(state.privacy.enabled);
    assert_eq!(state.video.active_scene_id, "brb");
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert!(!state.privacy.enabled);
    assert_eq!(state.video.active_scene_id, "cam");
}

#[test]
fn privacy_without_a_scene_keeps_the_scene() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setPrivacyScene", "sceneId": null})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    assert_eq!(state.video.active_scene_id, "cam");
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(state.video.active_scene_id, "cam");
}

#[test]
fn a_scene_chosen_during_privacy_stays_when_it_ends_and_is_stored() {
    let mut state = State::new();
    let before = StateStore::snapshot(&state).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    assert_eq!(StateStore::snapshot(&state).unwrap(), before, "the remembered scene is stored");
    run(&mut state, json!({"type": "setActiveScene", "scene": "screen-cam"})).unwrap();
    let stored: Value = serde_json::from_str(&StateStore::snapshot(&state).unwrap()).unwrap();
    assert_eq!(stored["video"]["activeSceneId"], "screen-cam");
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(state.video.active_scene_id, "screen-cam");
}

#[test]
fn a_removed_remembered_scene_is_replaced_by_the_one_that_takes_its_place() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "removeScene", "scene": "cam"})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(state.video.active_scene_id, "screen-cam");

    let mut state = State::new();
    run(&mut state, json!({"type": "removeScene", "scene": "screen-cam"})).unwrap();
    run(&mut state, json!({"type": "setActiveScene", "scene": "brb"})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "removeScene", "scene": "brb"})).unwrap();
    assert_eq!(state.privacy.scene_id, None);
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(state.video.active_scene_id, "cam", "never stuck on the scene that was removed");
}

/// The next scene is the privacy scene itself: nothing to go back to, so the scene stays.
#[test]
fn a_remembered_scene_replaced_by_the_privacy_scene_leaves_the_scene_alone() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeScene", "scene": "screen-cam"})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "removeScene", "scene": "cam"})).unwrap();
    assert_eq!(state.privacy.restore_scene, None);
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    assert_eq!(state.video.active_scene_id, "brb");
}

#[test]
fn privacy_scene_must_exist_and_goes_away_with_its_scene() {
    let mut state = State::new();
    assert_eq!(
        run(&mut state, json!({"type": "setPrivacyScene", "sceneId": "nope"})),
        Err(CommandError::UnknownScene("nope".into()))
    );
    assert_eq!(state.privacy.scene_id.as_deref(), Some("brb"));
    run(&mut state, json!({"type": "removeScene", "scene": "brb"})).unwrap();
    assert_eq!(state.privacy.scene_id, None);
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-talk-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn only_push_to_talk_and_the_privacy_scene_are_stored() {
    let dir = temp_dir("stored");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "setPrivacyScene", "sceneId": "screen-cam"})).unwrap();
    let before = StateStore::snapshot(&state).unwrap();
    run(&mut state, talk(&["chat"], &["stream"])).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    state.talk.muted_speech = true;
    assert_eq!(state.video.active_scene_id, "screen-cam");
    assert_eq!(StateStore::snapshot(&state).unwrap(), before);

    store.save(&before).unwrap();
    let restored = store.load().state;
    assert!(restored.channel("mic").unwrap().sends.chat.push_to_talk);
    assert_eq!(restored.privacy.scene_id.as_deref(), Some("screen-cam"));
    assert!(!restored.privacy.enabled && restored.talk.active.is_none() && !restored.talk.muted_speech);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_6_file_gets_the_defaults_and_is_backed_up_on_the_next_save() {
    let dir = temp_dir("v6");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("pushToTalk");
    object.remove("privacySceneId");
    object["version"] = json!(6);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(loaded.state.channels.iter().all(|c| !c.sends.has_push_to_talk()));
    assert_eq!(loaded.state.privacy.scene_id.as_deref(), Some("brb"));

    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], 6);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stored_privacy_scene_that_is_gone_loads_as_none() {
    let dir = temp_dir("gone");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["privacySceneId"] = json!("missing");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().state.privacy.scene_id, None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_11_file_moves_push_to_talk_to_the_mic_sends() {
    let dir = temp_dir("v11");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object["version"] = json!(11);
    object.insert("pushToTalk".into(), json!(["chat", "stream"]));
    for channel in object["channels"].as_array_mut().unwrap() {
        for send in channel["sends"].as_object_mut().unwrap().values_mut() {
            send.as_object_mut().unwrap().remove("pushToTalk");
        }
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    let mic = loaded.state.channel("mic").unwrap();
    assert_eq!(MixId::ALL.map(|mix| mic.sends.get(mix).push_to_talk), [false, true, true]);
    assert!(loaded.state.channels.iter().filter(|c| c.id != "mic").all(|c| !c.sends.has_push_to_talk()));

    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], 11);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
    assert!(now.get("pushToTalk").is_none(), "the old field is dropped");
    assert_eq!(now["channels"][0]["sends"]["chat"]["pushToTalk"], true);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn all_push_to_talk_opens_only_push_to_talk_sends_and_closes_every_reached_send() {
    let mut state = State::new();
    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    let music = state.channels.last().unwrap().id.clone();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "stream", "enabled": true, "channel": music})).unwrap();
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "setMute", "channel": music, "mix": "chat", "muted": true})).unwrap();
    run(&mut state, json!({"type": "setMute", "channel": music, "mix": "stream", "muted": true})).unwrap();
    run(&mut state, json!({"type": "setMute", "channel": "mic", "mix": "stream", "muted": true})).unwrap();
    let silent = |state: &State, id: &str| MixId::ALL.map(|mix| state.send_silent(state.channel(id).unwrap(), mix));

    run(&mut state, json!({"type": "talk", "open": ["chat", "stream"], "close": [], "target": "allPushToTalk"})).unwrap();
    assert_eq!(silent(&state, &music), [false, true, false], "chat is muted without push-to-talk, stream opens");
    assert_eq!(silent(&state, "mic"), [false, false, true], "the Mic follows the same rule: chat opens, a muted stream stays");
    run(&mut state, json!({"type": "stopTalk"})).unwrap();
    assert_eq!(silent(&state, &music), [false, true, false], "the release hold keeps the rule");
    state.talk.clear_held();
    assert_eq!(silent(&state, &music), [false, true, true]);

    run(&mut state, json!({"type": "talk", "open": [], "close": ["personal", "stream"], "target": "allPushToTalk"})).unwrap();
    assert_eq!(silent(&state, &music), [true, true, true]);
    assert_eq!(silent(&state, "mic"), [true, true, true], "close silences every reached channel");

    run(&mut state, json!({"type": "talk", "open": ["stream"], "close": [], "target": {"channel": music}})).unwrap();
    assert_eq!(silent(&state, &music)[2], false, "a single channel opens a muted send as before");
    run(&mut state, json!({"type": "talk", "open": ["stream"], "close": []})).unwrap();
    assert_eq!(silent(&state, "mic")[2], false, "so does a talk for the Mic");
}

#[test]
fn a_channel_mute_silences_every_send_and_wins_over_a_talk_open() {
    let mut state = State::new();
    let silent = |state: &State, id: &str| MixId::ALL.map(|mix| state.send_silent(state.channel(id).unwrap(), mix));
    run(&mut state, json!({"type": "setMute", "channel": "mic", "mix": "chat", "muted": true})).unwrap();
    let sends = state.channel("mic").unwrap().sends;
    run(&mut state, json!({"type": "setChannelMute", "channel": "mic", "muted": true})).unwrap();
    assert_eq!(silent(&state, "mic"), [true; 3]);
    assert_eq!(state.channel("mic").unwrap().sends, sends, "the send mutes are untouched");

    run(&mut state, talk(&["chat", "stream"], &[])).unwrap();
    assert_eq!(silent(&state, "mic"), [true; 3], "a muted channel stays silent during a talk");
    run(&mut state, json!({"type": "talk", "open": ["chat"], "close": [], "target": "allPushToTalk"})).unwrap();
    assert_eq!(silent(&state, "mic"), [true; 3]);
    assert!(state.mic_silent_in(MixId::Chat), "the muted-speech check counts it as silent");

    run(&mut state, json!({"type": "setPrivacy", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "setPrivacy", "enabled": false})).unwrap();
    run(&mut state, json!({"type": "setChannelMute", "channel": "mic", "muted": false})).unwrap();
    assert_eq!(state.channel("mic").unwrap().sends, sends);
    assert_eq!(silent(&state, "mic"), [false, true, false], "off restores exactly the send mutes: chat stays muted");
}

#[test]
fn a_channel_mute_checks_the_channel_and_applies_to_any_channel() {
    let mut state = State::new();
    assert_eq!(run(&mut state, json!({"type": "setChannelMute", "channel": "nope", "muted": true})), Err(CommandError::UnknownChannel("nope".into())));
    run(&mut state, json!({"type": "setChannelMute", "channel": "system", "muted": true})).unwrap();
    assert!(MixId::ALL.iter().all(|mix| state.send_silent(state.channel("system").unwrap(), *mix)));
    assert!(!state.send_silent(state.channel("alerts").unwrap(), MixId::Personal), "other channels are not affected");
}

#[test]
fn a_channel_mute_is_stored_without_a_version_bump() {
    let dir = temp_dir("channel-mute");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setChannelMute", "channel": "mic", "muted": true})).unwrap();
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    assert!(store.load().state.channel("mic").unwrap().muted);

    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    for channel in json["channels"].as_array_mut().unwrap() {
        channel.as_object_mut().unwrap().remove("muted");
    }
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert!(store.load().state.channels.iter().all(|c| !c.muted), "a file without the field loads unmuted");
    let _ = fs::remove_dir_all(&dir);
}
