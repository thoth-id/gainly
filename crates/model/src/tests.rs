use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::*;

fn state_with_devices() -> State {
    let mut state = State::new();
    let device = |uid: &str| Device {
        uid: uid.to_string(),
        name: format!("Device {uid}"),
        transport: "builtin".to_string(),
        is_virtual: false,
        present: true,
    };
    state.sync_devices(DeviceRole::Mic, vec![device("mic-1")]);
    state.sync_devices(DeviceRole::PersonalOutput, vec![device("out-1")]);
    state
}

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn volume(state: &State, channel: &str, mix: MixId) -> f32 {
    state.channel(channel).expect("channel").sends.get(mix).volume
}

#[test]
fn defaults_mute_system_into_chat_and_alerts_into_chat_and_stream() {
    let state = State::new();
    assert_eq!(state.channels.len(), 4);
    assert_eq!(state.channels[0].id, "mic");
    assert_eq!(state.channels[1].id, "system");
    assert_eq!(state.channels[2].id, "alerts");
    assert_eq!(state.channels[2].kind, ChannelKind::Alerts);
    assert_eq!(state.channels[3].id, "soundboard");
    assert_eq!(state.channels[3].kind, ChannelKind::Soundboard);
    for channel in &state.channels {
        for mix in MixId::ALL {
            let send = channel.sends.get(mix);
            assert_eq!(send.volume, 1.0);
            let expected_mute = (channel.id == "system" && mix == MixId::Chat) || (channel.id == "alerts" && mix != MixId::Personal);
            assert_eq!(send.muted, expected_mute, "{} -> {mix:?}", channel.id);
        }
    }
    let ids: Vec<MixId> = state.mixes.iter().map(|m| m.id).collect();
    assert_eq!(ids, [MixId::Personal, MixId::Chat, MixId::Stream]);
    assert_eq!(state.mix(MixId::Chat).destination, branding::MIC_NAME);
    assert_eq!(state.mix(MixId::Stream).destination, branding::STREAM_NAME);
    assert_eq!(state.revision, 0);
}

#[test]
fn default_state_json_matches_protocol_shape() {
    let value = serde_json::to_value(State::new()).unwrap();
    let keys = |v: &Value| {
        let mut keys: Vec<String> = v.as_object().expect("object").keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(
        keys(&value),
        ["channels", "devices", "dialMix", "discord", "engine", "hardwareTarget", "hardwareVolume", "listen", "mediaPause", "mic", "mixes", "nowPlaying", "overrides", "playing", "privacy", "product", "revision", "runningApps", "selection", "sounds", "talk", "video"]
    );
    assert_eq!(keys(&value["engine"]), ["driverInstalled", "message", "running", "sampleRate", "xruns"]);
    assert_eq!(keys(&value["devices"]), ["icons", "info", "inputs", "outputs", "own"]);
    assert_eq!(keys(&value["selection"]), ["micUid", "personalOutputUid"]);
    assert_eq!(value["mic"], json!({"enabled": true, "active": false, "reasons": []}));
    assert!(value["selection"]["micUid"].is_null());
    assert!(value["engine"]["message"].is_null());
    assert_eq!(value["talk"], json!({"active": null, "mutedSpeech": false}));
    assert_eq!(value["privacy"], json!({"enabled": false, "sceneId": "brb"}));
    assert_eq!(value["dialMix"], "personal");
    assert_eq!(value["listen"], "personal");
    assert_eq!(value["hardwareVolume"], "headphones");
    assert!(value["hardwareTarget"].is_null());
    assert_eq!(keys(&value["channels"][0]), ["appearance", "capture", "effects", "id", "kind", "muted", "name", "sends"]);
    assert_eq!(value["channels"][0]["capture"], json!({"active": false, "reasons": []}));
    assert_eq!(value["channels"][0]["kind"], "mic");
    assert_eq!(keys(&value["channels"][0]["sends"]), ["chat", "personal", "stream"]);
    assert_eq!(keys(&value["channels"][0]["sends"]["chat"]), ["muted", "pushToTalk", "volume"]);
    assert_eq!(keys(&value["mixes"][0]), ["appearance", "destination", "hidden", "id", "muted", "name", "volume"]);
    assert_eq!(value["channels"][0]["appearance"], json!({"icon": null, "color": null}));
    assert_eq!(value["mixes"][1]["id"], "chat");
    let names: Vec<&str> = value["mixes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Personal", "Chat", "Stream"]);
    assert_eq!(value["mixes"][0]["hidden"], false);
}

