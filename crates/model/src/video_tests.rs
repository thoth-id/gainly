use std::collections::HashMap;
use std::fs;

use serde_json::{Value, json};

use crate::*;

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn ok(state: &mut State, command: Value) {
    run(state, command).expect("command applies");
}

fn scene<'a>(state: &'a State, name: &str) -> &'a Scene {
    state.video.scenes.iter().find(|s| s.name == name).expect("scene")
}

fn source_id(state: &State, name: &str) -> String {
    state.video.sources.iter().find(|s| s.name == name).expect("source").id.clone()
}

fn add_color(state: &mut State, name: &str) -> String {
    ok(state, json!({"type": "addSource", "source": {"kind": "color", "name": name, "settings": {"color": "#112233"}}}));
    source_id(state, name)
}

fn add_scene(state: &mut State, name: &str) -> String {
    ok(state, json!({"type": "addScene", "name": name}));
    scene(state, name.trim()).id.clone()
}

fn image(id: &str) -> ImageInfo {
    ImageInfo { id: id.to_string(), name: "Logo".to_string(), width: 640, height: 360 }
}

#[test]
fn defaults_match_the_protocol() {
    let video = State::new().video;
    assert_eq!(video.canvas, Canvas { width: 1920, height: 1080, fps: 30 });
    assert_eq!(video.active_scene_id, video.scenes[0].id);

    let names: Vec<&str> = video.sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Camera", "Screen", "Be right back"]);
    assert_eq!(video.sources[0].kind, SourceKind::Camera(CameraSettings { device_uid: None }));
    assert_eq!(video.sources[1].kind, SourceKind::Display(DisplaySettings { display_id: None }));
    assert_eq!(
        video.sources[2].kind,
        SourceKind::Image(ImageSettings { image_id: Some(BUILTIN_BRB_IMAGE_ID.to_string()) })
    );
    assert_eq!(video.images, [builtin_brb_image()]);

    let scene_names: Vec<&str> = video.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(scene_names, ["Cam", "Screen + Cam", "Be right back"]);
    let cam = &video.scenes[0].layers;
    assert_eq!(cam.len(), 1);
    assert_eq!((cam[0].source_id.as_str(), cam[0].fit, cam[0].rect), ("camera", Fit::Cover, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }));
    let both = &video.scenes[1].layers;
    assert_eq!((both[0].source_id.as_str(), both[0].fit), ("screen", Fit::Contain));
    assert_eq!(both[1].rect, Rect { x: 0.72, y: 0.70, w: 0.26, h: 0.26 });
    assert_eq!((both[1].source_id.as_str(), both[1].fit), ("camera", Fit::Cover));
    assert_eq!(video.scenes[2].layers[0].fit, Fit::Contain);

    let mut layer_ids: Vec<&str> = video.scenes.iter().flat_map(|s| &s.layers).map(|l| l.id.as_str()).collect();
    layer_ids.sort_unstable();
    layer_ids.dedup();
    assert_eq!(layer_ids.len(), 4);
}

#[test]
fn wire_format_follows_the_protocol() {
    let value = serde_json::to_value(State::new()).unwrap();
    let video = &value["video"];
    assert_eq!(video["activeSceneId"], "cam");
    assert_eq!((&video["enabled"], &video["active"], &video["reasons"]), (&json!(true), &json!(false), &json!([])));
    assert_eq!(video["permissions"], json!({"camera": "notDetermined", "screen": "notDetermined"}));
    assert_eq!(
        video["sources"][0],
        json!({"id": "camera", "name": "Camera", "status": "idle", "message": null, "width": null, "height": null,
               "kind": "camera", "settings": {"deviceUid": null}})
    );
    assert_eq!(video["scenes"][1]["layers"][1]["sourceId"], "camera");
    assert_eq!(video["scenes"][1]["layers"][1]["crop"], json!({"left": 0.0, "top": 0.0, "right": 0.0, "bottom": 0.0}));
    let back: State = serde_json::from_value(value).unwrap();
    assert_eq!(back, State::new());
}

