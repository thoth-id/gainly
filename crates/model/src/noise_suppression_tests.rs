use std::fs;

use serde_json::{Value, json};

use crate::*;

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-noise-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn noise_suppression_starts_off_at_the_default_strength() {
    let state = State::new();
    assert!(!state.noise_suppression.enabled);
    assert_eq!(state.noise_suppression.strength, DEFAULT_NOISE_STRENGTH);
    assert_eq!(state.noise_suppression.state, NoiseState::Off);
}

#[test]
fn set_noise_suppression_changes_only_the_fields_sent() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true})).unwrap();
    assert!(state.noise_suppression.enabled);
    assert_eq!(state.noise_suppression.strength, DEFAULT_NOISE_STRENGTH);
    run(&mut state, json!({"type": "setNoiseSuppression", "strength": 0.25})).unwrap();
    assert!(state.noise_suppression.enabled);
    assert_eq!(state.noise_suppression.strength, 0.25);
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": false, "strength": 1.0})).unwrap();
    assert!(!state.noise_suppression.enabled);
    assert_eq!(state.noise_suppression.strength, 1.0);
}

#[test]
fn a_strength_out_of_range_changes_nothing() {
    let mut state = State::new();
    for strength in [json!(1.5), json!(-0.1)] {
        let command = json!({"type": "setNoiseSuppression", "enabled": true, "strength": strength});
        assert_eq!(run(&mut state, command), Err(CommandError::OutOfRange("strength")));
    }
    assert!(!state.noise_suppression.enabled);
    assert_eq!(state.noise_suppression.strength, DEFAULT_NOISE_STRENGTH);
}

#[test]
fn only_the_settings_are_stored() {
    let dir = temp_dir("stored");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true, "strength": 0.4})).unwrap();
    let before = StateStore::snapshot(&state).unwrap();
    state.noise_suppression.state = NoiseState::Active;
    state.noise_suppression.latency_ms = 30;
    state.noise_suppression.misses = 5;
    assert_eq!(StateStore::snapshot(&state).unwrap(), before);

    store.save(&before).unwrap();
    let restored = store.load().state.noise_suppression;
    assert_eq!(restored, NoiseSuppression { enabled: true, strength: 0.4, ..NoiseSuppression::default() });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_7_file_gets_noise_suppression_off_and_is_backed_up_on_the_next_save() {
    let dir = temp_dir("v7");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("noiseSuppressionEnabled");
    object.remove("noiseSuppressionStrength");
    object["version"] = json!(7);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.noise_suppression, NoiseSuppression::default());

    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], 7);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stored_strength_out_of_range_is_clamped() {
    let dir = temp_dir("clamp");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["noiseSuppressionStrength"] = json!(4.0);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().state.noise_suppression.strength, 1.0);
    let _ = fs::remove_dir_all(&dir);
}
