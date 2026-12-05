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
    state.talk.held.clear();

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
    assert_eq!(state.talk.push_to_talk, [MixId::Chat]);
    run(&mut state, json!({"type": "setPushToTalk", "mix": "chat", "enabled": false})).unwrap();
    assert!(state.talk.push_to_talk.is_empty());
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
    assert_eq!(restored.talk.push_to_talk, [MixId::Chat]);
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
    assert!(loaded.state.talk.push_to_talk.is_empty());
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
