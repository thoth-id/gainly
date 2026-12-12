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

fn pump_until(rig: &Rig, state: NoiseState) -> audio::noise::NoiseStatus {
    let started = Instant::now();
    loop {
        rig.pump(&["mic"], 4);
        let status = rig.runtime.mic_noise_status().expect("an engine");
        if status.state == state {
            return status;
        }
        assert!(started.elapsed() < Duration::from_secs(5), "still {:?}", status.state);
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_runtime_turns_mic_noise_suppression_on_and_off_and_reports_it() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    rig.runtime.use_denoiser(silence());
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    assert_eq!(rig.runtime.mic_noise_status().expect("an engine").state, NoiseState::Off);

    rig.runtime.set_mic_noise_suppression(true, 0.5);
    let status = pump_until(&rig, NoiseState::Active);
    assert_eq!(status.delay_frames as usize, audio::noise::delay_frames(HOP, HOP, FRAMES));

    rig.runtime.set_mic_noise_suppression(false, 0.5);
    let status = pump_until(&rig, NoiseState::Off);
    assert_eq!(status.delay_frames, 0);
}

#[test]
fn the_wish_is_applied_again_when_the_params_are_refreshed() {
    let mut rig = quiet_mic_rig(CAPTURE_HOLD);
    rig.runtime.use_denoiser(silence());
    set_in_use(&rig, &chat_uid(&rig), true);
    rig.refresh();
    rig.runtime.set_mic_noise_suppression(true, 1.0);
    pump_until(&rig, NoiseState::Active);
    rig.runtime.apply_params(&rig.state);
    assert_eq!(rig.runtime.mic_noise_status().expect("an engine").state, NoiseState::Active);
}
