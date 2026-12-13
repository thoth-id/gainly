//! The control thread owns the model. Commands, device and process notifications and power
//! events all arrive here as messages; every change is applied in order, pushed to the engine
//! and published once. It never calls the platform's device or capture functions: those run on
//! the device worker and the video worker, whose results are picked up on each tick.

use std::any::Any;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use api::{CoreHandle, ImageUpload, Request, SoundUpload};
use model::{Command, State, StateStore, apply};
use platform::{PowerEvent, Subscription};
use tokio::sync::oneshot;

use crate::feature::{Context, Descriptor, Feature};
use crate::runtime::{AudioRuntime, Hang};

/// Meters go out at about 30 Hz.
const TICK: Duration = Duration::from_millis(33);
/// The device and app lists are re-read this often even without notifications.
const REFRESH_EVERY: Duration = Duration::from_secs(2);
/// A change is written to disk once the model has been quiet for this long.
const SAVE_AFTER: Duration = Duration::from_millis(400);
const SAVE_RETRY: Duration = Duration::from_secs(5);
const BRIDGE_LOG_EVERY: Duration = Duration::from_secs(10);
/// The first published state waits this long for the worker's first findings.
pub const STARTUP_WAIT: Duration = Duration::from_secs(3);
pub enum Message {
    Command(Request),
    Refresh,
    Power(PowerEvent),
    Disconnected(u64),
    /// A report for the feature with this id, sent through its `Mailbox`.
    Feature { to: &'static str, report: Box<dyn Any + Send> },
    Shutdown,
}

/// Commands of audio routing that need no audio device work: gains, names and looks.
fn params_only(command: &Command) -> bool {
    matches!(
        command,
        Command::SetVolume { .. }
            | Command::AdjustVolume { .. }
            | Command::SetMute { .. }
            | Command::SetMixVolume { .. }
            | Command::SetMixMute { .. }
            | Command::SetMixHidden { .. }
            | Command::SetDialMix { .. }
            | Command::SetListen { .. }
            | Command::RenameChannel { .. }
            | Command::SetChannelAppearance { .. }
            | Command::SetDeviceIcon { .. }
            | Command::SetMixAppearance { .. }
            | Command::SetNoiseSuppression { .. }
            | Command::SetMicGain { .. }
            | Command::AddEffect { .. }
            | Command::RemoveEffect { .. }
            | Command::MoveEffect { .. }
            | Command::SetEffect { .. }
    )
}

/// The model, the audio runtime and what it takes to publish and save a change. Features reach it
/// through `Context`.
pub(crate) struct Session {
    pub(crate) state: State,
    pub(crate) runtime: AudioRuntime,
    store: StateStore,
    core: CoreHandle,
    saved: Option<String>,
    dirty_since: Option<Instant>,
    last_refresh: Instant,
}

impl Session {
    pub(crate) fn commit(&mut self, before: &State) {
        if self.state == *before {
            return;
        }
        self.state.revision += 1;
        self.core.publish_state(self.state.clone());
        match StateStore::snapshot(&self.state) {
            Ok(json) if self.saved.as_deref() != Some(json.as_str()) => {
                self.dirty_since.get_or_insert_with(Instant::now);
            }
            Ok(_) => self.dirty_since = None,
            Err(error) => tracing::error!(%error, "cannot serialize the state"),
        }
    }

    /// Pushes changes made outside a command: parameters only, unless a channel must open or
    /// close its source.
    pub(crate) fn sync_audio(&mut self, before: &State) {
        if AudioRuntime::current_wishes(before) == AudioRuntime::current_wishes(&self.state) {
            self.runtime.apply_params(&self.state);
        } else {
            self.runtime.refresh(&mut self.state);
            self.last_refresh = Instant::now();
        }
    }

    fn save(&mut self, now: Instant) {
        let json = match StateStore::snapshot(&self.state) {
            Ok(json) => json,
            Err(error) => {
                tracing::error!(%error, "cannot serialize the state");
                self.dirty_since = None;
                return;
            }
        };
        match self.store.save(&json) {
            Ok(()) => {
                self.saved = Some(json);
                self.dirty_since = None;
            }
            Err(error) => {
                tracing::error!(%error, "cannot save the state");
                self.dirty_since = Some(now + SAVE_RETRY - SAVE_AFTER);
            }
        }
    }

