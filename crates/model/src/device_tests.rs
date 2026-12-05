use std::fs;

use serde_json::{Value, json};

use crate::*;

fn dev(uid: &str, present: bool) -> Device {
    Device { uid: uid.to_string(), name: format!("Name {uid}"), transport: "usb".to_string(), is_virtual: false, present }
}

fn found(uids: &[&str]) -> Vec<Device> {
    uids.iter().map(|uid| dev(uid, true)).collect()
}

/// Two reports in a row, which is what it takes to mark a device absent.
fn sync_twice(state: &mut State, uids: &[&str]) {
    state.sync_devices(DeviceRole::Mic, found(uids));
    state.sync_devices(DeviceRole::Mic, found(uids));
}

fn run(state: &mut State, command: Value) -> Result<(), CommandError> {
    apply(state, serde_json::from_value(command).expect("command parses"))
}

fn order(state: &State) -> Vec<&str> {
    state.devices.inputs.iter().map(|d| d.uid.as_str()).collect()
}

fn mic(state: &State) -> Option<&str> {
    state.selection.mic_uid.as_deref()
}

#[test]
fn first_seen_devices_keep_the_reported_order_and_the_first_is_active() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b", "c"]));
    assert_eq!(order(&state), ["a", "b", "c"]);
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn disconnect_switches_to_the_next_present_and_reconnect_switches_back() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["airpods", "usb", "builtin"]));
    assert_eq!(mic(&state), Some("airpods"));

    sync_twice(&mut state, &["usb", "builtin"]);
    assert_eq!(mic(&state), Some("usb"));
    let gone = &state.devices.inputs[0];
    assert!(!gone.present);
    assert_eq!(gone.name, "Name airpods");

    sync_twice(&mut state, &["usb"]);
    assert_eq!(mic(&state), Some("usb"));

    state.sync_devices(DeviceRole::Mic, found(&["usb", "builtin", "airpods"]));
    assert_eq!(order(&state), ["airpods", "usb", "builtin"]);
    assert_eq!(mic(&state), Some("airpods"));

    sync_twice(&mut state, &[]);
    assert_eq!(mic(&state), None);
    assert_eq!(state.devices.inputs.len(), 3);
}

#[test]
fn one_short_report_keeps_the_selection() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.sync_devices(DeviceRole::Mic, Vec::new());
    assert_eq!(mic(&state), Some("a"));
    assert!(state.devices.inputs.iter().all(|d| d.present));
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.sync_devices(DeviceRole::Mic, Vec::new());
    assert_eq!(mic(&state), Some("a"), "the count restarts once the device is seen again");
}

#[test]
fn two_missing_reports_in_a_row_switch_to_the_next_device() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.sync_devices(DeviceRole::Mic, found(&["b"]));
    assert_eq!(mic(&state), Some("a"));
    state.sync_devices(DeviceRole::Mic, found(&["b"]));
    assert_eq!(mic(&state), Some("b"));
    assert!(!state.devices.inputs[0].present);
}

#[test]
fn a_reconnect_applies_on_the_first_report() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    sync_twice(&mut state, &["b"]);
    assert_eq!(mic(&state), Some("b"));
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn new_devices_go_to_the_end_and_never_take_the_role() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    state.sync_devices(DeviceRole::Mic, found(&["a", "new"]));
    assert_eq!(order(&state), ["a", "new"]);
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn sync_takes_the_latest_name() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    let renamed = Device { name: "Renamed".into(), ..dev("a", true) };
    state.sync_devices(DeviceRole::Mic, vec![renamed]);
    assert_eq!(state.devices.inputs[0].name, "Renamed");
}

#[test]
fn roles_have_their_own_lists() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    state.sync_devices(DeviceRole::PersonalOutput, found(&["b"]));
    assert_eq!(mic(&state), Some("a"));
    assert_eq!(state.selection.personal_output_uid.as_deref(), Some("b"));
    assert_eq!(state.mix(MixId::Personal).destination, "Name b");
}

