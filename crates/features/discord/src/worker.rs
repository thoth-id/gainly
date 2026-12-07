//! The worker thread: keeps the connection to the Discord app, signs in, follows the voice
//! settings and applies the commands it is given. It is the only owner of the secret and tokens.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use branding::NONCE_PREFIX;
use model::DiscordStatus;
use serde_json::{Value, json};

use crate::ipc::{self, CLOSE, Connection, FRAME, HANDSHAKE, PING, PONG};
use crate::store::{self, Stored};
use crate::token::{self, Grant, TokenClient, TokenError};
use crate::voice::Voice;

const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];
pub const RETRY_EVERY: Duration = Duration::from_secs(5);
/// How long the loop waits for a frame before looking at its jobs again.
const POLL: Duration = Duration::from_millis(100);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// Discord's prompt waits for the user.
const PROMPT_WITHIN: Duration = Duration::from_secs(120);
/// A token that ends this soon is refreshed first.
const EXPIRY_MARGIN: u64 = 60;
/// How long `connectDiscord` stays in force while Discord is closed or a step fails.
pub const AUTHORIZE_FOR: Duration = Duration::from_secs(300);
const ASK_AGAIN: &str = "Connect to ask Discord for access";
const EVENT_VOICE: &str = "VOICE_SETTINGS_UPDATE";

pub enum Job {
    SetApp { client_id: String, client_secret: String },
    Connect,
    Devices { input: Option<String>, output: Option<String> },
    Mute(bool),
    Deaf(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    Status { status: DiscordStatus, message: Option<String> },
    Voice(Voice),
}

pub struct Settings {
    pub socket_dir: PathBuf,
    pub store_path: PathBuf,
    pub tokens: Box<dyn TokenClient>,
    pub retry: Duration,
    /// How long `connectDiscord` stays in force; see `AUTHORIZE_FOR`.
    pub authorize_for: Duration,
}

enum Stop {
    Lost(String),
    /// Something failed that may pass: try again later, showing the message.
    Failed(String),
    Cancelled,
    /// Discord has to be asked for access again, which only the user starts.
    Authorize(String),
}

enum RpcError {
    Lost(String),
    Cancelled,
    TimedOut,
    Remote { code: i64, message: String },
}

impl From<RpcError> for Stop {
    fn from(error: RpcError) -> Stop {
        match error {
            RpcError::Lost(why) => Stop::Lost(why),
            RpcError::Cancelled => Stop::Cancelled,
            RpcError::TimedOut => Stop::Failed("Discord did not answer".to_string()),
            RpcError::Remote { code, message } => Stop::Failed(format!("Discord refused: {message} ({code})")),
        }
    }
}

pub struct Worker {
    settings: Settings,
    jobs: Receiver<Job>,
    deferred: VecDeque<Job>,
    report: Box<dyn FnMut(Report) -> bool + Send>,
    stored: Option<Stored>,
    connection: Option<Connection>,
    voice: Voice,
    last: Option<(DiscordStatus, Option<String>)>,
    next_attempt: Instant,
    /// Set by `Connect`: until then a connection may show Discord's prompt. It ends when the
    /// tokens are in, the user refuses, the application changes or the time is up, so a prompt
    /// never shows hours after the click.
    authorize_until: Option<Instant>,
    /// The code Discord gave, kept until it is traded, so a network failure after the user
    /// approved does not ask them again.
    pending_code: Option<String>,
    /// Signing in needs the user: no retries until `Connect`.
    held: bool,
    nonce: u64,
}

impl Worker {
    pub fn new(settings: Settings, jobs: Receiver<Job>, report: impl FnMut(Report) -> bool + Send + 'static) -> Worker {
        let stored = store::load(&settings.store_path);
        Worker {
            settings,
            jobs,
            deferred: VecDeque::new(),
            report: Box::new(report),
            stored,
            connection: None,
            voice: Voice::default(),
            last: None,
            next_attempt: Instant::now(),
            authorize_until: None,
            pending_code: None,
            held: false,
            nonce: 0,
        }
    }

