//! Talk, push-to-talk and Privacy (ADR-0030): who owns the talk, how long the open mixes stay
//! open after it ends, the end of a call and the "you're muted" check. The gates themselves are
//! part of the audio runtime; this feature changes the model and pushes the result to the engine.

mod speech;

use std::time::{Duration, Instant};

use control::demand::{CAPTURE_HOLD, Hold};
use control::{Context, Descriptor, Feature, Request};
use model::{Command, MIC_CHANNEL_ID, Meters, MixId, State};

use crate::speech::SpeechDetector;

pub const ID: &str = "builtin.talk";

/// A talk that ended keeps its `open` mixes open this long (ADR-0030), so the end of a word is not cut.
const RELEASE_HOLD: Duration = Duration::from_millis(200);

pub struct Talk {
    /// The WebSocket connection whose talk is in progress. None for a talk started over HTTP.
    owner: Option<u64>,
    release_at: Option<Instant>,
    speech: SpeechDetector,
    /// Open while Virtual Chat is in use, with the same hold the mic has (ADR-0018).
    call: Hold,
}

impl Default for Talk {
    fn default() -> Talk {
        Talk::with_call_hold(CAPTURE_HOLD)
    }
}

impl Talk {
    /// How long Virtual Chat must stay unused before the call counts as ended.
    pub fn with_call_hold(hold: Duration) -> Talk {
        Talk { owner: None, release_at: None, speech: SpeechDetector::default(), call: Hold::new(hold) }
    }

    fn track_release(&mut self, state: &State) {
        if state.talk.held.is_empty() {
            self.release_at = None;
        } else if self.release_at.is_none() {
            self.release_at = Some(Instant::now() + RELEASE_HOLD);
        }
    }

    fn end_and_apply(&mut self, ctx: &mut Context) {
        let before = ctx.state().clone();
        self.owner = None;
        ctx.state_mut().talk.stops();
        self.track_release(ctx.state());
        ctx.sync_audio(&before);
        ctx.commit(&before);
    }
}

impl Feature for Talk {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["talk", "push-to-talk", "privacy", "muted-speech"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(
            command,
            Command::Talk { .. }
                | Command::StopTalk
                | Command::SetPushToTalk { .. }
                | Command::SetPrivacy { .. }
                | Command::SetPrivacyScene { .. }
        )
    }

    /// After a command the model accepted: who owns the talk, Privacy ending it, and when the
    /// release hold ends.
    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        match &request.command {
            Command::Talk { .. } => self.owner = request.owner,
            Command::StopTalk => self.owner = None,
            Command::SetPrivacy { enabled: true } => self.owner = None,
            _ => {}
        }
        self.track_release(ctx.state());
        Ok(())
    }

    /// Lets the release hold go, ends the talk with the call and looks for speech nobody hears.
    /// The state is copied only when something changes.
    fn tick(&mut self, ctx: &mut Context, now: Instant, meters: &mut Meters) {
        let release_due = self.release_at.is_some_and(|at| now >= at);
        let was_in_call = self.call.is_open();
        let chat_in_use = ctx.chat_in_use();
        let state = ctx.state();
        let call_ended = !self.call.update(now, chat_in_use) && was_in_call && state.talk.active.is_some();
        let peak = meters.channels.get(MIC_CHANNEL_ID).map_or(-120.0, |p| p[0].max(p[1]));
        let talking = state.talk.active.is_some() || !state.talk.held.is_empty();
        let eligible = !talking && chat_in_use && state.mic.active && state.mic_silent_in(MixId::Chat);
        let muted = self.speech.update(now, peak, eligible);
        if !release_due && !call_ended && muted == state.talk.muted_speech {
            return;
        }
        let before = state.clone();
        if release_due {
            self.release_at = None;
            ctx.state_mut().talk.held.clear();
        }
        if call_ended {
            self.owner = None;
            ctx.state_mut().talk.stops();
            self.track_release(ctx.state());
        }
        ctx.state_mut().talk.muted_speech = muted;
        if release_due || call_ended {
            ctx.sync_audio(&before);
        }
        ctx.commit(&before);
    }

    fn connection_closed(&mut self, ctx: &mut Context, connection: u64) {
        if self.owner == Some(connection) {
            self.end_and_apply(ctx);
        }
    }
}