    fn flush(&mut self) {
        if self.dirty_since.is_some() {
            self.save(Instant::now());
        }
    }
}

struct Slot {
    descriptor: Descriptor,
    feature: Box<dyn Feature>,
}

pub struct Control {
    session: Session,
    features: Vec<Slot>,
    last_bridge_log: Instant,
    /// Between the system going to sleep and waking up: nothing is rebuilt.
    asleep: bool,
    _subscriptions: Vec<Box<dyn Subscription>>,
    /// Called once, after the state is saved, when the device worker hangs (ADR-0028). Without it a hang is only reported.
    on_hang: Option<Box<dyn Fn(&Hang) + Send>>,
    hung: bool,
}

/// Answers an upload nobody can take, so the API does not wait for a reply that never comes.
fn refuse_upload(report: Box<dyn Any + Send>) {
    let report = match report.downcast::<ImageUpload>() {
        Ok(upload) => {
            let _ = upload.reply.send(Err("video is not available".to_string()));
            return;
        }
        Err(report) => report,
    };
    if let Ok(upload) = report.downcast::<SoundUpload>() {
        let _ = upload.reply.send(Err("sounds are not available".to_string()));
    }
}

pub fn submitter(messages: Sender<Message>) -> api::Submit {
    Box::new(move |request| {
        let _ = messages.send(Message::Command(request));
    })
}

pub fn connection_closed(messages: Sender<Message>) -> api::ConnectionClosed {
    Box::new(move |connection| {
        let _ = messages.send(Message::Disconnected(connection));
    })
}

impl Control {
    /// Does the first full pass, so the first published state is already complete.
    pub fn new(
        mut state: State,
        mut runtime: AudioRuntime,
        store: StateStore,
        core: CoreHandle,
        subscriptions: Vec<Box<dyn Subscription>>,
    ) -> Control {
        runtime.refresh(&mut state);
        if !runtime.wait_settled(STARTUP_WAIT) {
            tracing::warn!("audio devices are slow to answer, starting without them");
        }
        if runtime.sync_state(&mut state) {
            runtime.refresh(&mut state);
            runtime.wait_settled(STARTUP_WAIT);
            runtime.sync_state(&mut state);
        }
        state.revision = 1;
        core.publish_state(state.clone());
        let saved = StateStore::snapshot(&state).ok();
        Control {
            session: Session { state, runtime, store, core, saved, dirty_since: None, last_refresh: Instant::now() },
            features: Vec::new(),
            last_bridge_log: Instant::now(),
            asleep: false,
            _subscriptions: subscriptions,
            on_hang: None,
            hung: false,
        }
    }

    /// What to do when the device worker hangs. The process uses it to exit without touching the audio system.
    pub fn with_hang_handler(mut self, handler: impl Fn(&Hang) + Send + 'static) -> Control {
        self.on_hang = Some(Box::new(handler));
        self
    }

    /// Adds a feature and starts it. Hooks run in the order the features were registered.
    pub fn register(mut self, mut feature: impl Feature + 'static) -> Control {
        let descriptor = feature.descriptor();
        assert!(self.features.iter().all(|slot| slot.descriptor.id != descriptor.id), "feature {} is registered twice", descriptor.id);
        feature.start(&mut Context::new(&mut self.session));
        self.features.push(Slot { descriptor, feature: Box::new(feature) });
        self
    }

    pub fn spawn(self, messages: mpsc::Receiver<Message>) -> std::io::Result<JoinHandle<()>> {
        thread::Builder::new().name("control".to_string()).spawn(move || self.run(messages))
    }