#[test]
fn manual_pick_moves_the_device_to_the_top() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b", "c"]));
    run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "c"})).unwrap();
    assert_eq!(order(&state), ["c", "a", "b"]);
    assert_eq!(mic(&state), Some("c"));
    assert_eq!(run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "zzz"})), Err(CommandError::DeviceNotFound("zzz".into())));

    sync_twice(&mut state, &["a", "b"]);
    assert_eq!(mic(&state), Some("a"));
    state.sync_devices(DeviceRole::Mic, found(&["a", "b", "c"]));
    assert_eq!(mic(&state), Some("c"));
}

#[test]
fn an_absent_device_cannot_be_selected() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    sync_twice(&mut state, &["a"]);
    assert_eq!(run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "b"})), Err(CommandError::DeviceNotFound("b".into())));
}

#[test]
fn move_device_reorders_and_re_derives_the_active_one() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b", "c"]));
    run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "a", "index": 2})).unwrap();
    assert_eq!(order(&state), ["b", "c", "a"]);
    assert_eq!(mic(&state), Some("b"));

    run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "a", "index": 0})).unwrap();
    assert_eq!(mic(&state), Some("a"));

    let before = state.clone();
    assert_eq!(run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "a", "index": 3})), Err(CommandError::OutOfRange("index")));
    assert_eq!(run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "x", "index": 0})), Err(CommandError::DeviceNotFound("x".into())));
    assert_eq!(state, before);
}

#[test]
fn an_absent_device_can_be_moved_without_becoming_active() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    sync_twice(&mut state, &["a"]);
    run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "b", "index": 0})).unwrap();
    assert_eq!(order(&state), ["b", "a"]);
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn forget_drops_absent_devices_only() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    assert_eq!(run(&mut state, json!({"type": "forgetDevice", "role": "mic", "uid": "a"})), Err(CommandError::DevicePresent("a".into())));
    sync_twice(&mut state, &["a"]);
    run(&mut state, json!({"type": "forgetDevice", "role": "mic", "uid": "b"})).unwrap();
    assert_eq!(order(&state), ["a"]);
    assert_eq!(run(&mut state, json!({"type": "forgetDevice", "role": "mic", "uid": "b"})), Err(CommandError::DeviceNotFound("b".into())));
}

