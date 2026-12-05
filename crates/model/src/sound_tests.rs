use std::fs;

use serde_json::{Value, json};

use crate::*;

fn sound(id: &str, name: &str) -> Sound {
    Sound {
        id: id.to_string(),
        name: name.to_string(),
        emoji: None,
        category: None,
        volume: 1.0,
        mode: SoundMode::Play,
        duration_ms: 1500,
        file: format!("{id}.wav"),
    }
}

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn state_with(ids: &[&str]) -> State {
    let mut state = State::new();
    for id in ids {
        state.add_sound(sound(id, id)).unwrap();
    }
    state
}

fn names(state: &State) -> Vec<&str> {
    state.sounds.iter().map(|s| s.id.as_str()).collect()
}

#[test]
fn sound_commands_parse_from_protocol_json() {
    for command in [
        json!({"type": "playSound", "sound": "a"}),
        json!({"type": "stopSound", "sound": "a"}),
        json!({"type": "stopAllSounds"}),
        json!({"type": "updateSound", "sound": "a"}),
        json!({"type": "updateSound", "sound": "a", "name": "Horn", "emoji": "\u{1F4EF}", "category": "Memes", "volume": 0.5, "mode": "toggle"}),
        json!({"type": "removeSound", "sound": "a"}),
        json!({"type": "moveSound", "sound": "a", "index": 0}),
    ] {
        serde_json::from_value::<Command>(command.clone()).unwrap_or_else(|e| panic!("{command}: {e}"));
    }
    assert!(serde_json::from_value::<Command>(json!({"type": "updateSound", "sound": "a", "mode": "loop"})).is_err());
}

#[test]
fn adding_a_sound_checks_and_cleans_it() {
    let mut state = State::new();
    let stored = state
        .add_sound(Sound { name: "  Airhorn ".into(), emoji: Some(" \u{1F4EF} ".into()), category: Some("  ".into()), ..sound("a1", "x") })
        .unwrap();
    assert_eq!((stored.name.as_str(), stored.emoji.as_deref(), stored.category), ("Airhorn", Some("\u{1F4EF}"), None));
    assert_eq!(state.add_sound(sound("a1", "again")), Err(CommandError::InvalidSound));
    assert_eq!(state.add_sound(Sound { file: "../a.wav".into(), ..sound("a2", "x") }), Err(CommandError::InvalidSound));
    assert_eq!(state.add_sound(Sound { duration_ms: 0, ..sound("a3", "x") }), Err(CommandError::InvalidSound));
    assert_eq!(state.add_sound(Sound { duration_ms: MAX_SOUND_MS + 1, ..sound("a4", "x") }), Err(CommandError::InvalidSound));
    assert_eq!(state.add_sound(Sound { volume: 1.5, ..sound("a5", "x") }), Err(CommandError::InvalidSound));
    assert_eq!(state.add_sound(Sound { emoji: Some("hi".into()), ..sound("a6", "x") }), Err(CommandError::InvalidEmoji));
    assert_eq!(state.add_sound(sound("a7", "  ")), Err(CommandError::InvalidName));
    assert_eq!(names(&state), ["a1"]);
}

#[test]
fn the_sound_limit_is_enforced() {
    let mut state = State::new();
    for i in 0..MAX_SOUNDS {
        state.add_sound(sound(&format!("{i:x}"), "s")).unwrap();
    }
    assert_eq!(state.add_sound(sound("ffff", "one more")), Err(CommandError::TooManySounds));
}

#[test]
fn update_sound_changes_only_what_is_given() {
    let mut state = state_with(&["a"]);
    run(&mut state, json!({"type": "updateSound", "sound": "a", "name": "Horn", "emoji": "\u{1F4EF}", "category": "Memes", "volume": 0.4, "mode": "restart"})).unwrap();
    let s = state.sound("a").unwrap();
    assert_eq!((s.name.as_str(), s.emoji.as_deref(), s.category.as_deref(), s.volume, s.mode), ("Horn", Some("\u{1F4EF}"), Some("Memes"), 0.4, SoundMode::Restart));
    run(&mut state, json!({"type": "updateSound", "sound": "a", "volume": 0.9})).unwrap();
    assert_eq!(state.sound("a").unwrap().name, "Horn");
    run(&mut state, json!({"type": "updateSound", "sound": "a", "emoji": "", "category": " "})).unwrap();
    let s = state.sound("a").unwrap();
    assert_eq!((s.emoji.clone(), s.category.clone(), s.volume), (None, None, 0.9));
}

#[test]
fn bad_updates_leave_the_state_untouched() {
    let mut state = state_with(&["a"]);
    let before = state.clone();
    for command in [
        json!({"type": "updateSound", "sound": "nope", "name": "x"}),
        json!({"type": "updateSound", "sound": "a", "name": "ok", "volume": 2.0}),
        json!({"type": "updateSound", "sound": "a", "name": "ok", "emoji": "abc"}),
        json!({"type": "updateSound", "sound": "a", "name": "ok", "category": "x".repeat(MAX_CATEGORY_CHARS + 1)}),
        json!({"type": "updateSound", "sound": "a", "name": " "}),
        json!({"type": "playSound", "sound": "nope"}),
        json!({"type": "stopSound", "sound": "nope"}),
        json!({"type": "removeSound", "sound": "nope"}),
        json!({"type": "moveSound", "sound": "a", "index": 1}),
        json!({"type": "moveSound", "sound": "nope", "index": 0}),
    ] {
        assert!(run(&mut state, command.clone()).is_err(), "{command}");
        assert_eq!(state, before, "{command}");
    }
}

