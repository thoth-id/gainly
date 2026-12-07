//! Discord over its local RPC (ADR-0035). A worker thread keeps a connection to the Discord app,
//! signs in with the application the user set up and follows its voice settings; the control
//! thread puts what the worker reports in `State::discord`. Commands return once accepted. Nothing
//! here is stored in the state: the client ID, secret and tokens live in `discord.json`.

mod ipc;
mod store;
mod token;
mod voice;
mod worker;

#[cfg(test)]
mod tests;

use std::any::Any;
use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::thread;

use control::{Context, Descriptor, Feature, Mailbox, Request, take_report};
use model::{Command, DiscordStatus, State};

pub use token::{Curl, Grant, TokenClient, TokenError};
pub use voice::resolve_device;
pub use worker::{RETRY_EVERY, Settings};

pub const ID: &str = "builtin.discord";

pub struct DiscordRuntime {
    jobs: Sender<worker::Job>,
    configured: bool,
}

impl DiscordRuntime {
    /// Reads the Discord IPC sockets from the temp folder and keeps `discord.json` in `support`.
    pub fn spawn(support: &Path, mailbox: Mailbox) -> io::Result<DiscordRuntime> {
        let socket_dir = std::env::temp_dir();
        DiscordRuntime::spawn_with(Settings { socket_dir, store_path: support.join(store::FILE), tokens: Box::new(Curl), retry: RETRY_EVERY, authorize_for: worker::AUTHORIZE_FOR }, mailbox)
    }

    pub fn spawn_with(settings: Settings, mailbox: Mailbox) -> io::Result<DiscordRuntime> {
        let configured = store::load(&settings.store_path).is_some();
        let (jobs, queue) = mpsc::channel();
        let worker = worker::Worker::new(settings, queue, move |report| mailbox.send(report));
        thread::Builder::new().name("discord".to_string()).spawn(move || worker.run())?;
        Ok(DiscordRuntime { jobs, configured })
    }

    fn send(&self, job: worker::Job) -> Result<(), String> {
        self.jobs.send(job).map_err(|_| "the Discord worker stopped".to_string())
    }
}

impl Feature for DiscordRuntime {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["discord"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(
            command,
            Command::SetDiscordApp { .. }
                | Command::ConnectDiscord
                | Command::SetDiscordDevices { .. }
                | Command::SetDiscordMute { .. }
                | Command::SetDiscordDeaf { .. }
        )
    }

    fn start(&mut self, ctx: &mut Context) {
        let before = ctx.state().clone();
        ctx.state_mut().discord.configured = self.configured;
        ctx.commit(&before);
    }

    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        match &request.command {
            Command::SetDiscordApp { client_id, client_secret } => {
                self.send(worker::Job::SetApp { client_id: client_id.clone(), client_secret: client_secret.clone() })?;
                ctx.state_mut().discord.configured = !client_id.trim().is_empty();
                Ok(())
            }
            Command::ConnectDiscord => {
                if !ctx.state().discord.configured {
                    return Err("set the Discord application first".to_string());
                }
                self.send(worker::Job::Connect)
            }
            Command::SetDiscordDevices { input, output } => {
                let state = ctx.state();
                let connected = state.discord.status == DiscordStatus::Connected;
                let find = |value: &Option<String>, available: &[model::DiscordDevice], what: &str| -> Result<Option<String>, String> {
                    let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
                    match resolve_device(value, available, &state.devices.own) {
                        Some(id) => Ok(Some(id)),
                        None if connected => Err(format!("Discord has no {what} device named \"{value}\"")),
                        None => Err("Discord is not connected".to_string()),
                    }
                };
                let input = find(input, &state.discord.input_devices, "input")?;
                let output = find(output, &state.discord.output_devices, "output")?;
                self.send(worker::Job::Devices { input, output })
            }
            Command::SetDiscordMute { muted } => {
                connected(ctx.state())?;
                self.send(worker::Job::Mute(*muted))
            }
            Command::SetDiscordDeaf { deafened } => {
                connected(ctx.state())?;
                self.send(worker::Job::Deaf(*deafened))
            }
            _ => Ok(()),
        }
    }

    fn on_report(&mut self, ctx: &mut Context, report: Box<dyn Any + Send>) {
        let Some(report) = take_report::<worker::Report>(ID, report) else { return };
        let before = ctx.state().clone();
        let discord = &mut ctx.state_mut().discord;
        match report {
            worker::Report::Status { status, message } => {
                discord.status = status;
                discord.message = message;
            }
            worker::Report::Voice(voice) => {
                discord.input_id = voice.input_id;
                discord.output_id = voice.output_id;
                discord.input_devices = voice.input_devices;
                discord.output_devices = voice.output_devices;
                discord.mute = voice.mute;
                discord.deaf = voice.deaf;
            }
        }
        ctx.commit(&before);
    }
}

fn connected(state: &State) -> Result<(), String> {
    if state.discord.status == DiscordStatus::Connected {
        Ok(())
    } else {
        Err("Discord is not connected".to_string())
    }
}