#[test]
fn remembered_devices_are_capped_and_absent_ones_go_first() {
    let mut state = State::new();
    let many: Vec<String> = (0..MAX_REMEMBERED + 5).map(|i| format!("d{i}")).collect();
    state.sync_devices(DeviceRole::Mic, many.iter().map(|uid| dev(uid, true)).collect());
    assert_eq!(state.devices.inputs.len(), MAX_REMEMBERED + 5, "present devices are never dropped");
    sync_twice(&mut state, &[]);
    assert_eq!(state.devices.inputs.len(), MAX_REMEMBERED);
    assert_eq!(state.devices.inputs[0].uid, "d0");
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("app-model-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn priority_lists_persist_as_absent_and_keep_their_names() {
    let dir = temp_dir("priority");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.sync_devices(DeviceRole::PersonalOutput, vec![Device { is_virtual: true, ..dev("o", true) }]);
    run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "b"})).unwrap();
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();

    let restored = store.load().state;
    assert_eq!(order(&restored), ["b", "a"]);
    assert!(restored.devices.inputs.iter().all(|d| !d.present));
    assert_eq!(restored.devices.inputs[0].name, "Name b");
    assert!(restored.devices.outputs[0].is_virtual);
    assert_eq!(mic(&restored), Some("b"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_without_priority_lists_seeds_them_from_the_selection() {
    let dir = temp_dir("seed");
    let mut state = State::new();
    state.selection.mic_uid = Some("selected".to_string());
    let mut value: Value = serde_json::from_str(&StateStore::snapshot(&state).unwrap()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove("devices");
    object.insert("version".into(), json!(3));
    fs::write(dir.join("state.json"), value.to_string()).unwrap();

    let loaded = StateStore::new(&dir).load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(loaded.warnings.is_empty());
    let mut state = loaded.state;
    assert_eq!(order(&state), ["selected"]);
    assert!(state.devices.outputs.is_empty());
    assert_eq!(mic(&state), Some("selected"));

    state.sync_devices(DeviceRole::Mic, vec![dev("other", true), Device { name: "Real name".into(), ..dev("selected", true) }]);
    assert_eq!(order(&state), ["selected", "other"]);
    assert_eq!(state.devices.inputs[0].name, "Real name");
    assert_eq!(mic(&state), Some("selected"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_stored_devices_are_dropped() {
    let dir = temp_dir("dupes");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.devices.inputs = vec![dev("a", false), dev("a", false), dev("b", false)];
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    assert_eq!(order(&store.load().state), ["a", "b"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn own_devices_cannot_be_selected_moved_or_forgotten() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    state.devices.own = vec![OwnDevice { uid: "own".into(), name: "Virtual Chat".into(), direction: DeviceDirection::Input, present: true }];
    let own = || CommandError::OwnDevice("own".into());
    assert_eq!(run(&mut state, json!({"type": "selectDevice", "role": "mic", "uid": "own"})), Err(own()));
    assert_eq!(run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "own", "index": 0})), Err(own()));
    assert_eq!(run(&mut state, json!({"type": "forgetDevice", "role": "mic", "uid": "own"})), Err(own()));
    assert_eq!(order(&state), ["a"]);
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn a_saved_own_device_leaves_the_lists_on_the_next_report() {
    let mut state = State::new();
    state.devices.inputs = vec![dev("a", false), dev("own", false)];
    state.devices.own = vec![OwnDevice { uid: "own".into(), name: "Virtual Chat".into(), direction: DeviceDirection::Input, present: true }];
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    assert_eq!(order(&state), ["a"]);
}

fn seed(uid: &str) -> Device {
    Device { transport: "bluetooth".to_string(), ..dev(uid, false) }
}

#[test]
fn seeded_devices_go_to_the_end_absent_and_never_take_the_role() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.seed_devices(DeviceRole::Mic, vec![seed("x"), seed("y")]);
    assert_eq!(order(&state), ["a", "b", "x", "y"]);
    assert!(!state.devices.inputs[2].present);
    assert_eq!(mic(&state), Some("a"));
}

#[test]
fn seeding_does_not_duplicate_known_devices() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    sync_twice(&mut state, &[]);
    state.seed_devices(DeviceRole::Mic, vec![seed("a"), seed("x")]);
    state.seed_devices(DeviceRole::Mic, vec![seed("a"), seed("x")]);
    assert_eq!(order(&state), ["a", "x"]);
    assert_eq!(state.devices.inputs[0].transport, "usb");
}

#[test]
fn a_seeded_device_that_connects_keeps_its_place() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    state.seed_devices(DeviceRole::Mic, vec![seed("x")]);
    run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "x", "index": 0})).unwrap();
    state.sync_devices(DeviceRole::Mic, found(&["a", "x"]));
    assert_eq!(order(&state), ["x", "a"]);
    assert_eq!(mic(&state), Some("x"));
}

#[test]
fn an_unpaired_seed_is_dropped_but_one_that_was_heard_is_kept() {
    let mut state = State::new();
    state.seed_devices(DeviceRole::Mic, vec![seed("x"), seed("y")]);
    state.sync_devices(DeviceRole::Mic, found(&["y"]));
    state.seed_devices(DeviceRole::Mic, vec![seed("x"), seed("y")]);
    state.seed_devices(DeviceRole::Mic, vec![seed("z")]);
    assert_eq!(order(&state), ["y", "z"]);
    sync_twice(&mut state, &[]);
    state.seed_devices(DeviceRole::Mic, vec![seed("z")]);
    assert_eq!(order(&state), ["y", "z"]);
}

#[test]
fn an_empty_paired_list_changes_nothing() {
    let mut state = State::new();
    state.seed_devices(DeviceRole::Mic, vec![seed("x")]);
    state.seed_devices(DeviceRole::Mic, Vec::new());
    assert_eq!(order(&state), ["x"]);
}