    fn run(mut self, messages: mpsc::Receiver<Message>) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match messages.recv_timeout(wait) {
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Message::Refresh) => {
                    // Wakes come in bursts (an app opening many streams); one refresh covers them.
                    let mut next = None;
                    while let Ok(message) = messages.try_recv() {
                        if !matches!(message, Message::Refresh) {
                            next = Some(message);
                            break;
                        }
                    }
                    self.refresh();
                    match next {
                        Some(Message::Shutdown) => break,
                        Some(message) => self.handle(message),
                        None => {}
                    }
                }
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            if now >= next_tick {
                self.tick(now);
                next_tick = (next_tick + TICK).max(now);
            }
        }
        for slot in &mut self.features {
            slot.feature.stop(&mut Context::new(&mut self.session));
        }
        self.session.flush();
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Command(request) => {
                let before = self.session.state.clone();
                let mut result = apply(&mut self.session.state, request.command.clone()).map_err(|e| e.to_string());
                if let (Command::ConnectDevice { uid }, true) = (&request.command, result.is_ok()) {
                    self.connect_device(uid, request.reply);
                    return;
                }
                if result.is_ok() {
                    for slot in &mut self.features {
                        if result.is_err() {
                            break;
                        }
                        result = slot.feature.after_command(&mut Context::new(&mut self.session), &request, &before);
                    }
                }
                if result.is_ok() {
                    let params_only = self.params_only(&request.command);
                    let session = &mut self.session;
                    let wishes_kept = AudioRuntime::current_wishes(&before) == AudioRuntime::current_wishes(&session.state);
                    if params_only && wishes_kept {
                        session.runtime.apply_params(&session.state);
                    } else {
                        session.runtime.refresh(&mut session.state);
                        session.last_refresh = Instant::now();
                    }
                }
                self.session.commit(&before);
                let _ = request.reply.send(result);
            }
            Message::Feature { to, report } => {
                match self.features.iter_mut().find(|slot| slot.descriptor.id == to) {
                    Some(slot) => slot.feature.on_report(&mut Context::new(&mut self.session), report),
                    None => {
                        tracing::warn!(feature = to, "no registered feature has this id, dropping its report");
                        refuse_upload(report);
                    }
                }
            }
            Message::Refresh => self.refresh(),
            Message::Power(PowerEvent::WillSleep) => {
                tracing::info!("system going to sleep, releasing devices and taps");
                self.asleep = true;
                self.session.runtime.suspend();
            }
            Message::Power(PowerEvent::DidWake) => {
                tracing::info!("system woke up, rebuilding bridges");
                self.asleep = false;
                self.refresh();
            }
            Message::Disconnected(id) => {
                for slot in &mut self.features {
                    slot.feature.connection_closed(&mut Context::new(&mut self.session), id);
                }
            }
            Message::Shutdown => {}
        }
    }

    fn params_only(&self, command: &Command) -> bool {
        params_only(command) || self.features.iter().any(|slot| slot.feature.params_only(command))
    }

    /// Starts connecting a paired Bluetooth device. The reply goes out when the connection ends, so
    /// a client can show it as pending.
    fn connect_device(&mut self, uid: &str, reply: oneshot::Sender<Result<(), String>>) {
        let address = self.session.state.devices.info.get(uid).and_then(|i| i.bluetooth.as_ref()).map(|b| b.address.clone());
        match address {
            Some(address) => self.session.runtime.connect_bluetooth(address, move |result| {
                let _ = reply.send(result);
            }),
            None => {
                let _ = reply.send(Err(format!("not a paired Bluetooth device: {uid}")));
            }
        }
    }

    fn refresh(&mut self) {
        if self.asleep {
            return;
        }
        let before = self.session.state.clone();
        self.session.runtime.refresh(&mut self.session.state);
        self.session.last_refresh = Instant::now();
        self.session.commit(&before);
    }

    fn tick(&mut self, now: Instant) {
        let mut meters = self.session.runtime.read_meters(&self.session.state);
        for slot in &mut self.features {
            slot.feature.tick(&mut Context::new(&mut self.session), now, &mut meters);
        }
        self.session.core.publish_meters(meters);
        let stuck_changed = self.session.runtime.watchdog_changed();
        self.check_hang();
        if self.session.runtime.drain() || stuck_changed {
            let before = self.session.state.clone();
            let switched = self.session.runtime.sync_state(&mut self.session.state);
            self.session.commit(&before);
            if switched {
                self.refresh();
            }
        }
        for slot in &mut self.features {
            slot.feature.after_audio(&mut Context::new(&mut self.session), now);
        }
        if now.duration_since(self.session.last_refresh) >= REFRESH_EVERY {
            self.refresh();
        }
        if self.session.dirty_since.is_some_and(|since| now.duration_since(since) >= SAVE_AFTER) {
            self.session.save(now);
        }
        if now.duration_since(self.last_bridge_log) >= BRIDGE_LOG_EVERY {
            self.last_bridge_log = now;
            for line in self.session.runtime.describe_bridges() {
                tracing::debug!("{line}");
            }
        }
    }

    fn check_hang(&mut self) {
        if self.hung || self.on_hang.is_none() {
            return;
        }
        let Some(hang) = self.session.runtime.hung() else { return };
        tracing::error!(
            operation = %hang.operation,
            waited_secs = hang.waited.as_secs(),
            "device worker hung, exiting so the app is started again"
        );
        self.hung = true;
        self.session.flush();
        if let Some(handler) = &self.on_hang {
            handler(&hang);
        }
    }
}

/// Creates the subscriptions that wake the control thread: device list, process list and which
/// processes play sound, the system sounds device, power. The use of the virtual devices by other
/// apps is followed by the device worker, which has to listen again when their IDs change.
pub fn subscribe(
    platform: &crate::platform::Platform,
    messages: &Sender<Message>,
) -> Vec<Box<dyn Subscription>> {
    let mut subscriptions: Vec<Box<dyn Subscription>> = Vec::new();
    let wake = |messages: &Sender<Message>| -> platform::Notify {
        let messages = messages.clone();
        Arc::new(move || {
            let _ = messages.send(Message::Refresh);
        })
    };
    match platform.devices.watch(wake(messages)) {
        Ok(subscription) => subscriptions.push(subscription),
        Err(error) => tracing::warn!(%error, "cannot watch devices"),
    }
    match platform.devices.watch_system_sounds_device(wake(messages)) {
        Ok(subscription) => subscriptions.push(subscription),
        Err(error) => tracing::warn!(%error, "cannot watch the system sounds device"),
    }
    match platform.apps.watch(wake(messages)) {
        Ok(subscription) => subscriptions.push(subscription),
        Err(error) => tracing::warn!(%error, "cannot watch audio processes"),
    }
    let power = messages.clone();
    match platform.system.watch_power(Arc::new(move |event| {
        let _ = power.send(Message::Power(event));
    })) {
        Ok(subscription) => subscriptions.push(subscription),
        Err(error) => tracing::warn!(%error, "cannot watch sleep and wake"),
    }
    subscriptions
}
