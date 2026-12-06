const FADER_TOP_DB: f32 = 0.0;
const FADER_FLOOR_DB: f32 = -60.0;
/// Fader positions below this fade linearly to silence so the bottom of the travel is a true zero.
const FADER_SILENCE_BELOW: f32 = 0.02;

/// Maps a UI volume (0.0 to 1.0) to a linear gain. The taper is linear in dB between
/// -60 dB and 0 dB, like a console fader (0.5 is -30 dB, 0.8 is -12 dB), with a short linear
/// fade to silence under 0.02 so 0.0 is exactly zero.
pub fn volume_to_gain(volume: f32) -> f32 {
    if !volume.is_finite() || volume <= 0.0 {
        return 0.0;
    }
    let volume = volume.min(1.0);
    let db = FADER_FLOOR_DB + (FADER_TOP_DB - FADER_FLOOR_DB) * volume;
    let gain = 10.0_f32.powf(db / 20.0);
    if volume < FADER_SILENCE_BELOW { gain * volume / FADER_SILENCE_BELOW } else { gain }
}

/// Peak level in dBFS, with silence (and anything below) reported as the -120 floor.
pub fn to_dbfs(peak: f32) -> f32 {
    if peak <= 1e-6 { -120.0 } else { (20.0 * peak.log10()).max(-120.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taper_endpoints_and_midpoint() {
        assert_eq!(volume_to_gain(0.0), 0.0);
        assert!((volume_to_gain(1.0) - 1.0).abs() < 1e-6);
        assert!((to_dbfs(volume_to_gain(0.5)) + 30.0).abs() < 0.01);
        assert_eq!(volume_to_gain(f32::NAN), 0.0);
        assert!((volume_to_gain(7.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn taper_is_monotonic() {
        let mut previous = -1.0;
        for step in 0..=1000 {
            let gain = volume_to_gain(step as f32 / 1000.0);
            assert!(gain >= previous);
            previous = gain;
        }
    }

    #[test]
    fn dbfs_floor() {
        assert_eq!(to_dbfs(0.0), -120.0);
        assert!((to_dbfs(1.0)).abs() < 1e-6);
    }
}
