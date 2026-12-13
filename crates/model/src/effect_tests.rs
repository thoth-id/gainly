use std::fs;

use serde_json::{Value, json};

use crate::*;

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-effects-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn chain<'a>(state: &'a State, channel: &str) -> &'a [Effect] {
    &state.channel(channel).expect("channel").effects
}

fn kinds(state: &State, channel: &str) -> Vec<EffectKind> {
    chain(state, channel).iter().map(|e| e.kind).collect()
}

fn ids(state: &State, channel: &str) -> Vec<String> {
    chain(state, channel).iter().map(|e| e.id.clone()).collect()
}

fn app_channel(state: &mut State, name: &str) -> String {
    run(state, json!({"type": "addChannel", "name": name})).unwrap();
    state.channels.last().unwrap().id.clone()
}

fn add(state: &mut State, channel: &str, kind: &str) -> String {
    run(state, json!({"type": "addEffect", "channel": channel, "kind": kind})).unwrap();
    chain(state, channel).last().unwrap().id.clone()
}

/// Adds effects the commands would refuse, as a file saved before one effect per kind can hold.
fn stuff(state: &mut State, channel: &str, kind: EffectKind, count: usize) {
    let chain = &mut state.channels.iter_mut().find(|c| c.id == channel).expect("channel").effects;
    for _ in 0..count {
        chain.push(Effect::fresh(kind));
    }
}

fn mic_noise(state: &State) -> &Effect {
    chain(state, "mic").iter().find(|e| e.kind == EffectKind::NoiseSuppression).expect("a noise suppression effect")
}

fn mic_gain(state: &State) -> &Effect {
    chain(state, "mic").iter().find(|e| e.kind == EffectKind::Gain).expect("a gain effect")
}

#[test]
fn a_fresh_state_has_the_mic_chain_with_noise_off_and_the_gain_at_zero() {
    let state = State::new();
    assert_eq!(kinds(&state, "mic"), [EffectKind::NoiseSuppression, EffectKind::Gain]);
    let noise = mic_noise(&state);
    assert!(!noise.enabled);
    assert_eq!(noise.params, EffectParams::NoiseSuppression { strength: DEFAULT_NOISE_STRENGTH });
    let gain = mic_gain(&state);
    assert!(gain.enabled);
    assert_eq!(gain.params, EffectParams::Gain { db: 0.0 });
    for channel in ["system", "alerts", "soundboard"] {
        assert!(chain(&state, channel).is_empty());
    }
}

#[test]
fn an_effect_has_the_wire_shape_of_the_protocol() {
    let state = State::new();
    assert_eq!(
        serde_json::to_value(mic_noise(&state)).unwrap(),
        json!({"id": "mic-noise-suppression", "kind": "noiseSuppression", "enabled": false, "params": {"strength": DEFAULT_NOISE_STRENGTH}})
    );
    assert_eq!(
        serde_json::to_value(mic_gain(&state)).unwrap(),
        json!({"id": "mic-gain", "kind": "gain", "enabled": true, "params": {"db": 0.0}})
    );
    let status = Effect { status: Some(EffectStatus { state: NoiseState::Active, latency_ms: 50, misses: 2 }), ..mic_noise(&state).clone() };
    assert_eq!(serde_json::to_value(status).unwrap()["status"], json!({"state": "active", "latencyMs": 50, "misses": 2}));
}

#[test]
fn add_effect_appends_or_inserts_with_default_params() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    let first = add(&mut state, &voice, "gain");
    run(&mut state, json!({"type": "addEffect", "channel": voice, "kind": "noiseSuppression", "index": 0})).unwrap();
    assert_eq!(kinds(&state, &voice), [EffectKind::NoiseSuppression, EffectKind::Gain]);
    assert_eq!(chain(&state, &voice)[1].id, first);
    let added = &chain(&state, &voice)[0];
    assert!(added.enabled);
    assert_eq!(added.params, EffectParams::NoiseSuppression { strength: DEFAULT_NOISE_STRENGTH });
    assert_ne!(added.id, first);
}