#[test]
fn seeding_stops_at_the_limit() {
    let mut state = State::new();
    let uids: Vec<String> = (0..MAX_REMEMBERED + 5).map(|i| format!("s{i}")).collect();
    state.seed_devices(DeviceRole::Mic, uids.iter().map(|uid| seed(uid)).collect());
    assert_eq!(state.devices.inputs.len(), MAX_REMEMBERED);
}

fn paired_info(uid: &str, address: &str) -> (String, DeviceInfo) {
    let bluetooth = BluetoothInfo { address: address.to_string(), ..BluetoothInfo::default() };
    (uid.to_string(), DeviceInfo { bluetooth: Some(bluetooth), ..DeviceInfo::default() })
}

#[test]
fn connect_needs_an_absent_paired_bluetooth_device() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    state.seed_devices(DeviceRole::Mic, vec![seed("x"), seed("plain")]);
    state.devices.info.extend([paired_info("x", "0A:1B:2C:3D:4E:51"), paired_info("a", "11:22:33:44:55:66")]);
    let before = state.clone();
    run(&mut state, json!({"type": "connectDevice", "uid": "x"})).unwrap();
    assert_eq!(state, before);
    assert_eq!(run(&mut state, json!({"type": "connectDevice", "uid": "a"})), Err(CommandError::DevicePresent("a".into())));
    assert_eq!(run(&mut state, json!({"type": "connectDevice", "uid": "plain"})), Err(CommandError::NotBluetooth("plain".into())));
    assert_eq!(run(&mut state, json!({"type": "connectDevice", "uid": "nope"})), Err(CommandError::DeviceNotFound("nope".into())));
}

#[test]
fn a_device_icon_is_set_and_reset_by_uid() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    run(&mut state, json!({"type": "setDeviceIcon", "uid": "a", "icon": "car"})).unwrap();
    assert_eq!(state.devices.icons.get("a"), Some(&IconId::Car));
    run(&mut state, json!({"type": "setDeviceIcon", "uid": "a", "icon": null})).unwrap();
    assert!(state.devices.icons.is_empty());
}

#[test]
fn a_device_icon_needs_a_listed_device_and_a_known_icon() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    assert_eq!(run(&mut state, json!({"type": "setDeviceIcon", "uid": "zzz", "icon": "mic"})), Err(CommandError::DeviceNotFound("zzz".into())));
    state.devices.own.push(OwnDevice { uid: "own".into(), name: "Own".into(), direction: DeviceDirection::Input, present: true });
    assert_eq!(run(&mut state, json!({"type": "setDeviceIcon", "uid": "own", "icon": "mic"})), Err(CommandError::OwnDevice("own".into())));
    assert!(serde_json::from_value::<Command>(json!({"type": "setDeviceIcon", "uid": "a", "icon": "toaster"})).is_err());
}

#[test]
fn a_forgotten_device_loses_its_icon_unless_the_other_role_lists_it() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    state.sync_devices(DeviceRole::PersonalOutput, found(&["a"]));
    sync_twice(&mut state, &["b"]);
    run(&mut state, json!({"type": "setDeviceIcon", "uid": "a", "icon": "headset"})).unwrap();
    run(&mut state, json!({"type": "forgetDevice", "role": "mic", "uid": "a"})).unwrap();
    assert_eq!(state.devices.icons.get("a"), Some(&IconId::Headset));
    state.sync_devices(DeviceRole::PersonalOutput, vec![]);
    state.sync_devices(DeviceRole::PersonalOutput, vec![]);
    run(&mut state, json!({"type": "forgetDevice", "role": "personalOutput", "uid": "a"})).unwrap();
    assert!(state.devices.icons.is_empty());
}

