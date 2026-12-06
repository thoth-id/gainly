//! When the real mic, the system's and the apps' sound, and the video pipeline need to run
//! (ADR-0018, ADR-0019). Opening a source lights the system's mic or camera indicator, so each is
//! opened only while someone can use it.

use std::time::{Duration, Instant};

use model::CaptureReason;

/// A source stays open this long after the last need ends, so short gaps do not make it flap.
pub const CAPTURE_HOLD: Duration = Duration::from_secs(3);
/// Same for the video pipeline, whose cameras take a second to start again.
pub const VIDEO_HOLD: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wish {
    /// The manual switch. Only the Mic has one; the other channels are always enabled.
    pub enabled: bool,
    /// The send into the chat mix is on (not muted, volume above zero, the mix is audible).
    pub chat: bool,
    pub stream: bool,
    /// The send into the personal mix is on and a personal output is selected.
    pub personal: bool,
}

/// Which virtual devices another app is using.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeviceUse {
    pub chat: bool,
    pub stream: bool,
}

/// What must make sound before the channel's source is worth opening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The mic is a real device that always has sound to give.
    Always,
    VirtualOutput,
    VirtualAlerts,
    Apps(Vec<String>),
}

impl Wish {
    /// Whether anyone can hear the channel now. Whether a virtual device is in use only matters
    /// for the mixes that leave through one.
    pub fn reasons(&self, using: DeviceUse) -> Vec<CaptureReason> {
        if !self.enabled {
            return Vec::new();
        }
        let mut reasons = Vec::new();
        if self.chat && using.chat {
            reasons.push(CaptureReason::Chat);
        }
        if self.stream && using.stream {
            reasons.push(CaptureReason::Stream);
        }
        if self.personal {
            reasons.push(CaptureReason::Personal);
        }
        reasons
    }

    pub fn needs_use(&self) -> bool {
        self.enabled && (self.chat || self.stream)
    }

    /// True when some send could reach a listener, so the source is worth looking at.
    pub fn could_matter(&self) -> bool {
        self.enabled && (self.chat || self.stream || self.personal)
    }
}

/// One channel's rule for opening its source: someone can hear it and it makes sound. The same
/// rule and the same hold serve the Mic, System and every app.
#[derive(Debug)]
pub(crate) struct Gate {
    pub wish: Wish,
    pub source: Source,
    hold: Hold,
    reasons: Vec<CaptureReason>,
}

impl Gate {
    pub fn new(span: Duration) -> Gate {
        Gate { wish: Wish::default(), source: Source::Always, hold: Hold::new(span), reasons: Vec::new() }
    }

    /// Looks at the need now. `sounding` and `using` are only called when they can change the
    /// answer. Returns whether the source should be open.
    pub fn update(
        &mut self,
        now: Instant,
        sounding: impl FnOnce(&Source) -> bool,
        using: impl FnOnce() -> DeviceUse,
    ) -> bool {
        self.reasons = Vec::new();
        if !self.wish.enabled {
            self.hold.close();
            return false;
        }
        if self.wish.could_matter() && sounding(&self.source) {
            let using = if self.wish.needs_use() { using() } else { DeviceUse::default() };
            self.reasons = self.wish.reasons(using);
        }
        self.hold.update(now, !self.reasons.is_empty())
    }

    pub fn is_open(&self) -> bool {
        self.hold.is_open()
    }

    pub fn reasons(&self) -> &[CaptureReason] {
        &self.reasons
    }

    pub fn closes_at(&self) -> Option<Instant> {
        self.hold.closes_at()
    }
}

/// Opens at once when needed and closes only after `span` without a need.
#[derive(Debug)]
pub struct Hold {
    span: Duration,
    open: bool,
    quiet_since: Option<Instant>,
}

impl Hold {
    pub fn new(span: Duration) -> Hold {
        Hold { span, open: false, quiet_since: None }
    }

    pub fn update(&mut self, now: Instant, needed: bool) -> bool {
        if needed {
            self.open = true;
            self.quiet_since = None;
        } else if self.open && now.saturating_duration_since(*self.quiet_since.get_or_insert(now)) >= self.span {
            self.open = false;
            self.quiet_since = None;
        }
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
        self.quiet_since = None;
    }