#[test]
fn nested_types_json_shape() {
    let device = Device { uid: "u".into(), name: "n".into(), transport: "usb".into(), is_virtual: true, present: false };
    assert_eq!(
        serde_json::to_value(&device).unwrap(),
        json!({"uid": "u", "name": "n", "transport": "usb", "isVirtual": true, "present": false})
    );
    let app = AppOverride { bundle_id: "b".into(), app_name: "A".into(), channel_id: "c".into(), active: true };
    assert_eq!(serde_json::to_value(&app).unwrap(), json!({"bundleId": "b", "appName": "A", "channelId": "c", "active": true}));
    let running = RunningApp { bundle_id: "b".into(), name: "A".into(), pid: 7, icon_version: Some("1-2".into()) };
    assert_eq!(serde_json::to_value(&running).unwrap(), json!({"bundleId": "b", "name": "A", "pid": 7, "iconVersion": "1-2"}));
}

#[test]
fn messages_json_shape() {
    let hello = ServerMessage::Hello { protocol: PROTOCOL_VERSION, product: branding::PRODUCT_NAME.into() };
    assert_eq!(serde_json::to_value(&hello).unwrap(), json!({"type": "hello", "protocol": 1, "product": branding::PRODUCT_NAME}));
    let ok = ServerMessage::Result { id: "1".into(), ok: true, error: None };
    assert_eq!(serde_json::to_value(&ok).unwrap(), json!({"type": "result", "id": "1", "ok": true}));
    let failed = ServerMessage::Result { id: "2".into(), ok: false, error: Some("nope".into()) };
    assert_eq!(serde_json::to_value(&failed).unwrap(), json!({"type": "result", "id": "2", "ok": false, "error": "nope"}));
    let state = serde_json::to_value(ServerMessage::State { state: State::new() }).unwrap();
    assert_eq!(state["type"], "state");
    assert!(state["state"]["channels"].is_array());

    let meters = ServerMessage::Meters {
        meters: Meters {
            channels: [("mic".to_string(), [-12.0, -120.0])].into(),
            mixes: MixMeters { personal: [-120.0; 2], chat: [-120.0; 2], stream: [-120.0; 2] },
            sends: [("mic".to_string(), MixMeters { personal: [-20.0, -120.0], chat: [-120.0; 2], stream: [-120.0; 2] })].into(),
            sounds: [("s1".to_string(), 0.25)].into(),
            effects: [
                ("mic-noise".to_string(), EffectMeters { peak: [-40.0, -120.0], limiter_reduction_db: None }),
                ("mic-gain".to_string(), EffectMeters { peak: [-30.0, -120.0], limiter_reduction_db: Some(3.5) }),
            ]
            .into(),
        },
    };
    let value = serde_json::to_value(meters).unwrap();
    assert_eq!(value["meters"]["channels"]["mic"], json!([-12.0, -120.0]));
    assert_eq!(value["meters"]["mixes"]["stream"], json!([-120.0, -120.0]));
    assert_eq!(value["meters"]["sends"]["mic"]["personal"], json!([-20.0, -120.0]));
    assert_eq!(value["meters"]["effects"]["mic-noise"], json!({"peak": [-40.0, -120.0]}));
    assert_eq!(value["meters"]["effects"]["mic-gain"], json!({"peak": [-30.0, -120.0], "limiterReductionDb": 3.5}));

    let incoming: ClientMessage =
        serde_json::from_value(json!({"type": "command", "id": "x", "command": {"type": "setMixMute", "mix": "chat", "muted": true}}))
            .unwrap();
    assert_eq!(
        incoming,
        ClientMessage::Command { id: "x".into(), command: Command::SetMixMute { mix: MixId::Chat, muted: true } }
    );
    assert_eq!(serde_json::to_value(CommandResponse { ok: true, error: None }).unwrap(), json!({"ok": true}));
}