#[test]
fn runtime_fields_are_set_by_the_app() {
    let mut state = State::new();
    let runtime = VideoRuntime {
        active: true,
        reasons: vec![VideoReason::Preview],
        cameras: vec![VideoDevice { uid: "cam-1".into(), name: "Webcam".into(), is_virtual: false }],
        displays: vec![DisplayInfo { id: 1, name: "Main".into(), width: 3024, height: 1964, is_main: true }],
        windows: Vec::new(),
        permissions: Permissions { camera: Permission::Granted, screen: Permission::Denied },
        sources: HashMap::from([(
            "camera".to_string(),
            SourceRuntime { status: SourceStatus::Running, message: None, width: Some(1280), height: Some(720) },
        )]),
    };
    state.set_video_runtime(runtime);
    let video = &state.video;
    assert!(video.active);
    assert_eq!(video.reasons, [VideoReason::Preview]);
    assert_eq!(video.cameras.len(), 1);
    assert_eq!(video.displays[0].id, 1);
    assert_eq!(video.permissions.screen, Permission::Denied);
    assert_eq!(video.sources[0].status, SourceStatus::Running);
    assert_eq!(video.sources[0].width, Some(1280));
    assert_eq!(video.sources[1].status, SourceStatus::Idle);

    state.set_video_runtime(VideoRuntime::default());
    assert_eq!(state.video.sources[0].status, SourceStatus::Idle);
    assert_eq!(state.video.sources[0].width, None);
}

#[test]
fn scene_commands() {
    let mut state = State::new();
    let id = add_scene(&mut state, "  Talk ");
    assert_eq!(scene(&state, "Talk").layers.len(), 0);

    ok(&mut state, json!({"type": "setActiveScene", "scene": id}));
    assert_eq!(state.video.active_scene_id, id);
    assert_eq!(run(&mut state, json!({"type": "setActiveScene", "scene": "nope"})), Err(CommandError::UnknownScene("nope".into())));

    ok(&mut state, json!({"type": "renameScene", "scene": id, "name": "Talking"}));
    assert_eq!(scene(&state, "Talking").id, id);
    assert_eq!(run(&mut state, json!({"type": "renameScene", "scene": id, "name": " "})), Err(CommandError::InvalidName));
    assert_eq!(run(&mut state, json!({"type": "addScene", "name": ""})), Err(CommandError::InvalidName));

    ok(&mut state, json!({"type": "moveScene", "scene": id, "index": 0}));
    assert_eq!(state.video.scenes[0].id, id);
    assert_eq!(run(&mut state, json!({"type": "moveScene", "scene": id, "index": 9})), Err(CommandError::OutOfRange("index")));

    ok(&mut state, json!({"type": "duplicateScene", "scene": "screen-cam", "name": "Copy"}));
    let copy = scene(&state, "Copy");
    let original = scene(&state, "Screen + Cam");
    assert_ne!(copy.id, original.id);
    assert_eq!(copy.layers.len(), 2);
    for (a, b) in copy.layers.iter().zip(&original.layers) {
        assert_ne!(a.id, b.id);
        assert_eq!((&a.source_id, a.rect, a.fit), (&b.source_id, b.rect, b.fit));
    }
    assert_eq!(
        run(&mut state, json!({"type": "duplicateScene", "scene": "nope", "name": "x"})),
        Err(CommandError::UnknownScene("nope".into()))
    );

    // Removing the active scene activates a neighbor.
    ok(&mut state, json!({"type": "removeScene", "scene": id}));
    assert_eq!(state.video.active_scene_id, state.video.scenes[0].id);
    assert_eq!(run(&mut state, json!({"type": "removeScene", "scene": "nope"})), Err(CommandError::UnknownScene("nope".into())));
}