#[test]
fn device_icons_persist_and_a_version_4_file_loads_without_them() {
    let dir = temp_dir("icons");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a"]));
    run(&mut state, json!({"type": "setDeviceIcon", "uid": "a", "icon": "laptop"})).unwrap();
    store.save(&StateStore::snapshot(&state).unwrap()).unwrap();
    let mut value: Value = serde_json::from_str(&fs::read_to_string(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(value["version"], STATE_VERSION);
    assert_eq!(value["deviceIcons"], json!({"a": "laptop"}));
    assert_eq!(store.load().state.devices.icons.get("a"), Some(&IconId::Laptop));

    let object = value.as_object_mut().unwrap();
    object.remove("deviceIcons");
    object.insert("version".into(), json!(4));
    fs::write(dir.join("state.json"), value.to_string()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(loaded.warnings.is_empty());
    assert!(loaded.state.devices.icons.is_empty());
    assert_eq!(order(&loaded.state), ["a"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn damaged_device_icons_are_dropped_without_losing_the_file() {
    let dir = temp_dir("icons-damaged");
    let store = StateStore::new(&dir);
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found(&["a", "b"]));
    let mut value: Value = serde_json::from_str(&StateStore::snapshot(&state).unwrap()).unwrap();
    value["deviceIcons"] = json!({"a": "toaster", "b": "tv", "gone": "mic"});
    fs::write(dir.join("state.json"), value.to_string()).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert_eq!(loaded.state.devices.icons.len(), 1);
    assert_eq!(loaded.state.devices.icons.get("b"), Some(&IconId::Tv));

    value["deviceIcons"] = json!(["not", "a", "map"]);
    fs::write(dir.join("state.json"), value.to_string()).unwrap();
    assert_eq!(store.load().source, LoadSource::Defaults);
    let _ = fs::remove_dir_all(&dir);
}

fn pods() -> Device {
    Device { transport: "bluetooth".to_string(), ..dev("pods", true) }
}

fn found_with_pods(others: &[&str]) -> Vec<Device> {
    let mut list = vec![pods()];
    list.extend(found(others));
    list
}

fn select_mic(state: &mut State, uid: &str) {
    run(state, json!({"type": "selectDevice", "role": "mic", "uid": uid})).expect("selectDevice");
}

#[test]
fn bluetooth_first_in_the_list_does_not_take_the_mic() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found_with_pods(&["builtin"]));
    assert_eq!(order(&state), ["pods", "builtin"]);
    assert_eq!(mic(&state), Some("builtin"));
}

#[test]
fn a_manual_pick_makes_the_bluetooth_mic_active_until_it_goes_absent() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found_with_pods(&["builtin"]));
    select_mic(&mut state, "pods");
    assert_eq!(mic(&state), Some("pods"));

    let without_pods = |state: &mut State| {
        state.sync_devices(DeviceRole::Mic, found(&["builtin"]));
        state.sync_devices(DeviceRole::Mic, found(&["builtin"]));
    };
    without_pods(&mut state);
    assert_eq!(mic(&state), Some("builtin"));

    state.sync_devices(DeviceRole::Mic, found_with_pods(&["builtin"]));
    assert_eq!(order(&state), ["pods", "builtin"]);
    assert_eq!(mic(&state), Some("builtin"), "a reconnect does not take the mic back");
}

#[test]
fn picking_another_mic_clears_the_bluetooth_pick() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, found_with_pods(&["builtin"]));
    select_mic(&mut state, "pods");
    select_mic(&mut state, "builtin");
    assert_eq!(mic(&state), Some("builtin"));
    run(&mut state, json!({"type": "moveDevice", "role": "mic", "uid": "pods", "index": 0})).expect("moveDevice");
    assert_eq!(order(&state), ["pods", "builtin"]);
    assert_eq!(mic(&state), Some("builtin"), "reordering is not a pick");
}

#[test]
fn only_bluetooth_present_leaves_the_mic_empty() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::Mic, vec![pods()]);
    assert_eq!(mic(&state), None);
    select_mic(&mut state, "pods");
    assert_eq!(mic(&state), Some("pods"));
}

#[test]
fn the_bluetooth_rule_does_not_apply_to_outputs() {
    let mut state = State::new();
    state.sync_devices(DeviceRole::PersonalOutput, vec![pods()]);
    assert_eq!(state.selection.personal_output_uid.as_deref(), Some("pods"));
}