#[test]
fn every_command_parses_from_protocol_json() {
    let commands = [
        json!({"type": "setVolume", "channel": "mic", "mix": "personal", "volume": 0.5}),
        json!({"type": "adjustVolume", "channel": "mic", "mix": "personal", "delta": -0.1}),
        json!({"type": "setMute", "channel": "mic", "mix": "stream", "muted": true}),
        json!({"type": "setMixVolume", "mix": "chat", "volume": 0.2}),
        json!({"type": "setMixMute", "mix": "chat", "muted": false}),
        json!({"type": "selectDevice", "role": "personalOutput", "uid": "y"}),
        json!({"type": "selectDevice", "role": "mic", "uid": "x"}),
        json!({"type": "moveDevice", "role": "mic", "uid": "x", "index": 2}),
        json!({"type": "forgetDevice", "role": "personalOutput", "uid": "y"}),
        json!({"type": "setDeviceIcon", "uid": "y", "icon": null}),
        json!({"type": "addChannel", "name": "Game"}),
        json!({"type": "renameChannel", "channel": "mic", "name": "Voice"}),
        json!({"type": "removeChannel", "channel": "c"}),
        json!({"type": "moveChannel", "channel": "c", "index": 0}),
        json!({"type": "setOverride", "bundleId": "b", "appName": "A", "channel": null}),
        json!({"type": "setDialMix", "mix": "stream"}),
        json!({"type": "setChannelAppearance", "channel": "mic", "appearance": {"icon": "music", "color": "purple"}}),
        json!({"type": "setMixAppearance", "mix": "chat", "appearance": {"icon": null, "color": null}}),
        json!({"type": "setMixHidden", "mix": "chat", "hidden": true}),
        json!({"type": "talk", "open": ["chat"], "close": ["stream"]}),
        json!({"type": "talk", "open": [], "close": ["chat", "stream"], "latched": true}),
        json!({"type": "stopTalk"}),
        json!({"type": "setPushToTalk", "mix": "chat", "enabled": true}),
        json!({"type": "setChannelMute", "channel": "mic", "muted": true}),
        json!({"type": "setPushToTalk", "mix": "chat", "enabled": true, "channel": "system"}),
        json!({"type": "talk", "open": ["chat"], "close": [], "target": {"channel": "system"}}),
        json!({"type": "talk", "open": ["chat"], "close": [], "target": "allPushToTalk"}),
        json!({"type": "setPrivacy", "enabled": true}),
        json!({"type": "setPrivacyScene", "sceneId": "brb"}),
        json!({"type": "setPrivacyScene", "sceneId": null}),
    ];
    for command in commands {
        serde_json::from_value::<Command>(command.clone()).unwrap_or_else(|e| panic!("{command}: {e}"));
    }
    assert!(serde_json::from_value::<Command>(json!({"type": "setMixMute", "mix": "nope", "muted": true})).is_err());
}

#[test]
fn volume_commands_validate_and_clamp() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setVolume", "channel": "mic", "mix": "chat", "volume": 0.25})).unwrap();
    assert_eq!(volume(&state, "mic", MixId::Chat), 0.25);
    for bad in [1.5, -0.1] {
        let result = apply(&mut state, Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: bad });
        assert_eq!(result, Err(CommandError::OutOfRange("volume")));
    }
    assert_eq!(
        apply(&mut state, Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: f32::NAN }),
        Err(CommandError::OutOfRange("volume"))
    );
    assert_eq!(volume(&state, "mic", MixId::Chat), 0.25);
    assert_eq!(
        run(&mut state, json!({"type": "setVolume", "channel": "nope", "mix": "chat", "volume": 0.5})),
        Err(CommandError::UnknownChannel("nope".into()))
    );

    run(&mut state, json!({"type": "adjustVolume", "channel": "mic", "mix": "chat", "delta": 0.5})).unwrap();
    assert_eq!(volume(&state, "mic", MixId::Chat), 0.75);
    run(&mut state, json!({"type": "adjustVolume", "channel": "mic", "mix": "chat", "delta": 5.0})).unwrap();
    assert_eq!(volume(&state, "mic", MixId::Chat), 1.0);
    run(&mut state, json!({"type": "adjustVolume", "channel": "mic", "mix": "chat", "delta": -5.0})).unwrap();
    assert_eq!(volume(&state, "mic", MixId::Chat), 0.0);
    assert!(apply(&mut state, Command::AdjustVolume { channel: "mic".into(), mix: MixId::Chat, delta: f32::INFINITY }).is_err());
    assert!(apply(&mut state, Command::AdjustVolume { channel: "x".into(), mix: MixId::Chat, delta: 0.1 }).is_err());
}

#[test]
fn mute_and_mix_commands() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMute", "channel": "system", "mix": "chat", "muted": false})).unwrap();
    assert!(!state.channel("system").unwrap().sends.chat.muted);
    run(&mut state, json!({"type": "setMute", "channel": "system", "mix": "chat", "muted": false})).unwrap();
    assert!(apply(&mut state, Command::SetMute { channel: "x".into(), mix: MixId::Chat, muted: true }).is_err());

    run(&mut state, json!({"type": "setMixVolume", "mix": "stream", "volume": 0.4})).unwrap();
    run(&mut state, json!({"type": "setMixMute", "mix": "stream", "muted": true})).unwrap();
    assert_eq!(state.mix(MixId::Stream).volume, 0.4);
    assert!(state.mix(MixId::Stream).muted);
    assert_eq!(
        apply(&mut state, Command::SetMixVolume { mix: MixId::Stream, volume: 2.0 }),
        Err(CommandError::OutOfRange("volume"))
    );
    run(&mut state, json!({"type": "setDialMix", "mix": "stream"})).unwrap();
    assert_eq!(state.dial_mix, MixId::Stream);
}