#[test]
fn play_and_stop_commands_leave_the_state_alone() {
    let mut state = state_with(&["a"]);
    let before = state.clone();
    run(&mut state, json!({"type": "playSound", "sound": "a"})).unwrap();
    run(&mut state, json!({"type": "stopSound", "sound": "a"})).unwrap();
    run(&mut state, json!({"type": "stopAllSounds"})).unwrap();
    assert_eq!(state, before);
}

#[test]
fn sounds_move_and_remove() {
    let mut state = state_with(&["a", "b", "c"]);
    run(&mut state, json!({"type": "moveSound", "sound": "c", "index": 0})).unwrap();
    assert_eq!(names(&state), ["c", "a", "b"]);
    state.playing = vec!["a".into(), "b".into()];
    run(&mut state, json!({"type": "removeSound", "sound": "a"})).unwrap();
    assert_eq!(names(&state), ["c", "b"]);
    assert_eq!(state.playing, ["b"]);
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-sounds-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn sounds_survive_a_restart_but_not_the_playing_list() {
    let dir = temp_dir("roundtrip");
    let store = StateStore::new(&dir);
    let mut state = state_with(&["a", "b"]);
    run(&mut state, json!({"type": "updateSound", "sound": "b", "name": "Horn", "emoji": "\u{1F4EF}", "category": "Memes", "volume": 0.3, "mode": "toggle"})).unwrap();
    state.playing = vec!["a".into()];
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.sounds, state.sounds);
    assert!(loaded.state.playing.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_without_the_soundboard_gets_one_after_system() {
    let dir = temp_dir("migrate");
    fs::create_dir_all(&dir).unwrap();
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["version"] = json!(2);
    json["channels"].as_array_mut().unwrap().retain(|c| c["id"] != "soundboard");
    json.as_object_mut().unwrap().remove("sounds");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = StateStore::new(&dir).load();
    assert_eq!(loaded.source, LoadSource::Primary);
    let ids: Vec<&str> = loaded.state.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["mic", "system", "alerts", "soundboard"]);
    assert_eq!(loaded.state.channels[3].kind, ChannelKind::Soundboard);
    assert!(loaded.state.sounds.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn damaged_sounds_are_dropped_or_repaired_on_load() {
    let dir = temp_dir("repair");
    fs::create_dir_all(&dir).unwrap();
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&state_with(&["a", "b", "c", "d"])).unwrap()).unwrap();
    let sounds = json["sounds"].as_array_mut().unwrap();
    sounds[1]["file"] = json!("../etc/passwd");
    sounds[2]["id"] = json!("a");
    sounds[3]["emoji"] = json!("not an emoji");
    sounds[3]["volume"] = json!(7.0);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = StateStore::new(&dir).load().state;
    assert_eq!(names(&loaded), ["a", "d"]);
    assert_eq!((loaded.sounds[1].emoji.clone(), loaded.sounds[1].volume), (None, 1.0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_second_or_misnamed_soundboard_channel_is_refused() {
    let dir = temp_dir("duplicate");
    fs::create_dir_all(&dir).unwrap();
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let copy = json["channels"][3].clone();
    json["channels"].as_array_mut().unwrap().push(copy);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = StateStore::new(&dir).load();
    assert_eq!(loaded.source, LoadSource::Defaults);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_without_the_alerts_channel_gets_it_after_system_with_private_sends() {
    let dir = temp_dir("alerts-migrate");
    fs::create_dir_all(&dir).unwrap();
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["version"] = json!(5);
    json["channels"].as_array_mut().unwrap().retain(|c| c["id"] != "alerts");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = StateStore::new(&dir).load();
    assert_eq!(loaded.source, LoadSource::Primary);
    let ids: Vec<&str> = loaded.state.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["mic", "system", "alerts", "soundboard"]);
    let alerts = loaded.state.channel("alerts").unwrap();
    assert_eq!(alerts.kind, ChannelKind::Alerts);
    assert!(!alerts.sends.personal.muted && alerts.sends.chat.muted && alerts.sends.stream.muted);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_second_or_misnamed_alerts_channel_is_refused() {
    let dir = temp_dir("alerts-duplicate");
    fs::create_dir_all(&dir).unwrap();
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    let mut copy = json["channels"][2].clone();
    copy["id"] = json!("alerts2");
    json["channels"].as_array_mut().unwrap().push(copy);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(StateStore::new(&dir).load().source, LoadSource::Defaults);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_alerts_channel_is_fixed_but_its_color_can_change() {
    let mut state = State::new();
    assert_eq!(run(&mut state, json!({"type": "removeChannel", "channel": "alerts"})), Err(CommandError::NotAppChannel));
    assert_eq!(run(&mut state, json!({"type": "renameChannel", "channel": "alerts", "name": "Bells"})), Err(CommandError::FixedChannel));
}