#[test]
fn the_last_scene_cannot_be_removed() {
    let mut state = State::new();
    ok(&mut state, json!({"type": "removeScene", "scene": "screen-cam"}));
    ok(&mut state, json!({"type": "removeScene", "scene": "brb"}));
    assert_eq!(run(&mut state, json!({"type": "removeScene", "scene": "cam"})), Err(CommandError::LastScene));
    assert_eq!(state.video.scenes.len(), 1);
}

#[test]
fn permission_commands_change_nothing() {
    let mut state = State::new();
    let before = state.clone();
    ok(&mut state, json!({"type": "requestPermission", "kind": "camera"}));
    ok(&mut state, json!({"type": "requestPermission", "kind": "screen"}));
    assert_eq!(state, before);
    assert!(serde_json::from_value::<Command>(json!({"type": "requestPermission", "kind": "mic"})).is_err());
}

#[test]
fn source_commands() {
    let mut state = State::new();
    let color = add_color(&mut state, "Blue");
    assert_eq!(state.video.source(&color).unwrap().status, SourceStatus::Idle);

    ok(&mut state, json!({"type": "addSource", "source": {"kind": "color", "name": "Upper", "settings": {"color": "#AABBCC"}}}));
    assert_eq!(
        state.video.source(&source_id(&state, "Upper")).unwrap().kind,
        SourceKind::Color(ColorSettings { color: "#aabbcc".into() })
    );
    for bad in ["red", "#abc", "#12345g", "112233", "#1122334"] {
        let command = json!({"type": "addSource", "source": {"kind": "color", "name": "x", "settings": {"color": bad}}});
        assert_eq!(run(&mut state, command), Err(CommandError::InvalidColor), "{bad}");
    }
    assert_eq!(
        run(&mut state, json!({"type": "addSource", "source": {"kind": "color", "name": " ", "settings": {"color": "#000000"}}})),
        Err(CommandError::InvalidName)
    );
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "camera", "name": "Webcam", "settings": {"deviceUid": "cam-1"}}}));
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "display", "name": "Side", "settings": {"displayId": 2}}}));
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "image", "name": "None yet", "settings": {"imageId": null}}}));
    assert_eq!(
        run(&mut state, json!({"type": "addSource", "source": {"kind": "image", "name": "x", "settings": {"imageId": "nope"}}})),
        Err(CommandError::UnknownImage("nope".into()))
    );

    ok(&mut state, json!({"type": "updateSource", "source": color, "name": "Navy"}));
    ok(&mut state, json!({"type": "updateSource", "source": color, "settings": {"color": "#000080"}}));
    let updated = state.video.source(&color).unwrap();
    assert_eq!(updated.name, "Navy");
    assert_eq!(updated.kind, SourceKind::Color(ColorSettings { color: "#000080".into() }));
    ok(&mut state, json!({"type": "updateSource", "source": "camera", "settings": {"deviceUid": "cam-2"}}));
    ok(&mut state, json!({"type": "updateSource", "source": "screen", "settings": {"displayId": 7}}));
    ok(&mut state, json!({"type": "updateSource", "source": "brb", "settings": {"imageId": null}}));

    let before = state.clone();
    assert_eq!(
        run(&mut state, json!({"type": "updateSource", "source": color, "settings": {"deviceUid": null}})),
        Err(CommandError::SettingsKindMismatch)
    );
    assert_eq!(
        run(&mut state, json!({"type": "updateSource", "source": color, "name": "Zed", "settings": {"color": "nope"}})),
        Err(CommandError::InvalidColor)
    );
    assert_eq!(
        run(&mut state, json!({"type": "updateSource", "source": "brb", "settings": {"imageId": "nope"}})),
        Err(CommandError::UnknownImage("nope".into()))
    );
    assert_eq!(
        run(&mut state, json!({"type": "updateSource", "source": "nope", "name": "x"})),
        Err(CommandError::UnknownSource("nope".into()))
    );
    assert_eq!(state, before);
}

