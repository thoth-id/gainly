//! What a feature gives the control thread, and what the thread gives back (ADR-0033).

use std::any::Any;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

use api::Request;
use audio::engine::Shared;
use audio::noise::NoiseStatus;
use model::{Command, Meters, State};

use crate::control_thread::{Message, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    /// Stable across releases, like `builtin.soundboard`.
    pub id: &'static str,
    pub version: &'static str,
    /// Short names for what the feature offers, like `pause-media`.
    pub capabilities: &'static [&'static str],
}

/// How a feature's worker threads and API callbacks reach the control thread. A report sent here
/// arrives in `Feature::on_report` of the feature with the same id, in order with everything else.
#[derive(Clone)]
pub struct Mailbox {
    to: &'static str,
    messages: Sender<Message>,
}

impl Mailbox {
    pub fn new(messages: Sender<Message>, to: &'static str) -> Mailbox {
        Mailbox { to, messages }
    }

    pub fn send<R: Any + Send>(&self, report: R) -> bool {
        self.messages.send(Message::Feature { to: self.to, report: Box::new(report) }).is_ok()
    }

    pub fn callback<T: 'static, R: Any + Send>(&self, wrap: fn(T) -> R) -> Box<dyn Fn(T) + Send + Sync> {
        let mailbox = self.clone();
        Box::new(move |value| {
            mailbox.send(wrap(value));
        })
    }
}

/// Takes a report of type `T` out of the box, or hands the box back for another type to try.
pub fn downcast_report<T: Any>(report: Box<dyn Any + Send>) -> Result<T, Box<dyn Any + Send>> {
    report.downcast::<T>().map(|report| *report)
}

pub fn warn_unexpected_report(feature: &str, expected: &str) {
    tracing::warn!(feature, expected, "dropping a report of an unexpected type");
}

pub fn take_report<T: Any>(feature: &str, report: Box<dyn Any + Send>) -> Option<T> {
    match downcast_report::<T>(report) {
        Ok(report) => Some(report),
        Err(_) => {
            warn_unexpected_report(feature, std::any::type_name::<T>());
            None
        }
    }
}

/// What a hook may read and change: the model, the audio engine and the publishing of changes.
/// A hook that changes the model outside a command copies the state first and calls `commit`
/// with the copy. Hooks of a command only change the state: the thread commits afterwards.
pub struct Context<'a> {
    session: &'a mut Session,
}

impl<'a> Context<'a> {
    pub(crate) fn new(session: &'a mut Session) -> Context<'a> {
        Context { session }
    }

    pub fn state(&self) -> &State {
        &self.session.state
    }

    pub fn state_mut(&mut self) -> &mut State {
        &mut self.session.state
    }

    pub fn shared(&self) -> Option<&Arc<Shared>> {
        self.session.runtime.shared()
    }

    /// Turns noise suppression on the mic on or off and sets its strength, 0 to 1 (ADR-0040).
    pub fn set_mic_noise_suppression(&mut self, enabled: bool, strength: f32) {
        self.session.runtime.set_mic_noise_suppression(enabled, strength);
    }

    /// None while there is no audio engine.
    pub fn mic_noise_status(&self) -> Option<NoiseStatus> {
        self.session.runtime.mic_noise_status()
    }

    pub fn chat_in_use(&self) -> bool {
        self.session.runtime.chat_in_use()
    }

    pub fn commit(&mut self, before: &State) {
        self.session.commit(before);
    }

    /// Pushes mutes changed outside a command to the engine: parameters only, unless a channel
    /// must open or close its source. `before` is the state those changes started from.
    pub fn sync_audio(&mut self, before: &State) {
        self.session.sync_audio(before);
    }
}

/// A feature of the app. The control thread calls it where its code ran before the registry:
/// all hooks run on the control thread, in the order the features were registered.
pub trait Feature: Send {
    fn descriptor(&self) -> Descriptor;

    /// True for the commands this feature handles that need no audio device work. Any command
    /// that no feature claims goes through the audio path.
    fn params_only(&self, _command: &Command) -> bool {
        false
    }

    fn start(&mut self, _ctx: &mut Context) {}

    /// After the model accepted a command, in registration order, up to and including the first
    /// hook that fails: its error becomes the command's result. Every feature sees every command.
    fn after_command(&mut self, _ctx: &mut Context, _request: &Request, _before: &State) -> Result<(), String> {
        Ok(())
    }

    fn on_report(&mut self, _ctx: &mut Context, _report: Box<dyn Any + Send>) {}

    /// About 30 times a second, after the meters were read and before they are published.
    fn tick(&mut self, _ctx: &mut Context, _now: Instant, _meters: &mut Meters) {}

    fn after_audio(&mut self, _ctx: &mut Context, _now: Instant) {}

    fn connection_closed(&mut self, _ctx: &mut Context, _connection: u64) {}

    fn stop(&mut self, _ctx: &mut Context) {}
}