    pub fn closes_at(&self) -> Option<Instant> {
        self.quiet_since.filter(|_| self.open).map(|since| since + self.span)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: Duration = Duration::from_secs(3);

    fn wish(chat: bool, stream: bool, personal: bool) -> Wish {
        Wish { enabled: true, chat, stream, personal }
    }

    #[test]
    fn chat_counts_only_while_an_app_uses_the_virtual_chat_device() {
        let idle = DeviceUse::default();
        let chat = DeviceUse { chat: true, stream: false };
        assert!(wish(true, true, false).reasons(idle).is_empty());
        assert_eq!(wish(true, true, false).reasons(chat), [CaptureReason::Chat]);
        assert!(wish(false, true, false).reasons(chat).is_empty(), "a muted chat send is not heard");
    }

    #[test]
    fn stream_and_personal_have_their_own_reasons() {
        let both = DeviceUse { chat: true, stream: true };
        assert_eq!(
            wish(true, true, true).reasons(both),
            [CaptureReason::Chat, CaptureReason::Stream, CaptureReason::Personal]
        );
        assert_eq!(wish(false, false, true).reasons(DeviceUse::default()), [CaptureReason::Personal]);
        assert_eq!(wish(false, true, false).reasons(DeviceUse { chat: false, stream: true }), [CaptureReason::Stream]);
    }

    #[test]
    fn the_manual_switch_wins_over_every_reason() {
        let off = Wish { enabled: false, ..wish(true, true, true) };
        assert!(off.reasons(DeviceUse { chat: true, stream: true }).is_empty());
        assert!(!off.needs_use());
        assert!(!off.could_matter());
    }

    #[test]
    fn the_hold_opens_at_once_and_closes_after_the_span() {
        let start = Instant::now();
        let mut hold = Hold::new(HOLD);
        assert!(!hold.update(start, false));
        assert!(hold.update(start, true));
        assert!(hold.update(start + Duration::from_secs(1), false), "held open");
        assert_eq!(hold.closes_at(), Some(start + Duration::from_secs(1) + HOLD));
        assert!(hold.update(start + Duration::from_secs(3), false));
        assert!(!hold.update(start + Duration::from_secs(4), false));
        assert_eq!(hold.closes_at(), None);
    }

    #[test]
    fn a_need_that_comes_back_restarts_the_hold() {
        let start = Instant::now();
        let mut hold = Hold::new(HOLD);
        hold.update(start, true);
        hold.update(start + Duration::from_secs(2), false);
        assert!(hold.update(start + Duration::from_secs(3), true));
        assert!(hold.update(start + Duration::from_secs(5), false), "the quiet time starts over");
        assert!(!hold.update(start + Duration::from_secs(8), false));
    }

    fn gate(wish: Wish, source: Source) -> Gate {
        Gate { wish, source, ..Gate::new(HOLD) }
    }

    #[test]
    fn a_silent_source_never_opens_the_gate() {
        let mut gate = gate(wish(false, false, true), Source::VirtualOutput);
        assert!(!gate.update(Instant::now(), |_| false, DeviceUse::default));
        assert!(gate.reasons().is_empty());
        assert!(gate.update(Instant::now(), |_| true, DeviceUse::default));
        assert_eq!(gate.reasons(), [CaptureReason::Personal]);
    }

    #[test]
    fn the_source_is_only_read_when_a_send_could_reach_a_listener() {
        let mut gate = gate(wish(false, false, false), Source::Apps(vec!["com.x".into()]));
        assert!(!gate.update(Instant::now(), |_| panic!("no send is on"), || panic!("no send is on")));
    }

    #[test]
    fn the_virtual_devices_are_only_read_for_chat_and_stream_sends() {
        let mut gate = gate(wish(false, false, true), Source::Always);
        assert!(gate.update(Instant::now(), |_| true, || panic!("only personal is on")));
    }

    #[test]
    fn a_gate_holds_after_the_sound_stops() {
        let start = Instant::now();
        let mut gate = gate(wish(false, false, true), Source::VirtualOutput);
        assert!(gate.update(start, |_| true, DeviceUse::default));
        assert!(gate.update(start + Duration::from_secs(1), |_| false, DeviceUse::default));
        assert!(gate.reasons().is_empty());
        assert!(!gate.update(start + Duration::from_secs(5), |_| false, DeviceUse::default));
    }
}