#[test]
fn add_effect_checks_the_channel_the_index_and_the_limits() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": "nope", "kind": "gain"})), Err(CommandError::UnknownChannel("nope".into())));
    assert_eq!(
        run(&mut state, json!({"type": "addEffect", "channel": voice, "kind": "gain", "index": 1})),
        Err(CommandError::OutOfRange("index"))
    );
    stuff(&mut state, &voice, EffectKind::Gain, 4);
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": voice, "kind": "noiseSuppression"})), Err(CommandError::TooManyEffects));
    assert_eq!(chain(&state, &voice).len(), 4);
}

#[test]
fn at_most_three_noise_suppression_effects_exist_across_channels() {
    let mut state = State::new();
    let (a, b, c) = (app_channel(&mut state, "A"), app_channel(&mut state, "B"), app_channel(&mut state, "C"));
    add(&mut state, &a, "noiseSuppression");
    add(&mut state, &b, "noiseSuppression");
    assert_eq!(state.noise_suppression_count(), 3);
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": c, "kind": "noiseSuppression"})), Err(CommandError::TooManyNoiseSuppression));
    let removed = ids(&state, &b)[0].clone();
    run(&mut state, json!({"type": "removeEffect", "effect": removed})).unwrap();
    add(&mut state, &c, "noiseSuppression");
    assert_eq!(state.noise_suppression_count(), 3);
}

#[test]
fn a_channel_holds_one_effect_of_each_kind() {
    let mut state = State::new();
    let before = state.clone();
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": "mic", "kind": "gain"})), Err(CommandError::EffectKindTaken));
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": "mic", "kind": "noiseSuppression", "index": 0})), Err(CommandError::EffectKindTaken));
    assert_eq!(state, before);
    let voice = app_channel(&mut state, "Voice");
    add(&mut state, &voice, "gain");
    assert_eq!(run(&mut state, json!({"type": "addEffect", "channel": voice, "kind": "gain"})), Err(CommandError::EffectKindTaken));
    add(&mut state, &voice, "noiseSuppression");
}

#[test]
fn move_effect_into_a_channel_with_that_kind_changes_nothing() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    add(&mut state, &voice, "gain");
    let before = state.clone();
    assert_eq!(
        run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": voice, "index": 0})),
        Err(CommandError::EffectKindTaken)
    );
    assert_eq!(state, before);
    run(&mut state, json!({"type": "moveEffect", "effect": "mic-noise-suppression", "channel": voice, "index": 0})).unwrap();
    run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": "mic", "index": 0})).unwrap();
}

#[test]
fn a_stored_chain_with_duplicates_loads_and_keeps_working() {
    let dir = temp_dir("duplicates");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    stuff(&mut state, "mic", EffectKind::Gain, 1);
    let ids_before = ids(&state, "mic");
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    let mut loaded = store.load().state;
    assert_eq!(ids(&loaded, "mic"), ids_before);
    assert_eq!(kinds(&loaded, "mic"), [EffectKind::NoiseSuppression, EffectKind::Gain, EffectKind::Gain]);
    let duplicate = ids(&loaded, "mic")[2].clone();
    run(&mut loaded, json!({"type": "moveEffect", "effect": duplicate, "index": 0})).unwrap();
    let first = ids(&loaded, "mic")[0].clone();
    run(&mut loaded, json!({"type": "removeEffect", "effect": first})).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn removing_a_channel_frees_its_noise_suppression() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    add(&mut state, &voice, "noiseSuppression");
    assert_eq!(state.noise_suppression_count(), 2);
    run(&mut state, json!({"type": "removeChannel", "channel": voice})).unwrap();
    assert_eq!(state.noise_suppression_count(), 1);
}

