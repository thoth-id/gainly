use std::fs;

use serde_json::{Value, json};

use crate::*;

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-mic-gain-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_mic_gain_starts_at_zero() {
    assert_eq!(State::new().mic.gain_db, 0.0);
}

#[test]
fn set_mic_gain_changes_the_gain_inside_the_range() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 6.5})).unwrap();
    assert_eq!(state.mic.gain_db, 6.5);
    run(&mut state, json!({"type": "setMicGain", "db": 20.0})).unwrap();
    assert_eq!(state.mic.gain_db, 20.0);
    run(&mut state, json!({"type": "setMicGain", "db": 0.0})).unwrap();
    assert_eq!(state.mic.gain_db, 0.0);
}

#[test]
fn a_gain_out_of_range_changes_nothing() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 8.0})).unwrap();
    for db in [json!(20.5), json!(-0.5), json!(1e9)] {
        assert_eq!(run(&mut state, json!({"type": "setMicGain", "db": db})), Err(CommandError::OutOfRange("db")));
    }
    assert_eq!(state.mic.gain_db, 8.0);
}

#[test]
fn the_gain_is_stored() {
    let dir = temp_dir("stored");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 12.5})).unwrap();
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    assert_eq!(store.load().state.mic.gain_db, 12.5);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_8_file_gets_zero_gain_and_is_backed_up_on_the_next_save() {
    let dir = temp_dir("v8");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("micGainDb");
    object["version"] = json!(8);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.mic.gain_db, 0.0);

    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], 8);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stored_gain_out_of_range_is_clamped() {
    let dir = temp_dir("clamp");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    json["micGainDb"] = json!(90.0);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().state.mic.gain_db, 20.0);
    json["micGainDb"] = json!(-3.0);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().state.mic.gain_db, 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_gain_starts_on() {
    assert!(State::new().mic.gain_enabled);
}

#[test]
fn set_mic_gain_switches_the_gain_and_keeps_the_value() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 9.0})).unwrap();
    run(&mut state, json!({"type": "setMicGain", "enabled": false})).unwrap();
    assert_eq!((state.mic.gain_db, state.mic.gain_enabled), (9.0, false));
    assert_eq!(state.mic.effective_gain_db(), 0.0);
    run(&mut state, json!({"type": "setMicGain", "db": 4.0})).unwrap();
    assert!(!state.mic.gain_enabled, "a value alone keeps the switch");
    run(&mut state, json!({"type": "setMicGain", "db": 5.0, "enabled": true})).unwrap();
    assert_eq!((state.mic.gain_db, state.mic.gain_enabled), (5.0, true));
    assert_eq!(state.mic.effective_gain_db(), 5.0);
}

#[test]
fn a_bad_gain_leaves_the_switch_alone_too() {
    let mut state = State::new();
    assert_eq!(run(&mut state, json!({"type": "setMicGain", "db": 30.0, "enabled": false})), Err(CommandError::OutOfRange("db")));
    assert!(state.mic.gain_enabled);
}

#[test]
fn the_gain_switch_is_stored() {
    let dir = temp_dir("switch");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 7.0, "enabled": false})).unwrap();
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    let loaded = store.load().state;
    assert_eq!((loaded.mic.gain_db, loaded.mic.gain_enabled), (7.0, false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_9_file_gets_the_gain_on_and_is_backed_up_on_the_next_save() {
    let dir = temp_dir("v9");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("micGainEnabled");
    object["micGainDb"] = json!(6.0);
    object["version"] = json!(9);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!((loaded.state.mic.gain_db, loaded.state.mic.gain_enabled), (6.0, true));

    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], 9);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
    let _ = fs::remove_dir_all(&dir);
}
