//! Mic noise suppression as the runtime sets it on the engine (ADR-0040).

use std::thread;

use audio::denoiser::{Denoiser, DenoiserFactory};
use audio::noise::NoiseState;

use super::*;

const HOP: usize = 480;

struct Silence;

impl Denoiser for Silence {
    fn hop_size(&self) -> usize {
        HOP
    }

    fn latency_frames(&self) -> usize {
        HOP
    }

    fn set_strength(&mut self, _strength: f32) {}

    fn process(&mut self, _input: &[f32], output: &mut [f32]) -> Result<(), String> {
        output.fill(0.0);
        Ok(())
    }

    fn reset(&mut self) {}
}

fn silence() -> DenoiserFactory {
    Arc::new(|| Ok(Box::new(Silence) as Box<dyn Denoiser>))
}

fn mic_noise_id(rig: &Rig) -> String {
    let mic = rig.state.channel("mic").expect("the mic channel");
    mic.effects.iter().find(|e| e.kind == model::EffectKind::NoiseSuppression).expect("a noise suppression effect").id.clone()
}

fn pump_until(rig: &Rig, state: NoiseState) -> audio::noise::NoiseStatus {
    let id = mic_noise_id(rig);
    let started = Instant::now();
    loop {
        rig.pump(&["mic"], 4);
        let status = rig.runtime.noise_status(&id).expect("an insert");
        if status.state == state {
            return status;
        }
        assert!(started.elapsed() < Duration::from_secs(5), "still {:?}", status.state);
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_runtime_gives_the_effect_an_insert_turns_it_on_and_off_and_reports_it() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    rig.runtime.use_denoiser(silence());
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    let id = mic_noise_id(&rig);
    assert_eq!(rig.runtime.noise_status(&id).expect("an insert").state, NoiseState::Off);

    rig.run(Command::SetNoiseSuppression { enabled: Some(true), strength: Some(0.5) });
    let status = pump_until(&rig, NoiseState::Active);
    assert_eq!(status.delay_frames as usize, audio::noise::delay_frames(HOP, HOP, FRAMES));

    rig.run(Command::SetNoiseSuppression { enabled: Some(false), strength: None });
    let status = pump_until(&rig, NoiseState::Off);
    assert_eq!(status.delay_frames, 0);
}

#[test]
fn the_settings_are_applied_again_when_the_params_are_refreshed() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    rig.runtime.use_denoiser(silence());
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    rig.run(Command::SetNoiseSuppression { enabled: Some(true), strength: Some(1.0) });
    pump_until(&rig, NoiseState::Active);
    rig.runtime.apply_params(&rig.state);
    assert_eq!(rig.runtime.noise_status(&mic_noise_id(&rig)).expect("an insert").state, NoiseState::Active);
}

#[test]
fn a_removed_effect_gives_its_insert_back_and_a_new_one_can_use_it() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    rig.runtime.use_denoiser(silence());
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    let id = mic_noise_id(&rig);
    rig.run(Command::RemoveEffect { effect: id.clone() });
    assert!(rig.runtime.noise_status(&id).is_none());
    for channel in ["mic", "system", "alerts"] {
        rig.run(Command::AddEffect { channel: channel.to_string(), kind: model::EffectKind::NoiseSuppression, index: None });
    }
    let added: Vec<String> = rig.state.channels.iter().flat_map(|c| &c.effects).filter(|e| e.kind == model::EffectKind::NoiseSuppression).map(|e| e.id.clone()).collect();
    assert_eq!(added.len(), 3);
    assert!(added.iter().all(|id| rig.runtime.noise_status(id).is_some()), "all three inserts are in use");
}

#[test]
fn the_meters_carry_each_effect_by_id() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.run(Command::SetMicGain { db: Some(6.0), enabled: None });
    rig.refresh();
    rig.pump(&["mic"], 20);
    let meters = rig.runtime.read_meters(&rig.state);
    let mic = rig.state.channel("mic").unwrap();
    assert_eq!(meters.effects.len(), mic.effects.len());
    let gain = mic.effects.iter().find(|e| e.kind == model::EffectKind::Gain).unwrap();
    let published = meters.effects[&gain.id];
    assert!(published.limiter_reduction_db.is_some());
    assert!(published.peak[0] > -120.0, "{:?}", published.peak);
    assert!(meters.effects[&mic_noise_id(&rig)].limiter_reduction_db.is_none());
}