#[test]
fn remove_effect_drops_it_and_rejects_an_unknown_id() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-gain"})).unwrap();
    assert_eq!(kinds(&state, "mic"), [EffectKind::NoiseSuppression]);
    assert_eq!(run(&mut state, json!({"type": "removeEffect", "effect": "mic-gain"})), Err(CommandError::UnknownEffect("mic-gain".into())));
}

#[test]
fn move_effect_reorders_inside_a_chain() {
    let mut state = State::new();
    run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "index": 0})).unwrap();
    assert_eq!(kinds(&state, "mic"), [EffectKind::Gain, EffectKind::NoiseSuppression]);
    assert_eq!(
        run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "index": 2})),
        Err(CommandError::OutOfRange("index"))
    );
    assert_eq!(kinds(&state, "mic"), [EffectKind::Gain, EffectKind::NoiseSuppression]);
}

#[test]
fn move_effect_to_another_channel_keeps_the_id() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": voice, "index": 0})).unwrap();
    assert_eq!(ids(&state, &voice), ["mic-gain"]);
    assert_eq!(kinds(&state, "mic"), [EffectKind::NoiseSuppression]);
    assert_eq!(
        run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": voice, "index": 2})),
        Err(CommandError::OutOfRange("index"))
    );
    assert_eq!(run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": "nope", "index": 0})), Err(CommandError::UnknownChannel("nope".into())));
}

#[test]
fn move_effect_to_a_full_chain_changes_nothing() {
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    stuff(&mut state, &voice, EffectKind::NoiseSuppression, 4);
    let before = state.clone();
    assert_eq!(
        run(&mut state, json!({"type": "moveEffect", "effect": "mic-gain", "channel": voice, "index": 0})),
        Err(CommandError::TooManyEffects)
    );
    assert_eq!(state, before);
}

#[test]
fn set_effect_changes_only_the_fields_sent() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setEffect", "effect": "mic-gain", "params": {"db": 6.5}})).unwrap();
    assert_eq!((mic_gain(&state).enabled, mic_gain(&state).params), (true, EffectParams::Gain { db: 6.5 }));
    run(&mut state, json!({"type": "setEffect", "effect": "mic-gain", "enabled": false})).unwrap();
    assert_eq!((mic_gain(&state).enabled, mic_gain(&state).params), (false, EffectParams::Gain { db: 6.5 }));
    run(&mut state, json!({"type": "setEffect", "effect": "mic-noise-suppression", "enabled": true, "params": {"strength": 0.25}})).unwrap();
    assert_eq!((mic_noise(&state).enabled, mic_noise(&state).params), (true, EffectParams::NoiseSuppression { strength: 0.25 }));
}

#[test]
fn set_effect_rejects_values_out_of_range_and_params_of_another_kind() {
    let mut state = State::new();
    let before = state.clone();
    for db in [json!(20.5), json!(-0.5), json!(1e9)] {
        let command = json!({"type": "setEffect", "effect": "mic-gain", "enabled": false, "params": {"db": db}});
        assert_eq!(run(&mut state, command), Err(CommandError::OutOfRange("db")));
    }
    for strength in [json!(1.5), json!(-0.1)] {
        let command = json!({"type": "setEffect", "effect": "mic-noise-suppression", "enabled": true, "params": {"strength": strength}});
        assert_eq!(run(&mut state, command), Err(CommandError::OutOfRange("strength")));
    }
    assert_eq!(
        run(&mut state, json!({"type": "setEffect", "effect": "mic-gain", "enabled": false, "params": {"strength": 0.5}})),
        Err(CommandError::EffectKindMismatch)
    );
    assert_eq!(run(&mut state, json!({"type": "setEffect", "effect": "nope", "enabled": true})), Err(CommandError::UnknownEffect("nope".into())));
    assert_eq!(state, before);
}

