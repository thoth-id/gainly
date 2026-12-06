//! Virtual Output's volume and mute against the fake platform (ADR-0024).

use model::{Command, HardwareVolume, MixId};
use platform::{Direction, OutputLevel};

use super::*;

const OPEN: OutputLevel = OutputLevel { volume: 1.0, muted: false };

fn level_of(rig: &Rig) -> OutputLevel {
    rig.world.lock().unwrap().levels[&rig.profile.output_uid]
}

fn writes(rig: &Rig) -> usize {
    rig.world.lock().unwrap().level_writes.len()
}

fn volume_rig(level: OutputLevel) -> Rig {
    let mut rig = Rig::new();
    rig.install_driver();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    rig.world.lock().unwrap().levels.insert(rig.profile.output_uid.clone(), level);
    add_device(&rig.world, "mic", "Mic Device", Direction::Input);
    add_device(&rig.world, "speaker", "Speaker", Direction::Output);
    rig.refresh();
    rig
}

fn move_slider(rig: &mut Rig, level: OutputLevel) {
    rig.world.lock().unwrap().levels.insert(rig.profile.output_uid.clone(), level);
    rig.refresh();
    rig.refresh();
}

#[test]
fn the_slider_starts_at_the_headphone_level() {
    let mut rig = Rig::new();
    apply(&mut rig.state, Command::SetMixVolume { mix: MixId::Personal, volume: 0.4 }).unwrap();
    apply(&mut rig.state, Command::SetMixMute { mix: MixId::Personal, muted: true }).unwrap();
    rig.install_driver();
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    rig.world.lock().unwrap().levels.insert(rig.profile.output_uid.clone(), OPEN);
    rig.refresh();
    assert_eq!(level_of(&rig), OutputLevel { volume: 0.4, muted: true });
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.4, "the driver's default does not overwrite the model");
}

#[test]
fn the_personal_master_moves_the_slider_and_the_slider_moves_the_master() {
    let mut rig = volume_rig(OPEN);
    assert_eq!(writes(&rig), 0, "already in sync");

    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.3 });
    rig.refresh();
    assert_eq!(level_of(&rig), OutputLevel { volume: 0.3, muted: false });

    move_slider(&mut rig, OutputLevel { volume: 0.8, muted: true });
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.8);
    assert!(rig.state.mix(MixId::Personal).muted);
    assert_eq!(level_of(&rig), OutputLevel { volume: 0.8, muted: true }, "the change is not written back over the slider");
    let before = writes(&rig);
    rig.refresh();
    assert_eq!(writes(&rig), before, "no echo");
}

#[test]
fn a_slider_that_rounds_its_value_is_not_written_again() {
    let mut rig = volume_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.503 });
    rig.refresh();
    assert_eq!(level_of(&rig).volume, 0.5);
    let before = writes(&rig);
    rig.refresh();
    rig.refresh();
    assert_eq!(writes(&rig), before, "the device rounds, the model keeps its value");
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.503);
}

#[test]
fn a_change_made_on_the_slider_wins_over_a_stale_wish() {
    let mut rig = volume_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.6 });
    rig.refresh();
    // The user drags on before the model has taken the first change in: the device is ahead.
    rig.world.lock().unwrap().levels.insert(rig.profile.output_uid.clone(), OutputLevel { volume: 0.9, muted: false });
    apply(&mut rig.state, Command::SetMixVolume { mix: MixId::Personal, volume: 0.2 }).unwrap();
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.9);
    assert_eq!(level_of(&rig).volume, 0.9);
}

#[test]
fn a_driver_without_controls_changes_nothing() {
    let mut rig = devices_rig();
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.3 });
    assert_eq!(writes(&rig), 0);
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.3);
}

fn app_rig() -> (Rig, String, String) {
    let mut rig = volume_rig(OPEN);
    let browser = route_to_new_channel(&mut rig, "Browser", "com.example.browser");
    let music = route_to_new_channel(&mut rig, "Music", "com.example.music");
    launch(&rig, "com.example.browser", 100);
    launch(&rig, "com.example.music", 200);
    rig.run(Command::SetHardwareVolume { hardware_volume: HardwareVolume::PlayingApp });
    (rig, browser, music)
}