#[test]
fn set_listen_chooses_the_mix_the_headphones_play() {
    let mut state = State::new();
    assert_eq!(state.listen, Listen::Personal);
    for (name, listen, mix) in [
        ("chat", Listen::Chat, Some(MixId::Chat)),
        ("stream", Listen::Stream, Some(MixId::Stream)),
        ("none", Listen::None, None),
        ("personal", Listen::Personal, Some(MixId::Personal)),
    ] {
        run(&mut state, json!({"type": "setListen", "listen": name})).unwrap();
        assert_eq!(state.listen, listen);
        assert_eq!(listen.mix(), mix);
    }
    assert!(serde_json::from_value::<Command>(json!({"type": "setListen", "listen": "bogus"})).is_err());
}

#[test]
fn the_dials_follow_listen_but_not_the_other_way() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setListen", "listen": "chat"})).unwrap();
    assert_eq!(state.dial_mix, MixId::Chat);
    run(&mut state, json!({"type": "setListen", "listen": "none"})).unwrap();
    assert_eq!(state.dial_mix, MixId::Chat);
    run(&mut state, json!({"type": "setDialMix", "mix": "personal"})).unwrap();
    assert_eq!(state.listen, Listen::None);
}

#[test]
fn the_listened_mix_survives_a_restart_and_old_files_load_as_personal() {
    let dir = temp_dir("listen");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setListen", "listen": "stream"})).unwrap();
    save(&store, &state);
    assert_eq!(store.load().state.listen, Listen::Stream);

    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("listen");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.listen, Listen::Personal);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_hardware_volume_chooses_what_the_volume_keys_act_on() {
    let mut state = State::new();
    assert_eq!(state.hardware_volume, HardwareVolume::Headphones);
    run(&mut state, json!({"type": "setHardwareVolume", "hardwareVolume": "playingApp"})).unwrap();
    assert_eq!(state.hardware_volume, HardwareVolume::PlayingApp);
    state.hardware_target = Some("app-1".to_string());
    run(&mut state, json!({"type": "setHardwareVolume", "hardwareVolume": "headphones"})).unwrap();
    assert_eq!(state.hardware_volume, HardwareVolume::Headphones);
    assert_eq!(state.hardware_target, None, "the headphones have no target channel");
    assert!(serde_json::from_value::<Command>(json!({"type": "setHardwareVolume", "hardwareVolume": "everything"})).is_err());
}

#[test]
fn the_hardware_volume_mode_survives_a_restart_and_old_files_load_as_headphones() {
    let dir = temp_dir("hardware-volume");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setHardwareVolume", "hardwareVolume": "playingApp"})).unwrap();
    state.hardware_target = Some("app-1".to_string());
    save(&store, &state);
    let loaded = store.load().state;
    assert_eq!(loaded.hardware_volume, HardwareVolume::PlayingApp);
    assert_eq!(loaded.hardware_target, None, "the target is runtime only");

    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("hardwareVolume");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.hardware_volume, HardwareVolume::Headphones);
    let _ = fs::remove_dir_all(&dir);
}

fn state_with_apps(mode: HardwareVolume) -> State {
    let mut state = State::new();
    run(&mut state, json!({"type": "addChannel", "name": "Browser"})).unwrap();
    run(&mut state, json!({"type": "addChannel", "name": "Music"})).unwrap();
    state.hardware_volume = mode;
    state
}

fn playing(id: &str, since: u64) -> PlayingChannel {
    PlayingChannel { channel_id: id.to_string(), since }
}

#[test]
fn the_target_is_the_app_channel_that_started_playing_last() {
    let state = state_with_apps(HardwareVolume::PlayingApp);
    let ids: Vec<String> = state.channels.iter().filter(|c| c.kind == ChannelKind::App).map(|c| c.id.clone()).collect();
    let (browser, music) = (&ids[0], &ids[1]);
    assert_eq!(choose_target(&state, &[]), None);
    assert_eq!(choose_target(&state, &[playing(browser, 3)]), Some(browser.clone()));
    assert_eq!(choose_target(&state, &[playing(browser, 3), playing(music, 5)]), Some(music.clone()));
    assert_eq!(choose_target(&state, &[playing(music, 5), playing(browser, 9)]), Some(browser.clone()));
    assert_eq!(choose_target(&state, &[playing(music, 4), playing(browser, 4)]), Some(browser.clone()), "a tie goes to the first channel");
}

#[test]
fn the_target_ignores_other_modes_unknown_channels_and_built_in_channels() {
    let state = state_with_apps(HardwareVolume::PlayingApp);
    assert_eq!(choose_target(&state, &[playing("gone", 1)]), None);
    assert_eq!(choose_target(&state, &[playing("system", 1)]), None, "only app channels are tapped");
    let headphones = state_with_apps(HardwareVolume::Headphones);
    let app = headphones.channels.iter().find(|c| c.kind == ChannelKind::App).unwrap().id.clone();
    assert_eq!(choose_target(&headphones, &[playing(&app, 1)]), None);
}