#[test]
fn set_noise_suppression_acts_on_the_first_noise_effect_of_the_mic_chain() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true})).unwrap();
    assert!(mic_noise(&state).enabled);
    assert_eq!(mic_noise(&state).params, EffectParams::NoiseSuppression { strength: DEFAULT_NOISE_STRENGTH });
    run(&mut state, json!({"type": "setNoiseSuppression", "strength": 0.25})).unwrap();
    assert!(mic_noise(&state).enabled);
    assert_eq!(mic_noise(&state).params, EffectParams::NoiseSuppression { strength: 0.25 });
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": false, "strength": 1.0})).unwrap();
    assert!(!mic_noise(&state).enabled);
    assert_eq!(mic_noise(&state).params, EffectParams::NoiseSuppression { strength: 1.0 });
    assert_eq!(kinds(&state, "mic").len(), 2);
}

#[test]
fn set_noise_suppression_adds_the_effect_at_the_start_when_it_is_missing() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-noise-suppression"})).unwrap();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": false})).unwrap();
    assert_eq!(kinds(&state, "mic"), [EffectKind::Gain], "turning it off adds nothing");
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true, "strength": 0.4})).unwrap();
    assert_eq!(kinds(&state, "mic"), [EffectKind::NoiseSuppression, EffectKind::Gain]);
    assert!(mic_noise(&state).enabled);
    assert_eq!(mic_noise(&state).params, EffectParams::NoiseSuppression { strength: 0.4 });
}

#[test]
fn a_strength_out_of_range_changes_nothing() {
    let mut state = State::new();
    let before = state.clone();
    for strength in [json!(1.5), json!(-0.1)] {
        let command = json!({"type": "setNoiseSuppression", "enabled": true, "strength": strength});
        assert_eq!(run(&mut state, command), Err(CommandError::OutOfRange("strength")));
    }
    assert_eq!(state, before);
}

#[test]
fn set_mic_gain_changes_the_value_and_the_switch_separately() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMicGain", "db": 9.0})).unwrap();
    run(&mut state, json!({"type": "setMicGain", "enabled": false})).unwrap();
    assert_eq!((mic_gain(&state).enabled, mic_gain(&state).params), (false, EffectParams::Gain { db: 9.0 }));
    assert_eq!(mic_gain(&state).effective_gain_db(), 0.0);
    run(&mut state, json!({"type": "setMicGain", "db": 4.0})).unwrap();
    assert!(!mic_gain(&state).enabled, "a value alone keeps the switch");
    run(&mut state, json!({"type": "setMicGain", "db": 5.0, "enabled": true})).unwrap();
    assert_eq!(mic_gain(&state).effective_gain_db(), 5.0);
}

#[test]
fn a_bad_gain_leaves_the_switch_alone_too() {
    let mut state = State::new();
    for db in [json!(20.5), json!(-0.5), json!(1e9)] {
        assert_eq!(run(&mut state, json!({"type": "setMicGain", "db": db, "enabled": false})), Err(CommandError::OutOfRange("db")));
    }
    assert!(mic_gain(&state).enabled);
}

#[test]
fn set_mic_gain_adds_the_effect_at_the_end_when_it_is_missing() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-gain"})).unwrap();
    run(&mut state, json!({"type": "setMicGain", "db": 7.0})).unwrap();
    assert_eq!(kinds(&state, "mic"), [EffectKind::NoiseSuppression, EffectKind::Gain]);
    assert_eq!(mic_gain(&state).params, EffectParams::Gain { db: 7.0 });
}

#[test]
fn an_alias_that_cannot_add_reports_the_limit_and_changes_nothing() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-noise-suppression"})).unwrap();
    stuff(&mut state, "mic", EffectKind::Gain, 3);
    let before = state.clone();
    assert_eq!(run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true})), Err(CommandError::TooManyEffects));
    assert_eq!(state, before);

    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-noise-suppression"})).unwrap();
    for name in ["A", "B", "C"] {
        let channel = app_channel(&mut state, name);
        add(&mut state, &channel, "noiseSuppression");
    }
    let before = state.clone();
    assert_eq!(run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true})), Err(CommandError::TooManyNoiseSuppression));
    assert_eq!(state, before);
}

