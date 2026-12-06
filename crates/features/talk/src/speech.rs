//! The "you're muted" check (ADR-0030): the mic hears speech that nobody in the call gets.

use std::time::{Duration, Instant};

/// Mic peak, pre-fader, that counts as speech.
const THRESHOLD_DB: f32 = -40.0;
/// Speech must last this long before it is reported, so a cough or a click is not.
const ATTACK: Duration = Duration::from_millis(300);
/// The report stays this long after the speech stops.
const RELEASE: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct SpeechDetector {
    loud_since: Option<Instant>,
    quiet_since: Option<Instant>,
    muted: bool,
}

impl SpeechDetector {
    /// `eligible` is true while the speech would go unheard: a call is on and the mic is
    /// silent in the chat mix. Returns whether to tell the user they are muted.
    pub fn update(&mut self, now: Instant, peak_db: f32, eligible: bool) -> bool {
        if !eligible {
            *self = SpeechDetector::default();
            return false;
        }
        if peak_db > THRESHOLD_DB {
            self.quiet_since = None;
            let since = *self.loud_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= ATTACK {
                self.muted = true;
            }
        } else {
            self.loud_since = None;
            if self.muted && now.saturating_duration_since(*self.quiet_since.get_or_insert(now)) >= RELEASE {
                self.muted = false;
                self.quiet_since = None;
            }
        }
        self.muted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: f32 = -20.0;
    const QUIET: f32 = -60.0;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn speech_must_last_300_ms() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        assert!(!detector.update(t0, LOUD, true));
        assert!(!detector.update(t0 + ms(299), LOUD, true));
        assert!(detector.update(t0 + ms(300), LOUD, true));
    }

    #[test]
    fn a_short_burst_does_not_count() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        detector.update(t0, LOUD, true);
        detector.update(t0 + ms(200), QUIET, true);
        assert!(!detector.update(t0 + ms(400), LOUD, true));
        assert!(!detector.update(t0 + ms(600), LOUD, true));
        assert!(detector.update(t0 + ms(700), LOUD, true));
    }

    #[test]
    fn the_flag_stays_one_second_after_the_speech_stops() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        detector.update(t0, LOUD, true);
        assert!(detector.update(t0 + ms(300), LOUD, true));
        assert!(detector.update(t0 + ms(400), QUIET, true));
        assert!(detector.update(t0 + ms(1399), QUIET, true));
        assert!(!detector.update(t0 + ms(1400), QUIET, true));
    }

    #[test]
    fn speech_again_inside_the_hold_keeps_the_flag() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        detector.update(t0, LOUD, true);
        detector.update(t0 + ms(300), LOUD, true);
        detector.update(t0 + ms(400), QUIET, true);
        assert!(detector.update(t0 + ms(1000), LOUD, true));
        detector.update(t0 + ms(1100), QUIET, true);
        assert!(detector.update(t0 + ms(2000), QUIET, true), "the hold restarts after the new speech");
        assert!(!detector.update(t0 + ms(2100), QUIET, true));
    }

    #[test]
    fn not_eligible_clears_everything() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        detector.update(t0, LOUD, true);
        assert!(detector.update(t0 + ms(300), LOUD, true));
        assert!(!detector.update(t0 + ms(350), LOUD, false));
        assert!(!detector.update(t0 + ms(400), LOUD, true), "the 300 ms start over");
    }

    #[test]
    fn the_threshold_is_minus_40_dbfs() {
        let t0 = Instant::now();
        let mut detector = SpeechDetector::default();
        detector.update(t0, -40.0, true);
        assert!(!detector.update(t0 + ms(500), -40.0, true));
        detector.update(t0 + ms(600), -39.9, true);
        assert!(detector.update(t0 + ms(900), -39.9, true));
    }
}