#[test]
fn the_playing_app_gets_the_slider() {
    let (mut rig, browser, music) = app_rig();
    assert_eq!(rig.state.hardware_target, None, "nothing plays: the headphones");
    rig.run(Command::SetVolume { channel: music.clone(), mix: MixId::Personal, volume: 0.25 });
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.7 });
    assert_eq!(level_of(&rig).volume, 0.7);

    set_playing(&rig, "com.example.browser", true);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target.as_deref(), Some(browser.as_str()));
    assert_eq!(level_of(&rig).volume, 1.0, "the slider shows the browser's personal send");

    set_playing(&rig, "com.example.music", true);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target.as_deref(), Some(music.as_str()), "the app that started last");
    assert_eq!(level_of(&rig).volume, 0.25);

    move_slider(&mut rig, OutputLevel { volume: 0.5, muted: true });
    let send = rig.state.channel(&music).unwrap().sends.personal;
    assert_eq!((send.volume, send.muted), (0.5, true));
    assert_eq!(rig.state.channel(&browser).unwrap().sends.personal.volume, 1.0);
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.7, "the headphone level stays");

    set_playing(&rig, "com.example.music", false);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target.as_deref(), Some(browser.as_str()), "the other app still plays");
    set_playing(&rig, "com.example.browser", false);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target, None);
    assert_eq!(level_of(&rig), OutputLevel { volume: 0.7, muted: false }, "back to the headphone level");
}

#[test]
fn the_headphone_mode_ignores_which_app_plays() {
    let (mut rig, _, _) = app_rig();
    rig.run(Command::SetHardwareVolume { hardware_volume: HardwareVolume::Headphones });
    set_playing(&rig, "com.example.browser", true);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target, None);
    move_slider(&mut rig, OutputLevel { volume: 0.1, muted: false });
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.1);
}

#[test]
fn a_replaced_device_gets_the_model_again() {
    let mut rig = volume_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.35 });
    rig.refresh();
    assert_eq!(level_of(&rig).volume, 0.35);
    // coreaudiod restarted: the device is new and starts at the driver's default.
    remove_device(&rig.world, &rig.profile.output_uid);
    add_device(&rig.world, &rig.profile.output_uid, "Virtual Output", Direction::Output);
    rig.world.lock().unwrap().levels.insert(rig.profile.output_uid.clone(), OPEN);
    rig.refresh();
    rig.refresh();
    assert_eq!(level_of(&rig).volume, 0.35);
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.35);
}

fn speaker_level(rig: &Rig) -> OutputLevel {
    rig.world.lock().unwrap().levels["speaker"]
}

fn set_speaker(rig: &mut Rig, level: OutputLevel) {
    rig.world.lock().unwrap().levels.insert("speaker".to_string(), level);
    rig.refresh();
    rig.refresh();
}

fn headphone_rig(level: OutputLevel) -> Rig {
    let mut rig = volume_rig(OPEN);
    set_speaker(&mut rig, level);
    rig
}

#[test]
fn the_model_level_goes_to_the_personal_device_when_it_is_first_seen() {
    let mut rig = volume_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.4 });
    set_speaker(&mut rig, OutputLevel { volume: 0.937, muted: false });
    assert_eq!(speaker_level(&rig).volume, 0.4, "the device does not overwrite the model");
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.4);
}

#[test]
fn a_swipe_on_the_headphones_moves_the_personal_master_and_virtual_output() {
    let mut rig = headphone_rig(OPEN);
    set_speaker(&mut rig, OutputLevel { volume: 0.5, muted: false });
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.5);
    assert_eq!(level_of(&rig).volume, 0.5, "Virtual Output follows the master");
    let before = writes(&rig);
    rig.refresh();
    assert_eq!(writes(&rig), before, "no echo");
    assert_eq!(speaker_level(&rig).volume, 0.5);
}