#[test]
fn the_chains_are_stored_without_the_runtime_status() {
    let dir = temp_dir("stored");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    let voice = app_channel(&mut state, "Voice");
    let extra = add(&mut state, &voice, "gain");
    run(&mut state, json!({"type": "setEffect", "effect": extra, "enabled": false, "params": {"db": 12.5}})).unwrap();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true, "strength": 0.4})).unwrap();
    let before = StateStore::snapshot(&state).unwrap();
    state.channels[0].effects[0].status = Some(EffectStatus { state: NoiseState::Active, latency_ms: 30, misses: 5 });
    assert_eq!(StateStore::snapshot(&state).unwrap(), before);

    store.save(&before).unwrap();
    let restored = store.load().state;
    assert_eq!(restored.channels, state.channels.iter().cloned().map(|mut c| {
        c.effects.iter_mut().for_each(|e| e.status = None);
        c
    }).collect::<Vec<_>>());
    assert_eq!(chain(&restored, &voice)[0].params, EffectParams::Gain { db: 12.5 });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_stored_file_drops_the_old_fields() {
    let json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object().unwrap();
    for key in ["noiseSuppressionEnabled", "noiseSuppressionStrength", "micGainDb", "micGainEnabled"] {
        assert!(!object.contains_key(key), "{key} is still stored");
    }
    assert_eq!(object["version"], STATE_VERSION);
}

fn old_file(version: u32, legacy: Value) -> Value {
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object["version"] = json!(version);
    for channel in object["channels"].as_array_mut().unwrap() {
        channel.as_object_mut().unwrap().remove("effects");
    }
    for (key, value) in legacy.as_object().unwrap() {
        object.insert(key.clone(), value.clone());
    }
    json
}

fn load_old(name: &str, json: &Value) -> (StateStore, std::path::PathBuf, LoadOutcome) {
    let dir = temp_dir(name);
    let store = StateStore::new(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = store.load();
    (store, dir, loaded)
}

fn assert_backed_up_on_the_next_save(store: &StateStore, dir: &std::path::Path, loaded: &LoadOutcome, version: u32) {
    assert_eq!(loaded.source, LoadSource::Primary);
    store.save(&StateStore::snapshot(&loaded.state).unwrap()).unwrap();
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["version"], version);
    let now: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(now["version"], STATE_VERSION);
}