#[test]
fn the_hardware_level_is_the_personal_master_without_a_target() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMixVolume", "mix": "personal", "volume": 0.4})).unwrap();
    run(&mut state, json!({"type": "setMixMute", "mix": "personal", "muted": true})).unwrap();
    let level = state.hardware_level();
    assert_eq!((level.volume, level.muted), (0.4, true));

    state.set_hardware_level(HardwareLevel { volume: 0.7, muted: false });
    assert_eq!(state.mix(MixId::Personal).volume, 0.7);
    assert!(!state.mix(MixId::Personal).muted);
    state.set_hardware_level(HardwareLevel { volume: 3.0, muted: false });
    assert_eq!(state.mix(MixId::Personal).volume, 1.0, "clamped to the fader range");
    for mix in [MixId::Chat, MixId::Stream] {
        assert_eq!(state.mix(mix).volume, 1.0, "only the Personal master moves");
    }
}

#[test]
fn the_hardware_level_is_the_personal_send_of_the_target_channel() {
    let mut state = state_with_apps(HardwareVolume::PlayingApp);
    let app = state.channels.iter().find(|c| c.kind == ChannelKind::App).unwrap().id.clone();
    run(&mut state, json!({"type": "setVolume", "channel": app, "mix": "personal", "volume": 0.25})).unwrap();
    state.hardware_target = Some(app.clone());
    let level = state.hardware_level();
    assert_eq!((level.volume, level.muted), (0.25, false));

    state.set_hardware_level(HardwareLevel { volume: 0.6, muted: true });
    let send = state.channel(&app).unwrap().sends.personal;
    assert_eq!((send.volume, send.muted), (0.6, true));
    assert_eq!(volume(&state, &app, MixId::Chat), 1.0, "the other sends stay");
    assert_eq!(state.mix(MixId::Personal).volume, 1.0, "the master stays");
    assert!(!state.mix(MixId::Personal).muted);

    state.hardware_target = Some("gone".to_string());
    assert_eq!(state.hardware_level().volume, 1.0, "a removed target falls back to the master");
}

#[test]
fn select_device_checks_the_device_list() {
    let mut state = state_with_devices();
    assert_eq!(state.selection.mic_uid.as_deref(), Some("mic-1"));
    run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "mic-1"})).unwrap();
    assert_eq!(state.mix(MixId::Personal).destination, "Device out-1");
    assert_eq!(
        run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "out-1"})),
        Err(CommandError::DeviceNotFound("out-1".into()))
    );
    assert_eq!(state.selection.mic_uid.as_deref(), Some("mic-1"));
    state.devices.inputs[0].present = false;
    assert!(run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "mic-1"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"type": "selectDevice", "role": "mic", "uid": null})).is_err());
}

fn added_channel(state: &mut State, name: &str) -> String {
    run(state, json!({"type": "addChannel", "name": name})).unwrap();
    state.channels.last().unwrap().id.clone()
}

#[test]
fn channel_lifecycle() {
    let mut state = State::new();
    let game = added_channel(&mut state, "  Game ");
    let chat = added_channel(&mut state, "Voice chat");
    assert_eq!(state.channel(&game).unwrap().name, "Game");
    assert_eq!(state.channel(&game).unwrap().kind, ChannelKind::App);
    assert_eq!(state.channel(&game).unwrap().sends, Sends::default());

    run(&mut state, json!({"type": "renameChannel", "channel": game, "name": "Games"})).unwrap();
    assert_eq!(state.channel(&game).unwrap().name, "Games");
    assert_eq!(run(&mut state, json!({"type": "renameChannel", "channel": game, "name": "   "})), Err(CommandError::InvalidName));
    assert_eq!(run(&mut state, json!({"type": "addChannel", "name": ""})), Err(CommandError::InvalidName));
    assert!(run(&mut state, json!({"type": "addChannel", "name": "x".repeat(65)})).is_err());

    run(&mut state, json!({"type": "moveChannel", "channel": chat, "index": 0})).unwrap();
    let order: Vec<&str> = state.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(order, [chat.as_str(), "mic", "system", "alerts", "soundboard", game.as_str()]);
    assert_eq!(run(&mut state, json!({"type": "moveChannel", "channel": chat, "index": 9})), Err(CommandError::OutOfRange("index")));
    assert!(run(&mut state, json!({"type": "moveChannel", "channel": "nope", "index": 0})).is_err());

    assert_eq!(run(&mut state, json!({"type": "removeChannel", "channel": "mic"})), Err(CommandError::NotAppChannel));
    assert_eq!(run(&mut state, json!({"type": "removeChannel", "channel": "soundboard"})), Err(CommandError::NotAppChannel));
    run(&mut state, json!({"type": "removeChannel", "channel": game})).unwrap();
    assert!(state.channel(&game).is_none());
    assert!(run(&mut state, json!({"type": "removeChannel", "channel": game})).is_err());
}