#[test]
fn the_swipe_moves_the_master_also_when_the_keys_act_on_the_playing_app() {
    let (mut rig, browser, _) = app_rig();
    set_speaker(&mut rig, OPEN);
    set_playing(&rig, "com.example.browser", true);
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.hardware_target.as_deref(), Some(browser.as_str()));
    set_speaker(&mut rig, OutputLevel { volume: 0.3, muted: false });
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.3);
    assert_eq!(rig.state.channel(&browser).unwrap().sends.personal.volume, 1.0);
}

#[test]
fn the_personal_master_is_written_to_the_headphones() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.3 });
    rig.refresh();
    assert_eq!(speaker_level(&rig).volume, 0.3);
}

#[test]
fn headphones_that_round_the_volume_do_not_bounce_it_back() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.503 });
    rig.refresh();
    assert_eq!(speaker_level(&rig).volume, 0.5);
    let before = writes(&rig);
    rig.refresh();
    rig.refresh();
    assert_eq!(writes(&rig), before);
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.503);
}

#[test]
fn a_swipe_wins_over_a_stale_wish_for_the_headphones() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.6 });
    rig.world.lock().unwrap().levels.insert("speaker".to_string(), OutputLevel { volume: 0.9, muted: false });
    apply(&mut rig.state, Command::SetMixVolume { mix: MixId::Personal, volume: 0.2 }).unwrap();
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.9);
    assert_eq!(speaker_level(&rig).volume, 0.9);
}

#[test]
fn a_new_personal_device_gets_the_model_level_and_the_old_one_does_not_leak() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.6 });
    add_device(&rig.world, "buds", "Buds", Direction::Output);
    rig.world.lock().unwrap().levels.insert("buds".to_string(), OutputLevel { volume: 0.2, muted: false });
    rig.refresh();
    // The old device moves just as the user picks the new one.
    rig.world.lock().unwrap().levels.insert("speaker".to_string(), OutputLevel { volume: 0.8, muted: false });
    rig.run(Command::SelectDevice { role: model::DeviceRole::PersonalOutput, uid: "buds".into() });
    rig.refresh();
    assert_eq!(rig.state.selection.personal_output_uid.as_deref(), Some("buds"));
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.6);
    assert_eq!(rig.world.lock().unwrap().levels["buds"].volume, 0.6);

    rig.world.lock().unwrap().levels.insert("buds".to_string(), OutputLevel { volume: 0.4, muted: false });
    rig.refresh();
    rig.refresh();
    assert_eq!(rig.state.mix(MixId::Personal).volume, 0.4, "the new device is followed");
}

#[test]
fn a_device_without_a_volume_control_keeps_the_software_master() {
    let mut rig = volume_rig(OPEN);
    rig.world.lock().unwrap().levels.remove("speaker");
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.5 });
    let (_, half) = rig.pump(&["mic"], 30);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 1.0 });
    let (_, full) = rig.pump(&["mic"], 30);
    assert!(peak(&half) > 0.0 && peak(&half) < peak(&full) * 0.9, "the master is applied in software");
}

#[test]
fn the_engine_does_not_apply_the_master_again_when_the_device_has_it() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.5 });
    let (_, half) = rig.pump(&["mic"], 30);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 1.0 });
    let (_, full) = rig.pump(&["mic"], 30);
    assert!(peak(&full) > 0.1);
    assert!(peak(&half) > peak(&full) * 0.95, "the device carries the volume");

    rig.run(Command::SetMixMute { mix: MixId::Personal, muted: true });
    let (_, muted) = rig.pump(&["mic"], 30);
    assert_eq!(peak(&muted), 0.0, "the mute stays in software");
    assert!(!speaker_level(&rig).muted, "the device's own mute is left alone");
}

#[test]
fn the_listened_mix_is_not_attenuated_twice_either() {
    let mut rig = headphone_rig(OPEN);
    rig.run(Command::SetListen { listen: model::Listen::Chat });
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 0.5 });
    let (_, half) = rig.pump(&["mic"], 30);
    rig.run(Command::SetMixVolume { mix: MixId::Personal, volume: 1.0 });
    let (_, full) = rig.pump(&["mic"], 30);
    assert!(peak(&full) > 0.1);
    assert!(peak(&half) > peak(&full) * 0.95);
}