#[test]
fn a_version_7_file_gets_the_default_mic_chain_and_is_backed_up_on_the_next_save() {
    let (store, dir, loaded) = load_old("v7", &old_file(7, json!({})));
    assert_eq!(chain(&loaded.state, "mic"), State::new().channel("mic").unwrap().effects);
    assert_backed_up_on_the_next_save(&store, &dir, &loaded, 7);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_8_file_keeps_its_noise_suppression_and_gets_the_gain_at_zero() {
    let legacy = json!({"noiseSuppressionEnabled": true, "noiseSuppressionStrength": 0.4});
    let (store, dir, loaded) = load_old("v8", &old_file(8, legacy));
    assert!(mic_noise(&loaded.state).enabled);
    assert_eq!(mic_noise(&loaded.state).params, EffectParams::NoiseSuppression { strength: 0.4 });
    assert_eq!((mic_gain(&loaded.state).enabled, mic_gain(&loaded.state).params), (true, EffectParams::Gain { db: 0.0 }));
    assert_backed_up_on_the_next_save(&store, &dir, &loaded, 8);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_9_file_gets_the_gain_on() {
    let legacy = json!({"noiseSuppressionEnabled": false, "noiseSuppressionStrength": 0.7, "micGainDb": 6.0});
    let (store, dir, loaded) = load_old("v9", &old_file(9, legacy));
    assert_eq!((mic_gain(&loaded.state).enabled, mic_gain(&loaded.state).params), (true, EffectParams::Gain { db: 6.0 }));
    assert!(!mic_noise(&loaded.state).enabled);
    assert_backed_up_on_the_next_save(&store, &dir, &loaded, 9);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_10_file_becomes_the_mic_chain_from_its_stored_values() {
    let legacy = json!({"noiseSuppressionEnabled": true, "noiseSuppressionStrength": 0.25, "micGainDb": 12.5, "micGainEnabled": false});
    let (store, dir, loaded) = load_old("v10", &old_file(10, legacy));
    let state = &loaded.state;
    assert_eq!(kinds(state, "mic"), [EffectKind::NoiseSuppression, EffectKind::Gain]);
    assert_eq!((mic_noise(state).enabled, mic_noise(state).params), (true, EffectParams::NoiseSuppression { strength: 0.25 }));
    assert_eq!((mic_gain(state).enabled, mic_gain(state).params), (false, EffectParams::Gain { db: 12.5 }));
    for channel in ["system", "alerts", "soundboard"] {
        assert!(chain(state, channel).is_empty());
    }
    assert_backed_up_on_the_next_save(&store, &dir, &loaded, 10);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stored_values_out_of_range_are_clamped_when_migrating() {
    let legacy = json!({"noiseSuppressionStrength": 4.0, "micGainDb": 90.0});
    let (_, dir, loaded) = load_old("clamp-old", &old_file(10, legacy));
    assert_eq!(mic_noise(&loaded.state).params, EffectParams::NoiseSuppression { strength: 1.0 });
    assert_eq!(mic_gain(&loaded.state).params, EffectParams::Gain { db: 20.0 });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_stored_chain_is_cleaned_on_load() {
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let noise = |id: &str| json!({"id": id, "kind": "noiseSuppression", "enabled": true, "params": {"strength": 3.0}});
    json["channels"][0]["effects"] = json!([
        noise("a"),
        {"id": "a", "kind": "gain", "enabled": true, "params": {"db": 1.0}},
        {"id": "b", "kind": "gain", "enabled": true, "params": {"strength": 0.5}},
        {"id": "c", "kind": "gain", "enabled": true, "params": {"db": -4.0}},
        noise("d"),
        noise("e"),
        noise("f"),
    ]);
    json["channels"][1]["effects"] = json!([noise("g")]);
    let (_, dir, loaded) = load_old("clean", &json);
    let state = &loaded.state;
    assert_eq!(ids(state, "mic"), ["a", "c", "d", "e"]);
    assert_eq!(chain(state, "mic")[0].params, EffectParams::NoiseSuppression { strength: 1.0 });
    assert_eq!(chain(state, "mic")[1].params, EffectParams::Gain { db: 0.0 });
    assert_eq!(state.noise_suppression_count(), 3);
    assert!(chain(state, "system").is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_alias_without_enabled_adds_the_effect_switched_off() {
    let mut state = State::new();
    run(&mut state, json!({"type": "removeEffect", "effect": "mic-noise-suppression"})).unwrap();
    run(&mut state, json!({"type": "setNoiseSuppression", "strength": 0.3})).unwrap();
    assert!(!mic_noise(&state).enabled);
    assert_eq!(mic_noise(&state).params, EffectParams::NoiseSuppression { strength: 0.3 });

    run(&mut state, json!({"type": "removeEffect", "effect": "mic-gain"})).unwrap();
    run(&mut state, json!({"type": "setMicGain", "db": 6.0})).unwrap();
    assert!(!mic_gain(&state).enabled);
    assert_eq!(mic_gain(&state).params, EffectParams::Gain { db: 6.0 });
    run(&mut state, json!({"type": "setMicGain", "enabled": true})).unwrap();
    assert!(mic_gain(&state).enabled);
}

#[test]
fn the_aliases_change_nothing_without_a_mic_channel() {
    let mut state = State::new();
    state.channels.retain(|c| c.kind != ChannelKind::Mic);
    let before = state.clone();
    run(&mut state, json!({"type": "setNoiseSuppression", "enabled": true, "strength": 0.4})).unwrap();
    run(&mut state, json!({"type": "setMicGain", "db": 6.0, "enabled": true})).unwrap();
    assert_eq!(state, before);
}