    pub fn run(mut self) {
        match &self.stored {
            None => self.status(DiscordStatus::Off, None),
            Some(stored) if !stored.has_tokens() => self.hold(ASK_AGAIN),
            Some(_) => self.status(DiscordStatus::Connecting, None),
        }
        loop {
            self.expire_authorize();
            while let Some(job) = self.deferred.pop_front() {
                self.job(job);
            }
            if self.connection.is_none() {
                match self.jobs.recv_timeout(POLL) {
                    Ok(job) => self.job(job),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            loop {
                match self.jobs.try_recv() {
                    Ok(job) => self.job(job),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            if self.connection.is_none() {
                if self.wants_connection() && Instant::now() >= self.next_attempt {
                    self.connect();
                }
            } else if let Err(why) = self.pump() {
                self.lose(why);
            }
        }
    }

    fn authorizing(&self) -> bool {
        self.authorize_until.is_some_and(|until| Instant::now() < until)
    }

    fn end_authorize(&mut self) {
        self.authorize_until = None;
        self.pending_code = None;
    }

    fn expire_authorize(&mut self) {
        if self.authorize_until.is_some() && !self.authorizing() {
            self.end_authorize();
            if self.connection.is_none() && self.stored.as_ref().is_some_and(|s| !s.has_tokens()) {
                self.hold(ASK_AGAIN);
            }
        }
    }

    fn wants_connection(&self) -> bool {
        !self.held && self.stored.as_ref().is_some_and(|s| s.has_tokens() || self.authorizing())
    }

    fn job(&mut self, job: Job) {
        match job {
            Job::SetApp { client_id, client_secret } => self.set_app(client_id.trim(), client_secret.trim()),
            Job::Connect => {
                if self.stored.is_some() {
                    self.end_authorize();
                    self.authorize_until = Some(Instant::now() + self.settings.authorize_for);
                    self.held = false;
                    self.drop_connection();
                    self.next_attempt = Instant::now();
                }
            }
            Job::Devices { input, output } => {
                if self.change(devices_args(input.as_deref(), output.as_deref())) {
                    if let Some(stored) = &mut self.stored {
                        stored.input = input.or(stored.input.take());
                        stored.output = output.or(stored.output.take());
                        self.save();
                    }
                }
            }
            Job::Mute(muted) => {
                self.change(json!({ "mute": muted }));
            }
            Job::Deaf(deafened) => {
                self.change(json!({ "deaf": deafened }));
            }
        }
    }

    fn set_app(&mut self, client_id: &str, client_secret: &str) {
        if self.stored.as_ref().is_some_and(|s| s.client_id == client_id && s.client_secret == client_secret) {
            return;
        }
        self.drop_connection();
        self.end_authorize();
        if client_id.is_empty() {
            store::remove(&self.settings.store_path);
            self.stored = None;
            self.held = false;
            self.status(DiscordStatus::Off, None);
        } else {
            self.stored = Some(Stored::new(client_id, client_secret));
            self.save();
            self.hold(ASK_AGAIN);
        }
    }

    fn save(&self) {
        if let Some(stored) = &self.stored {
            if let Err(e) = store::save(&self.settings.store_path, stored) {
                tracing::warn!("cannot save {}: {e}", store::FILE);
            }
        }
    }

    /// Sends a `SET_VOICE_SETTINGS` and takes the settings from the answer. True when Discord
    /// accepted it. A refusal stays a note on a connection that is still usable.
    fn change(&mut self, args: Value) -> bool {
        if self.connection.is_none() {
            return false;
        }
        match self.request("SET_VOICE_SETTINGS", args, None, ANSWER_WITHIN) {
            Ok(data) => {
                self.take_voice(&data);
                self.status(DiscordStatus::Connected, None);
                true
            }
            Err(RpcError::Lost(why)) => {
                self.lose(why);
                false
            }
            Err(error) => {
                if let Stop::Failed(why) = Stop::from(error) {
                    tracing::debug!(why, "discord refused a voice setting");
                    self.status(DiscordStatus::Connected, Some(why));
                }
                false
            }
        }
    }

    fn hold(&mut self, message: &str) {
        self.held = true;
        self.status(DiscordStatus::NeedsAuthorization, Some(message.to_string()));
    }

    fn lose(&mut self, why: String) {
        tracing::debug!(why, "discord connection lost");
        self.drop_connection();
        self.next_attempt = Instant::now() + self.settings.retry;
        self.status(DiscordStatus::Connecting, Some(why));
    }

    fn drop_connection(&mut self) {
        if let Some(mut connection) = self.connection.take() {
            let _ = connection.send(CLOSE, &json!({}));
        }
        if self.voice != Voice::default() {
            self.voice = Voice::default();
            self.send_report(Report::Voice(Voice::default()));
        }
    }

    fn status(&mut self, status: DiscordStatus, message: Option<String>) {
        let next = (status, message);
        if self.last.as_ref() != Some(&next) {
            self.last = Some(next.clone());
            self.send_report(Report::Status { status: next.0, message: next.1 });
        }
    }

    fn send_report(&mut self, report: Report) {
        (self.report)(report);
    }

    fn take_voice(&mut self, data: &Value) {
        let voice = self.voice.updated(data);
        if voice != self.voice {
            self.voice = voice.clone();
            self.send_report(Report::Voice(voice));
        }
    }

    fn connect(&mut self) {
        self.next_attempt = Instant::now() + self.settings.retry;
        match self.establish() {
            Ok(()) => {}
            Err(Stop::Lost(why)) => self.lose(why),
            Err(Stop::Failed(why)) => {
                tracing::debug!(why, "cannot connect to discord");
                self.drop_connection();
                self.status(DiscordStatus::Error, Some(why));
            }
            Err(Stop::Authorize(why)) => {
                self.drop_connection();
                self.end_authorize();
                self.hold(&why);
            }
            Err(Stop::Cancelled) => self.drop_connection(),
        }
    }

    fn establish(&mut self) -> Result<(), Stop> {
        let Some(client_id) = self.stored.as_ref().map(|s| s.client_id.clone()) else { return Ok(()) };
        if self.last.as_ref().is_none_or(|(status, _)| *status != DiscordStatus::Connecting) {
            self.status(DiscordStatus::Connecting, None);
        }
        let Some(connection) = Connection::open(&self.settings.socket_dir) else {
            return Err(Stop::Lost("Discord is not running".to_string()));
        };
        self.connection = Some(connection);
        self.handshake(&client_id)?;
        self.sign_in(&client_id)?;
        let data = self.request("GET_VOICE_SETTINGS", json!({}), None, ANSWER_WITHIN)?;
        self.take_voice(&data);
        self.request("SUBSCRIBE", json!({}), Some(EVENT_VOICE), ANSWER_WITHIN)?;
        self.apply_stored_devices()?;
        self.status(DiscordStatus::Connected, None);
        Ok(())
    }

    fn handshake(&mut self, client_id: &str) -> Result<(), Stop> {
        let connection = self.connection.as_mut().ok_or_else(|| Stop::Lost("not connected".to_string()))?;
        connection.send(HANDSHAKE, &json!({ "v": 1, "client_id": client_id })).map_err(Stop::Lost)?;
        let deadline = Instant::now() + ANSWER_WITHIN;
        while Instant::now() < deadline {
            let Some(frame) = connection.next_frame(POLL).map_err(Stop::Lost)? else { continue };
            match frame.op {
                CLOSE => return Err(Stop::Failed(close_reason(&frame.body))),
                PING => connection.send(PONG, &frame.body).map_err(Stop::Lost)?,
                FRAME if frame.body.get("evt").and_then(Value::as_str) == Some("READY") => return Ok(()),
                _ => {}
            }
        }
        Err(Stop::Failed("Discord did not answer".to_string()))
    }

    fn sign_in(&mut self, client_id: &str) -> Result<(), Stop> {
        let stored = self.stored.clone().ok_or_else(|| Stop::Failed("no application".to_string()))?;
        if self.authorizing() {
            let grant = self.ask_for_access(client_id, &stored.client_secret)?;
            self.keep(grant);
            self.end_authorize();
            return self.authenticate_stored().map_err(|e| match e {
                Stop::Failed(why) => Stop::Authorize(why),
                other => other,
            });
        }
        if !stored.has_tokens() {
            return Err(Stop::Authorize(ASK_AGAIN.to_string()));
        }
        if stored.access_token.is_none() || stored.expires_at <= now() + EXPIRY_MARGIN {
            self.refresh()?;
        }
        match self.authenticate_stored() {
            Err(Stop::Failed(_)) => {
                self.refresh()?;
                self.authenticate_stored().map_err(|e| match e {
                    Stop::Failed(_) => Stop::Authorize("Discord did not accept the stored access".to_string()),
                    other => other,
                })
            }
            result => result,
        }
    }

    /// `AUTHORIZE` shows Discord's prompt; the code it gives is traded for tokens. The code is
    /// kept until the trade works, so a failed call does not ask the user again.
    fn ask_for_access(&mut self, client_id: &str, client_secret: &str) -> Result<Grant, Stop> {
        let code = match self.pending_code.clone() {
            Some(code) => code,
            None => {
                self.status(DiscordStatus::Connecting, Some("Waiting for approval in Discord".to_string()));
                let args = json!({ "client_id": client_id, "scopes": SCOPES });
                let data = match self.request_while_waiting("AUTHORIZE", args) {
                    Ok(data) => data,
                    Err(RpcError::Remote { message, .. }) => return Err(Stop::Authorize(format!("Discord did not allow it: {message}"))),
                    Err(RpcError::TimedOut) => return Err(Stop::Authorize("Discord's prompt was not answered".to_string())),
                    Err(other) => return Err(other.into()),
                };
                let code = data.get("code").and_then(Value::as_str).ok_or_else(|| Stop::Failed("Discord gave no code".to_string()))?;
                self.pending_code = Some(code.to_string());
                code.to_string()
            }
        };
        token::exchange_code(self.settings.tokens.as_ref(), client_id, client_secret, &code, now()).map_err(|error| {
            if !matches!(error, TokenError::Unavailable(_)) {
                self.pending_code = None;
            }
            token_stop(error)
        })
    }

    fn refresh(&mut self) -> Result<(), Stop> {
        let stored = self.stored.clone().ok_or_else(|| Stop::Failed("no application".to_string()))?;
        let Some(refresh_token) = stored.refresh_token else {
            return Err(Stop::Authorize(ASK_AGAIN.to_string()));
        };
        match token::refresh(self.settings.tokens.as_ref(), &stored.client_id, &stored.client_secret, &refresh_token, now()) {
            Ok(grant) => {
                self.keep(grant);
                Ok(())
            }
            Err(TokenError::Rejected(why)) => {
                if let Some(stored) = &mut self.stored {
                    stored.clear_tokens();
                }
                self.save();
                Err(Stop::Authorize(format!("Discord no longer accepts the stored access: {why}")))
            }
            Err(error) => Err(token_stop(error)),
        }
    }

    fn keep(&mut self, grant: Grant) {
        if let Some(stored) = &mut self.stored {
            stored.access_token = Some(grant.access_token);
            stored.refresh_token = Some(grant.refresh_token);
            stored.expires_at = grant.expires_at;
        }
        self.save();
    }

    /// `Failed` when Discord refuses the access token.
    fn authenticate_stored(&mut self) -> Result<(), Stop> {
        let access = self.stored.as_ref().and_then(|s| s.access_token.clone()).ok_or_else(|| Stop::Failed("no access token".to_string()))?;
        match self.request("AUTHENTICATE", json!({ "access_token": access }), None, ANSWER_WITHIN) {
            Ok(_) => Ok(()),
            Err(RpcError::Remote { code, message }) => Err(Stop::Failed(format!("{message} ({code})"))),
            Err(other) => Err(other.into()),
        }
    }

    /// Discord puts its settings back when a client leaves, so the user's last choice is made again.
    fn apply_stored_devices(&mut self) -> Result<(), Stop> {
        let Some(stored) = &self.stored else { return Ok(()) };
        let input = stored.input.clone().filter(|id| self.voice.input_id.as_ref() != Some(id));
        let output = stored.output.clone().filter(|id| self.voice.output_id.as_ref() != Some(id));
        if input.is_none() && output.is_none() {
            return Ok(());
        }
        match self.request("SET_VOICE_SETTINGS", devices_args(input.as_deref(), output.as_deref()), None, ANSWER_WITHIN) {
            Ok(data) => self.take_voice(&data),
            Err(RpcError::Lost(why)) => return Err(Stop::Lost(why)),
            // A device that is gone (unplugged headphones) must not keep the app from connecting.
            Err(error) => tracing::debug!(kind = error_kind(&error), "discord did not take the stored devices"),
        }
        Ok(())
    }

    fn pump(&mut self) -> Result<(), String> {
        let Some(connection) = self.connection.as_mut() else { return Ok(()) };
        if let Some(frame) = connection.next_frame(POLL)? {
            self.dispatch(frame)?;
        }
        Ok(())
    }

    fn dispatch(&mut self, frame: ipc::Frame) -> Result<(), String> {
        match frame.op {
            PING => self.connection.as_mut().map_or(Ok(()), |c| c.send(PONG, &frame.body)),
            CLOSE => Err(close_reason(&frame.body)),
            FRAME => {
                if frame.body.get("evt").and_then(Value::as_str) == Some(EVENT_VOICE) {
                    if let Some(data) = frame.body.get("data") {
                        self.take_voice(data);
                        self.status(DiscordStatus::Connected, None);
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Sends a command and waits for the reply with its nonce. Other frames are handled meanwhile.
    fn request(&mut self, cmd: &str, args: Value, subscribe: Option<&str>, within: Duration) -> Result<Value, RpcError> {
        self.exchange(cmd, args, subscribe, within, false)
    }

    /// Like `request` for a reply that waits on the user: a new application cancels the wait.
    fn request_while_waiting(&mut self, cmd: &str, args: Value) -> Result<Value, RpcError> {
        self.exchange(cmd, args, None, PROMPT_WITHIN, true)
    }

    fn exchange(&mut self, cmd: &str, args: Value, subscribe: Option<&str>, within: Duration, interruptible: bool) -> Result<Value, RpcError> {
        self.nonce += 1;
        let nonce = format!("{NONCE_PREFIX}{}", self.nonce);
        let mut body = json!({ "cmd": cmd, "args": args, "nonce": nonce });
        if let Some(event) = subscribe {
            body["evt"] = json!(event);
        }
        tracing::debug!(cmd, "discord request");
        self.connection.as_mut().ok_or_else(|| RpcError::Lost("not connected".to_string()))?.send(FRAME, &body).map_err(RpcError::Lost)?;
        let deadline = Instant::now() + within;
        while Instant::now() < deadline {
            if interruptible && self.cancelled_by_job() {
                return Err(RpcError::Cancelled);
            }
            let wait = deadline.saturating_duration_since(Instant::now()).min(POLL);
            let connection = self.connection.as_mut().ok_or_else(|| RpcError::Lost("not connected".to_string()))?;
            let Some(frame) = connection.next_frame(wait).map_err(RpcError::Lost)? else { continue };
            if frame.op == FRAME && frame.body.get("nonce").and_then(Value::as_str) == Some(nonce.as_str()) {
                if frame.body.get("evt").and_then(Value::as_str) == Some("ERROR") {
                    let data = frame.body.get("data");
                    return Err(RpcError::Remote {
                        code: data.and_then(|d| d.get("code")).and_then(Value::as_i64).unwrap_or(0),
                        message: data.and_then(|d| d.get("message")).and_then(Value::as_str).unwrap_or("unknown error").to_string(),
                    });
                }
                return Ok(frame.body.get("data").cloned().unwrap_or(Value::Null));
            }
            self.dispatch(frame).map_err(RpcError::Lost)?;
        }
        Err(RpcError::TimedOut)
    }

    /// True when a `SetApp` is waiting, which is kept for after the wait. Other jobs need a
    /// signed-in connection and the control thread only sends them to a connected one, so they are dropped.
    fn cancelled_by_job(&mut self) -> bool {
        while let Ok(job) = self.jobs.try_recv() {
            if matches!(job, Job::SetApp { .. }) {
                self.deferred.push_back(job);
                return true;
            }
        }
        false
    }
}

fn devices_args(input: Option<&str>, output: Option<&str>) -> Value {
    let mut args = json!({});
    if let Some(id) = input {
        args["input"] = json!({ "device_id": id });
    }
    if let Some(id) = output {
        args["output"] = json!({ "device_id": id });
    }
    args
}

fn close_reason(body: &Value) -> String {
    match body.get("message").and_then(Value::as_str) {
        Some(message) => format!("Discord closed the connection: {message}"),
        None => "Discord closed the connection".to_string(),
    }
}

fn error_kind(error: &RpcError) -> &'static str {
    match error {
        RpcError::Remote { .. } => "refused",
        _ => "no answer",
    }
}

fn token_stop(error: TokenError) -> Stop {
    match error {
        TokenError::Rejected(why) => Stop::Authorize(format!("Discord refused the code: {why}")),
        TokenError::BadClient(why) => Stop::Authorize(format!("Discord refused the application: {why}")),
        TokenError::Unavailable(why) => Stop::Failed(why),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