#[test]
fn removing_a_source_removes_its_layers() {
    let mut state = State::new();
    ok(&mut state, json!({"type": "removeSource", "source": "camera"}));
    assert!(state.video.source("camera").is_none());
    assert!(state.video.scenes.iter().flat_map(|s| &s.layers).all(|l| l.source_id != "camera"));
    assert_eq!(scene(&state, "Cam").layers.len(), 0);
    assert_eq!(scene(&state, "Screen + Cam").layers.len(), 1);
    assert_eq!(run(&mut state, json!({"type": "removeSource", "source": "camera"})), Err(CommandError::UnknownSource("camera".into())));
}

#[test]
fn layer_commands() {
    let mut state = State::new();
    let blue = add_color(&mut state, "Blue");
    ok(&mut state, json!({"type": "addLayer", "scene": "cam", "source": blue}));
    let layers = &scene(&state, "Cam").layers;
    assert_eq!(layers.len(), 2);
    let added = layers[1].clone();
    assert_eq!((added.source_id.as_str(), added.fit, added.opacity, added.visible), (blue.as_str(), Fit::Cover, 1.0, true));
    assert_eq!(added.rect, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
    assert_eq!(run(&mut state, json!({"type": "addLayer", "scene": "nope", "source": blue})), Err(CommandError::UnknownScene("nope".into())));
    assert_eq!(run(&mut state, json!({"type": "addLayer", "scene": "cam", "source": "nope"})), Err(CommandError::UnknownSource("nope".into())));

    ok(&mut state, json!({
        "type": "updateLayer", "scene": "cam", "layer": added.id,
        "rect": {"x": 0.1, "y": 0.2, "w": 0.5, "h": 0.4},
        "crop": {"left": 0.1, "top": 0.0, "right": 0.2, "bottom": 0.3},
        "fit": "stretch", "opacity": 0.5, "visible": false
    }));
    let layer = scene(&state, "Cam").layers[1].clone();
    assert_eq!(layer.rect, Rect { x: 0.1, y: 0.2, w: 0.5, h: 0.4 });
    assert_eq!(layer.crop.right, 0.2);
    assert_eq!((layer.fit, layer.opacity, layer.visible), (Fit::Stretch, 0.5, false));
    ok(&mut state, json!({"type": "updateLayer", "scene": "cam", "layer": added.id}));
    assert_eq!(scene(&state, "Cam").layers[1], layer);

    ok(&mut state, json!({"type": "moveLayer", "scene": "cam", "layer": added.id, "index": 0}));
    assert_eq!(scene(&state, "Cam").layers[0].id, added.id);
    assert_eq!(
        run(&mut state, json!({"type": "moveLayer", "scene": "cam", "layer": added.id, "index": 2})),
        Err(CommandError::OutOfRange("index"))
    );

    ok(&mut state, json!({"type": "removeLayer", "scene": "cam", "layer": added.id}));
    assert_eq!(scene(&state, "Cam").layers.len(), 1);
    for command in [
        json!({"type": "removeLayer", "scene": "cam", "layer": added.id}),
        json!({"type": "moveLayer", "scene": "cam", "layer": added.id, "index": 0}),
        json!({"type": "updateLayer", "scene": "cam", "layer": added.id, "visible": true}),
    ] {
        assert_eq!(run(&mut state, command), Err(CommandError::UnknownLayer(added.id.clone())));
    }
    assert_eq!(run(&mut state, json!({"type": "removeLayer", "scene": "nope", "layer": "x"})), Err(CommandError::UnknownScene("nope".into())));
}

#[test]
fn layer_values_are_validated() {
    let mut state = State::new();
    let before = state.clone();
    let rect = |x: f64, y: f64, w: f64, h: f64| json!({"x": x, "y": y, "w": w, "h": h});
    let crop = |l: f64, t: f64, r: f64, b: f64| json!({"left": l, "top": t, "right": r, "bottom": b});
    let update = |field: &str, value: Value| json!({"type": "updateLayer", "scene": "cam", "layer": "cam-camera", field: value});

    for bad in [rect(-0.1, 0.0, 1.0, 1.0), rect(0.0, 1.1, 1.0, 1.0), rect(0.0, 0.0, 0.0, 1.0), rect(0.0, 0.0, 1.0, 0.0), rect(0.0, 0.0, 1.5, 1.0)] {
        assert_eq!(run(&mut state, update("rect", bad.clone())), Err(CommandError::OutOfRange("rect")), "{bad}");
    }
    for bad in [crop(0.5, 0.0, 0.5, 0.0), crop(0.0, 0.6, 0.0, 0.4), crop(-0.1, 0.0, 0.0, 0.0), crop(0.0, 0.0, 1.2, 0.0)] {
        assert_eq!(run(&mut state, update("crop", bad.clone())), Err(CommandError::OutOfRange("crop")), "{bad}");
    }
    for bad in [-0.1, 1.1] {
        assert_eq!(run(&mut state, update("opacity", json!(bad))), Err(CommandError::OutOfRange("opacity")), "{bad}");
    }
    assert_eq!(state, before);
    ok(&mut state, update("rect", rect(0.0, 0.0, 1.0, 1.0)));
    ok(&mut state, update("crop", crop(0.49, 0.0, 0.5, 0.0)));
    ok(&mut state, update("opacity", json!(0.0)));

    // One bad field rejects the whole update.
    let before = state.clone();
    let mixed = json!({"type": "updateLayer", "scene": "cam", "layer": "cam-camera", "visible": false, "opacity": 3.0});
    assert_eq!(run(&mut state, mixed), Err(CommandError::OutOfRange("opacity")));
    assert_eq!(state, before);
}

#[test]
fn image_commands() {
    let mut state = State::new();
    state.add_image(image("img-1")).unwrap();
    assert_eq!(state.video.images.len(), 2);
    assert_eq!(state.add_image(image("img-1")), Err(CommandError::InvalidImage));
    assert_eq!(state.add_image(image(BUILTIN_BRB_IMAGE_ID)), Err(CommandError::InvalidImage));
    assert_eq!(state.add_image(ImageInfo { width: 0, ..image("img-2") }), Err(CommandError::InvalidImage));
    assert_eq!(state.add_image(ImageInfo { name: " ".into(), ..image("img-2") }), Err(CommandError::InvalidName));

    ok(&mut state, json!({"type": "addSource", "source": {"kind": "image", "name": "Logo", "settings": {"imageId": "img-1"}}}));
    let logo = source_id(&state, "Logo");
    assert_eq!(run(&mut state, json!({"type": "removeImage", "image": "img-1"})), Err(CommandError::ImageInUse("img-1".into())));
    ok(&mut state, json!({"type": "removeSource", "source": logo}));
    ok(&mut state, json!({"type": "removeImage", "image": "img-1"}));
    assert_eq!(state.video.images, [builtin_brb_image()]);
    assert_eq!(run(&mut state, json!({"type": "removeImage", "image": "img-1"})), Err(CommandError::UnknownImage("img-1".into())));
    assert_eq!(run(&mut state, json!({"type": "removeImage", "image": BUILTIN_BRB_IMAGE_ID})), Err(CommandError::BuiltinImage));
}

#[test]
fn image_count_is_limited() {
    let mut state = State::new();
    for n in 0..MAX_IMAGES {
        state.add_image(image(&format!("img-{n}"))).unwrap();
    }
    assert_eq!(state.add_image(image("one-more")), Err(CommandError::TooManyImages));
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-video-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A `state.json` as the audio MVP wrote it (schema version 1), before video existed.
const VERSION_1_FILE: &str = r#"{
  "version": 1,
  "channels": [
    {"id": "mic", "name": "Mic", "kind": "mic",
     "sends": {"personal": {"volume": 0.8, "muted": false}, "chat": {"volume": 1.0, "muted": false}, "stream": {"volume": 0.25, "muted": true}}},
    {"id": "system", "name": "System", "kind": "system",
     "sends": {"personal": {"volume": 1.0, "muted": false}, "chat": {"volume": 1.0, "muted": true}, "stream": {"volume": 1.0, "muted": false}}},
    {"id": "abc123", "name": "Game", "kind": "app",
     "sends": {"personal": {"volume": 0.5, "muted": false}, "chat": {"volume": 0.0, "muted": true}, "stream": {"volume": 1.0, "muted": false}}}
  ],
  "mixes": [
    {"id": "personal", "volume": 0.7, "muted": false},
    {"id": "chat", "volume": 1.0, "muted": true},
    {"id": "stream", "volume": 0.9, "muted": false}
  ],
  "selection": {"micUid": "mic-1", "personalOutputUid": null},
  "overrides": [{"bundleId": "com.example.game", "appName": "Game", "channelId": "abc123", "active": false}],
  "dialMix": "stream"
}"#;

#[test]
fn version_1_file_keeps_audio_and_gets_default_video() {
    let dir = temp_dir("migrate");
    fs::write(dir.join("state.json"), VERSION_1_FILE).unwrap();
    let store = StateStore::new(&dir);
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(loaded.warnings.is_empty());

    let state = loaded.state;
    assert_eq!(state.video, State::new().video);
    assert_eq!(state.channels.len(), 5);
    assert_eq!(state.channels[2].id, "alerts");
    assert_eq!(state.channels[3].id, "soundboard");
    assert_eq!(state.channel("abc123").unwrap().name, "Game");
    assert_eq!(state.channel("mic").unwrap().sends.stream.volume, 0.25);
    assert!(state.channel("mic").unwrap().sends.stream.muted);
    assert_eq!(state.mix(MixId::Personal).volume, 0.7);
    assert!(state.mix(MixId::Chat).muted);
    assert_eq!(state.selection.mic_uid.as_deref(), Some("mic-1"));
    assert_eq!(state.overrides.len(), 1);
    assert_eq!(state.dial_mix, MixId::Stream);

    // The next save writes the current version, and it round-trips.
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    let written: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(written["version"], STATE_VERSION);
    assert!(written["video"].is_object());
    assert_eq!(store.load().state, state);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn output_window_command_and_persistence() {
    let mut state = State::new();
    assert!(!state.video.output_window.open);
    assert_eq!(serde_json::to_value(&state).unwrap()["video"]["outputWindow"], json!({"open": false}));
    ok(&mut state, json!({"type": "setOutputWindow", "open": true}));
    assert!(state.video.output_window.open);
    ok(&mut state, json!({"type": "setOutputWindow", "open": true}));
    assert!(state.video.output_window.open);

    let dir = temp_dir("output-window");
    let store = StateStore::new(&dir);
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    assert!(store.load().state.video.output_window.open);

    ok(&mut state, json!({"type": "setOutputWindow", "open": false}));
    assert!(!state.video.output_window.open);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn video_survives_a_restart_without_runtime_fields() {
    let dir = temp_dir("roundtrip");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.add_image(image("img-1")).unwrap();
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "image", "name": "Logo", "settings": {"imageId": "img-1"}}}));
    let blue = add_color(&mut state, "Blue");
    let id = add_scene(&mut state, "Talk");
    ok(&mut state, json!({"type": "addLayer", "scene": id, "source": blue}));
    ok(&mut state, json!({"type": "setActiveScene", "scene": id}));
    let layer = scene(&state, "Talk").layers[0].id.clone();
    ok(&mut state, json!({"type": "updateLayer", "scene": id, "layer": layer, "opacity": 0.4}));
    state.set_video_runtime(VideoRuntime {
        cameras: vec![VideoDevice { uid: "cam-1".into(), name: "Webcam".into(), is_virtual: false }],
        permissions: Permissions { camera: Permission::Granted, screen: Permission::Granted },
        sources: HashMap::from([(
            blue.clone(),
            SourceRuntime { status: SourceStatus::Running, message: Some("hi".into()), width: Some(2), height: Some(2) },
        )]),
        ..VideoRuntime::default()
    });
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();

    let stored: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    let video = stored["video"].as_object().unwrap();
    for runtime_key in ["cameras", "displays", "windows", "permissions", "canvas"] {
        assert!(!video.contains_key(runtime_key), "{runtime_key} was stored");
    }
    let source = &video["sources"][0];
    for runtime_key in ["status", "message", "width", "height"] {
        assert!(source.get(runtime_key).is_none(), "{runtime_key} was stored");
    }
    assert_eq!(video["images"].as_array().unwrap().len(), 1, "only the uploaded image is stored");

    let restored = store.load().state;
    let mut expected = state.clone();
    expected.set_video_runtime(VideoRuntime::default());
    assert_eq!(restored.video, expected.video);
    assert_eq!(restored.video.active_scene_id, id);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn damaged_video_data_is_repaired_on_load() {
    let dir = temp_dir("repair");
    let mut json: Value = serde_json::from_str(&StateStore::snapshot(&State::new()).unwrap()).unwrap();
    json["video"]["activeSceneId"] = json!("gone");
    json["video"]["scenes"][0]["layers"][0]["sourceId"] = json!("gone");
    json["video"]["scenes"][1]["layers"][0]["opacity"] = json!(4.0);
    json["video"]["sources"][2]["settings"]["imageId"] = json!("gone");
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    let state = StateStore::new(&dir).load().state;
    assert_eq!(state.video.active_scene_id, "cam");
    assert!(scene(&state, "Cam").layers.is_empty());
    assert_eq!(scene(&state, "Screen + Cam").layers.len(), 1);
    assert_eq!(state.video.source("brb").unwrap().kind, SourceKind::Image(ImageSettings { image_id: None }));

    json["video"]["scenes"] = json!([]);
    fs::write(dir.join("state.json"), json.to_string()).unwrap();
    assert_eq!(StateStore::new(&dir).load().state.video, State::new().video);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn window_sources_round_trip_and_update() {
    let mut state = State::new();
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "window", "name": "Notes", "settings": {"bundleId": "com.apple.Notes", "appName": "Notes", "title": "Ideas"}}}));
    ok(&mut state, json!({"type": "addSource", "source": {"kind": "window", "name": "Any", "settings": {"bundleId": null, "appName": "Tool", "title": null}}}));
    let notes = state.video.sources.iter().find(|s| s.name == "Notes").unwrap().clone();
    assert_eq!(
        notes.kind,
        SourceKind::Window(WindowSettings {
            bundle_id: Some("com.apple.Notes".into()),
            app_name: "Notes".into(),
            title: Some("Ideas".into())
        })
    );
    let value = serde_json::to_value(&notes).unwrap();
    assert_eq!(value["kind"], "window");
    assert_eq!(value["settings"], json!({"bundleId": "com.apple.Notes", "appName": "Notes", "title": "Ideas"}));
    assert_eq!(serde_json::from_value::<Source>(value).unwrap(), notes);

    ok(&mut state, json!({"type": "updateSource", "source": notes.id, "settings": {"bundleId": "com.apple.Notes", "appName": "Notes", "title": "Plans"}}));
    let SourceKind::Window(settings) = &state.video.source(&notes.id).unwrap().kind else { panic!("not a window") };
    assert_eq!(settings.title.as_deref(), Some("Plans"));
    assert_eq!(
        run(&mut state, json!({"type": "updateSource", "source": notes.id, "settings": {"displayId": 1}})),
        Err(CommandError::SettingsKindMismatch)
    );

    state.set_video_runtime(VideoRuntime {
        windows: vec![WindowInfo { window_id: 9, bundle_id: None, app_name: "Tool".into(), title: "Main".into(), width: 800, height: 600 }],
        ..VideoRuntime::default()
    });
    assert_eq!(state.video.windows[0].window_id, 9);
    assert_eq!(serde_json::to_value(&state.video.windows[0]).unwrap()["appName"], "Tool");
}
