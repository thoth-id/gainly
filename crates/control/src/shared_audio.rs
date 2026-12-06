//! Whether System and Alerts are read from the driver's shared memory or from its tap devices
//! (ADR-0029). Reading a tap device is an input recording as far as macOS is concerned, so the
//! orange indicator lights while it is open; shared memory has no device to open.
//!
//! The link asks the driver for an object when it first sees the driver's devices, asks again
//! whenever the devices get new IDs (coreaudiod restarted and the old object has no writer), and
//! gives up quietly when the driver does not support it or anything fails: the taps keep working
//! as they always did.

use std::fs;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use audio::shm::ShmReader;
use platform::AudioDevices;

/// A failed setup is tried again after this long, with a new name.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// A source that runs but whose ring does not move for this long has a dead writer.
const STALL_AFTER: Duration = Duration::from_secs(3);

/// The form of a name the driver accepts: `/mx.` and 22 to 27 letters or digits.
pub(crate) fn valid_name(name: &str) -> bool {
    name.strip_prefix("/mx.").is_some_and(|rest| (22..=27).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
}

#[derive(Clone, Copy)]
struct Writer {
    written_until: i64,
    since: Option<Instant>,
}

#[derive(Clone)]
pub(crate) struct Active {
    pub reader: Arc<ShmReader>,
    /// Changes with every object, so channels bound to an earlier one are bound again.
    pub epoch: u64,
}

struct Bound {
    active: Active,
    ids: Vec<Option<u64>>,
    /// The driver's nonce before the object was asked for. A restarted driver has another, even
    /// when its devices got the same IDs, and its old object has no writer.
    nonce: String,
    writers: [Writer; 2],
}

pub(crate) struct SharedLink {
    bound: Option<Bound>,
    epoch: u64,
    /// The name of the last object asked for, handed to the driver next time so it can remove
    /// an object that a crashed run left behind.
    previous: Option<String>,
    name_file: Option<PathBuf>,
    /// The device IDs of the last attempt, so an attempt that cannot succeed is not repeated.
    tried: Option<Vec<Option<u64>>>,
    unsupported: bool,
    failed_at: Option<Instant>,
    announced: bool,
}

impl SharedLink {
    pub fn new() -> SharedLink {
        SharedLink {
            bound: None,
            epoch: 0,
            previous: None,
            name_file: None,
            tried: None,
            unsupported: false,
            failed_at: None,
            announced: false,
        }
    }

    /// Keeps the name of the last object in this file, so a run that starts after a crash can
    /// still clean up.
    pub fn with_name_file(mut self, path: PathBuf) -> SharedLink {
        self.previous = fs::read_to_string(&path).ok().map(|text| text.trim().to_string()).filter(|name| valid_name(name));
        self.name_file = Some(path);
        self
    }

    pub fn active(&self) -> Option<&Active> {
        self.bound.as_ref().map(|bound| &bound.active)
    }

    /// Looks at the driver and sets the link up or tears it down. `uids` are devices of the driver,
    /// whose IDs change when the audio service restarts; the first is also the one the driver's
    /// support and nonce are asked about. `sources` are the visible devices that feed the rings,
    /// System first: while one runs, its ring has to move. Calls into the platform, so only the
    /// device worker may call it. True when what `active` returns changed.
    pub fn sync(&mut self, devices: &dyn AudioDevices, uids: &[String], sources: &[String], now: Instant) -> bool {
        let ids: Vec<Option<u64>> = uids.iter().map(|uid| devices.device_id(uid)).collect();
        let mut changed = false;
        if let Some(bound) = &mut self.bound {
            let nonce = uids.first().and_then(|anchor| devices.shared_audio_nonce(anchor));
            let gone = if bound.ids != ids || !bound.active.reader.is_current() || nonce.as_deref() != Some(bound.nonce.as_str()) {
                Some("the driver restarted or replaced its shared audio object")
            } else if Self::stalled(bound, devices, sources, now) {
                Some("a running source writes nothing into its shared audio ring")
            } else {
                None
            };
            let Some(reason) = gone else { return false };
            tracing::info!("{reason}, reading the tap devices");
            let stalled = reason.starts_with("a running");
            self.bound = None;
            self.tried = stalled.then(|| ids.clone());
            self.failed_at = stalled.then_some(now);
            changed = true;
        }
        let Some(anchor) = uids.first().filter(|_| ids.iter().all(Option::is_some)) else {
            self.tried = None;
            return changed;
        };
        let retry_due = self.failed_at.is_none_or(|at| now.saturating_duration_since(at) >= RETRY_AFTER);
        if self.tried.as_ref() == Some(&ids) && (self.unsupported || !retry_due) {
            return changed;
        }
        self.tried = Some(ids.clone());
        self.unsupported = false;
        let nonce = devices.shared_audio_supported(anchor).then(|| devices.shared_audio_nonce(anchor)).flatten();
        let Some(nonce) = nonce else {
            self.unsupported = true;
            self.announce(false, "the driver does not publish audio in shared memory, reading the tap devices");
            return changed;
        };
        let opened = devices.open_shared_audio(anchor, self.previous.as_deref()).map_err(|e| e.to_string());
        let reader = opened.and_then(|audio| {
            self.remember(&audio.name);
            ShmReader::open(audio.region).map_err(|e| e.to_string())
        });
        match reader {
            Ok(reader) => {
                self.epoch += 1;
                self.failed_at = None;
                self.announced = false;
                tracing::info!("reading System and Alerts from shared memory");
                let writers = [0, 1].map(|ring| Writer { written_until: reader.written_until(ring), since: Some(now) });
                let active = Active { reader: Arc::new(reader), epoch: self.epoch };
                self.bound = Some(Bound { active, ids, nonce, writers });
                true
            }
            Err(error) => {
                self.failed_at = Some(now);
                self.announce(true, &format!("shared audio failed ({error}), reading the tap devices"));
                changed
            }
        }
    }

    /// True when a source is running and its ring has not moved for `STALL_AFTER`. A source that
    /// is not running writes nothing, which is fine, so an idle ring is never a stall.
    fn stalled(bound: &mut Bound, devices: &dyn AudioDevices, sources: &[String], now: Instant) -> bool {
        let mut stalled = false;
        for (ring, source) in sources.iter().enumerate().take(bound.writers.len()) {
            let writer = &mut bound.writers[ring];
            let until = bound.active.reader.written_until(ring);
            if !devices.is_running_somewhere(source) || until != writer.written_until {
                *writer = Writer { written_until: until, since: None };
                continue;
            }
            let since = *writer.since.get_or_insert(now);
            stalled |= now.saturating_duration_since(since) >= STALL_AFTER;
        }
        stalled
    }

    fn announce(&mut self, problem: bool, message: &str) {
        match (self.announced, problem) {
            (true, _) => tracing::debug!("{message}"),
            (false, true) => tracing::warn!("{message}"),
            (false, false) => tracing::info!("{message}"),
        }
        self.announced = true;
    }

    fn remember(&mut self, name: &str) {
        if !valid_name(name) {
            return;
        }
        self.previous = Some(name.to_string());
        if let Some(path) = &self.name_file {
            if let Err(error) = write_private(path, name) {
                tracing::debug!(%error, "cannot save the shared audio name");
            }
        }
    }
}

/// Writes the file whole or not at all, readable by the user only. The name is the only thing
/// that keeps other processes out of the audio. A file that was there with another mode is
/// replaced, not kept.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let written = options.open(&temporary).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&temporary, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}