#[test]
fn channel_limit() {
    let mut state = State::new();
    while state.channels.len() < MAX_CHANNELS {
        added_channel(&mut state, "app");
    }
    assert_eq!(run(&mut state, json!({"type": "addChannel", "name": "one more"})), Err(CommandError::TooManyChannels));
}

#[test]
fn overrides_follow_their_channel() {
    let mut state = State::new();
    let discord = added_channel(&mut state, "Voice chat");
    let set = |channel: Value| json!({"type": "setOverride", "bundleId": "com.hnc.Discord", "appName": "Discord", "channel": channel});
    run(&mut state, set(json!(discord))).unwrap();
    run(&mut state, set(json!(discord))).unwrap();
    assert_eq!(state.overrides.len(), 1);
    assert_eq!(state.overrides[0].channel_id, discord);
    assert!(!state.overrides[0].active);

    assert_eq!(run(&mut state, set(json!("mic"))), Err(CommandError::OverrideTarget));
    assert_eq!(run(&mut state, set(json!("nope"))), Err(CommandError::UnknownChannel("nope".into())));
    assert_eq!(
        run(&mut state, json!({"type": "setOverride", "bundleId": " ", "appName": "x", "channel": null})),
        Err(CommandError::InvalidBundleId)
    );

    let other = added_channel(&mut state, "Music");
    run(&mut state, set(json!(other))).unwrap();
    assert_eq!(state.overrides[0].channel_id, other);
    run(&mut state, set(json!(null))).unwrap();
    run(&mut state, set(json!(null))).unwrap();
    assert!(state.overrides.is_empty());

    run(&mut state, set(json!(discord))).unwrap();
    run(&mut state, json!({"type": "removeChannel", "channel": discord})).unwrap();
    assert!(state.overrides.is_empty());
}

#[test]
fn failed_commands_leave_state_untouched() {
    let mut state = State::new();
    let before = state.clone();
    let _ = run(&mut state, json!({"type": "setVolume", "channel": "mic", "mix": "chat", "volume": 9.0}));
    let _ = run(&mut state, json!({"type": "removeChannel", "channel": "system"}));
    assert_eq!(state, before);
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn save(store: &StateStore, state: &State) {
    store.save(&StateStore::snapshot(state).unwrap()).unwrap();
}

#[test]
fn persistence_round_trip() {
    let dir = temp_dir("roundtrip");
    let store = StateStore::new(&dir);
    assert_eq!(store.load().source, LoadSource::Defaults);

    let mut state = state_with_devices();
    let game = added_channel(&mut state, "Game");
    run(&mut state, json!({"type": "setVolume", "channel": "mic", "mix": "chat", "volume": 0.3})).unwrap();
    run(&mut state, json!({"type": "setMixMute", "mix": "stream", "muted": true})).unwrap();
    run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "mic-1"})).unwrap();
    run(&mut state, json!({"type": "setOverride", "bundleId": "com.example", "appName": "Ex", "channel": game})).unwrap();
    run(&mut state, json!({"type": "setDialMix", "mix": "chat"})).unwrap();
    state.overrides[0].active = true;
    state.channels[0].capture = CaptureStatus { active: true, reasons: vec![CaptureReason::Chat] };
    state.revision = 41;
    save(&store, &state);

    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    let restored = loaded.state;
    assert_eq!(restored.channels[0].capture, CaptureStatus::default(), "capture is runtime only");
    state.channels[0].capture = CaptureStatus::default();
    assert_eq!(restored.channels, state.channels);
    assert_eq!(restored.selection, state.selection);
    assert_eq!(restored.dial_mix, MixId::Chat);
    assert_eq!(restored.mix(MixId::Stream).muted, true);
    assert_eq!(restored.overrides.len(), 1);
    assert!(!restored.overrides[0].active);
    assert!(restored.devices.inputs.iter().all(|d| !d.present));
    assert_eq!(restored.revision, 0);

    let json: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(json["version"], STATE_VERSION);
    assert!(json.get("engine").is_none() && json.get("runningApps").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn second_save_keeps_the_previous_file_as_backup() {
    let dir = temp_dir("backup");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    save(&store, &state);
    assert!(!dir.join("state.json.bak").exists());
    run(&mut state, json!({"type": "setMixVolume", "mix": "chat", "volume": 0.5})).unwrap();
    save(&store, &state);
    assert!(dir.join("state.json.bak").exists());
    assert!(!dir.join("state.json.tmp").exists());
    let backup = StateStore::new(&dir);
    fs::rename(dir.join("state.json"), dir.join("gone")).unwrap();
    let from_backup = backup.load();
    assert_eq!(from_backup.source, LoadSource::Backup);
    assert_eq!(from_backup.state.mix(MixId::Chat).volume, 1.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_state_recovers_from_backup_then_defaults() {
    let dir = temp_dir("corrupt");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    save(&store, &state);
    run(&mut state, json!({"type": "setMixVolume", "mix": "personal", "volume": 0.5})).unwrap();
    save(&store, &state);

    fs::write(dir.join("state.json"), b"{ not json").unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Backup);
    assert!(!loaded.warnings.is_empty());
    assert!(dir.join("state.json.corrupt").exists());
    assert_eq!(loaded.state.mix(MixId::Personal).volume, 1.0);

    fs::write(dir.join("state.json"), b"\xff\xfe").unwrap();
    fs::write(dir.join("state.json.bak"), b"[]").unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Defaults);
    assert_eq!(loaded.state, State::new());

    // A save over a corrupt file must not replace the last good backup.
    fs::write(dir.join("state.json"), b"garbage").unwrap();
    fs::write(dir.join("state.json.bak"), StateStore::snapshot(&state).unwrap()).unwrap();
    save(&store, &State::new());
    assert_eq!(StateStore::new(&dir).load().source, LoadSource::Primary);
    let backup: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json.bak")).unwrap()).unwrap();
    assert_eq!(backup["mixes"][0]["volume"], 0.5);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unusable_stored_content_falls_back_to_defaults() {
    let dir = temp_dir("invalid");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    fs::create_dir_all(&dir).unwrap();

    json["version"] = json!(99);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().source, LoadSource::Defaults);

    json["version"] = json!(STATE_VERSION);
    json["channels"] = json!([]);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(store.load().source, LoadSource::Defaults);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stored_old_mix_names_load_as_the_current_ones() {
    let dir = temp_dir("mix-names");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["mixes"][0]["name"] = json!("Me");
    json["mixes"][1]["name"] = json!("Call");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let state = store.load().state;
    let names: Vec<&str> = state.mixes.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["Personal", "Chat", "Stream"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stored_volumes_are_clamped() {
    let dir = temp_dir("clamp");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["mixes"][0]["volume"] = json!(7.0);
    json["channels"][0]["sends"]["chat"]["volume"] = json!(-3.0);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let state = store.load().state;
    assert_eq!(state.mix(MixId::Personal).volume, 1.0);
    assert_eq!(volume(&state, "mic", MixId::Chat), 0.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn appearance_commands_set_and_reset() {
    let mut state = State::new();
    let appearance = Appearance { icon: Some(IconId::Music), color: Some(ColorId::Purple) };
    run(&mut state, json!({"type": "setChannelAppearance", "channel": "mic", "appearance": {"icon": "music", "color": "purple"}}))
        .unwrap();
    assert_eq!(state.channel("mic").unwrap().appearance, appearance);
    assert_eq!(state.channel("system").unwrap().appearance, Appearance::default());
    run(&mut state, json!({"type": "setMixAppearance", "mix": "stream", "appearance": {"icon": "radio", "color": null}})).unwrap();
    assert_eq!(state.mix(MixId::Stream).appearance, Appearance { icon: Some(IconId::Radio), color: None });
    assert_eq!(state.mix(MixId::Chat).appearance, Appearance::default());
    run(&mut state, json!({"type": "setChannelAppearance", "channel": "mic", "appearance": {"icon": null, "color": null}})).unwrap();
    assert_eq!(state.channel("mic").unwrap().appearance, Appearance::default());
}

#[test]
fn appearance_commands_validate() {
    let mut state = State::new();
    let before = state.clone();
    let unknown = run(&mut state, json!({"type": "setChannelAppearance", "channel": "nope", "appearance": {"icon": null, "color": null}}));
    assert_eq!(unknown, Err(CommandError::UnknownChannel("nope".into())));
    assert_eq!(state, before);
    for appearance in [json!({"icon": "banana", "color": null}), json!({"icon": null, "color": "mauve"})] {
        let command = json!({"type": "setMixAppearance", "mix": "chat", "appearance": appearance});
        assert!(serde_json::from_value::<Command>(command).is_err());
    }
}

#[test]
fn appearance_survives_a_restart_and_defaults_when_missing() {
    let dir = temp_dir("appearance");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    run(&mut state, json!({"type": "setChannelAppearance", "channel": "mic", "appearance": {"icon": "headphones", "color": "teal"}})).unwrap();
    run(&mut state, json!({"type": "setMixAppearance", "mix": "personal", "appearance": {"icon": "star", "color": "amber"}})).unwrap();
    save(&store, &state);
    let restored = store.load().state;
    assert_eq!(restored.channels, state.channels);
    assert_eq!(restored.mix(MixId::Personal).appearance, state.mix(MixId::Personal).appearance);
    assert_eq!(restored.mix(MixId::Chat).appearance, Appearance::default());

    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&state).unwrap()).unwrap();
    json["channels"][0].as_object_mut().unwrap().remove("appearance");
    json["mixes"][0].as_object_mut().unwrap().remove("appearance");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let migrated = store.load();
    assert_eq!(migrated.source, LoadSource::Primary);
    assert_eq!(migrated.state.channel("mic").unwrap().appearance, Appearance::default());
    assert_eq!(migrated.state.mix(MixId::Personal).appearance, Appearance::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hiding_a_mix_keeps_one_visible() {
    let mut state = State::new();
    run(&mut state, json!({"type": "setMixHidden", "mix": "chat", "hidden": true})).unwrap();
    assert!(state.mix(MixId::Chat).hidden);
    assert!(!state.mix(MixId::Personal).hidden);
    run(&mut state, json!({"type": "setMixHidden", "mix": "chat", "hidden": true})).unwrap();
    run(&mut state, json!({"type": "setMixHidden", "mix": "stream", "hidden": true})).unwrap();
    let before = state.clone();
    let last = run(&mut state, json!({"type": "setMixHidden", "mix": "personal", "hidden": true}));
    assert_eq!(last, Err(CommandError::LastVisibleMix));
    assert_eq!(state, before);
    run(&mut state, json!({"type": "setMixHidden", "mix": "chat", "hidden": false})).unwrap();
    assert!(!state.mix(MixId::Chat).hidden);
}

#[test]
fn hidden_mixes_are_stored_and_never_all_hidden_on_load() {
    let dir = temp_dir("hidden-mixes");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.mixes[1].hidden = true;
    save(&store, &state);
    assert!(store.load().state.mix(MixId::Chat).hidden);
    state.mixes.iter_mut().for_each(|m| m.hidden = true);
    save(&store, &state);
    assert!(store.load().state.mixes.iter().all(|m| !m.hidden));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_manual_switches_are_commands_and_survive_a_restart() {
    let dir = temp_dir("switches");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    assert!(state.mic.enabled && state.video.enabled);
    run(&mut state, json!({"type": "setMicEnabled", "enabled": false})).unwrap();
    run(&mut state, json!({"type": "setVideoEnabled", "enabled": false})).unwrap();
    state.mic.active = true;
    state.video.active = true;
    save(&store, &state);
    let restored = store.load().state;
    assert!(!restored.mic.enabled && !restored.video.enabled);
    assert!(!restored.mic.active && !restored.video.active, "what is running is never stored");
    run(&mut state, json!({"type": "setMicEnabled", "enabled": true})).unwrap();
    run(&mut state, json!({"type": "setVideoEnabled", "enabled": true})).unwrap();
    assert!(state.mic.enabled && state.video.enabled);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn files_saved_before_the_switches_load_with_both_on() {
    let dir = temp_dir("switches-old");
    let store = StateStore::new(&dir);
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("micEnabled");
    json["video"].as_object_mut().unwrap().remove("enabled");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(loaded.state.mic.enabled && loaded.state.video.enabled);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fixed_channels_keep_name_and_icon() {
    let mut state = State::new();
    let soundboard = state.channels.iter().find(|c| c.kind == ChannelKind::Soundboard).unwrap().id.clone();
    for channel in ["system".to_string(), soundboard] {
        assert_eq!(run(&mut state, json!({"type": "renameChannel", "channel": channel, "name": "Other"})), Err(CommandError::FixedChannel));
        assert_eq!(
            run(&mut state, json!({"type": "setChannelAppearance", "channel": channel, "appearance": {"icon": "music", "color": null}})),
            Err(CommandError::FixedChannel)
        );
        run(&mut state, json!({"type": "setChannelAppearance", "channel": channel, "appearance": {"icon": null, "color": "teal"}})).unwrap();
    }
    run(&mut state, json!({"type": "renameChannel", "channel": "mic", "name": "Voice"})).unwrap();
}

#[test]
fn media_commands_parse_and_change_nothing_in_the_model() {
    let mut state = State::new();
    let before = state.clone();
    for command in [json!({"type": "pauseMedia"}), json!({"type": "resumeMedia"})] {
        apply(&mut state, serde_json::from_value(command).unwrap()).unwrap();
    }
    assert_eq!(state, before);
}

#[test]
fn media_pause_has_the_protocol_shape_and_is_not_stored() {
    let mut state = State::new();
    state.media_pause = MediaPause {
        paused: vec![PausedMedia { bundle_id: "com.apple.Safari".into(), name: "Safari".into(), how: PauseHow::Paused }],
        skipped: vec![SkippedMedia { bundle_id: "org.mozilla.firefox".into(), name: "Firefox".into(), reason: SkipReason::NotRouted }],
    };
    let value = serde_json::to_value(&state).unwrap();
    assert_eq!(
        value["mediaPause"],
        json!({
            "paused": [{"bundleId": "com.apple.Safari", "name": "Safari", "how": "paused"}],
            "skipped": [{"bundleId": "org.mozilla.firefox", "name": "Firefox", "reason": "notRouted"}],
        })
    );
    let json = StateStore::snapshot(&state).unwrap();
    assert!(!json.contains("mediaPause") && !json.contains("Safari"));
}
