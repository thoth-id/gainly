use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use model::{DeviceDirection, DiscordDevice, DiscordStatus, OwnDevice};
use serde_json::{Value, json};

use crate::ipc::{self, FRAME, FrameBuffer, HANDSHAKE};
use crate::store::{self, Stored};
use crate::token::{self, TokenClient, TokenError};
use crate::voice::{Voice, resolve_device};
use crate::worker::{Job, Report, Settings, Worker};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A short folder: Unix socket paths are limited to about 100 bytes.
fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gdc-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn device(id: &str, name: &str) -> DiscordDevice {
    DiscordDevice { id: id.to_string(), name: name.to_string() }
}

#[test]
fn frames_have_a_little_endian_header() {
    let bytes = ipc::encode(1, &json!({"a": 1}));
    assert_eq!(&bytes[..8], &[1, 0, 0, 0, 7, 0, 0, 0]);
    assert_eq!(&bytes[8..], br#"{"a":1}"#);
}

#[test]
fn a_frame_is_taken_out_only_when_whole() {
    let mut buffer = FrameBuffer::default();
    let mut bytes = ipc::encode(1, &json!({"cmd": "X"}));
    bytes.extend(ipc::encode(3, &json!({})));
    buffer.push(&bytes[..5]);
    assert_eq!(buffer.next_frame(), Ok(None));
    buffer.push(&bytes[5..14]);
    assert_eq!(buffer.next_frame(), Ok(None));
    buffer.push(&bytes[14..]);
    assert_eq!(buffer.next_frame().unwrap().unwrap(), ipc::Frame { op: 1, body: json!({"cmd": "X"}) });
    assert_eq!(buffer.next_frame().unwrap().unwrap().op, 3);
    assert_eq!(buffer.next_frame(), Ok(None));
}

#[test]
fn a_huge_or_broken_frame_is_an_error() {
    let mut buffer = FrameBuffer::default();
    buffer.push(&[1, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f]);
    assert!(buffer.next_frame().is_err());
    let mut buffer = FrameBuffer::default();
    buffer.push(&[1, 0, 0, 0, 3, 0, 0, 0, b'n', b'o', b'!']);
    assert!(buffer.next_frame().is_err());
}

#[test]
fn voice_settings_are_read_and_missing_fields_keep_their_value() {
    let data = json!({
        "input": {"device_id": "mic", "available_devices": [{"id": "mic", "name": "Virtual Chat"}, {"id": "default", "name": "Default"}]},
        "output": {"device_id": "out", "available_devices": [{"id": "out", "name": "Headphones"}]},
        "mute": true, "deaf": false
    });
    let voice = Voice::default().updated(&data);
    assert_eq!(voice.input_id.as_deref(), Some("mic"));
    assert_eq!(voice.input_devices, [device("mic", "Virtual Chat"), device("default", "Default")]);
    assert_eq!(voice.output_devices, [device("out", "Headphones")]);
    assert!(voice.mute && !voice.deaf);
    let later = voice.updated(&json!({"deaf": true}));
    assert_eq!(later.input_id.as_deref(), Some("mic"));
    assert!(later.mute && later.deaf);
}

fn own(uid: &str, name: &str) -> OwnDevice {
    OwnDevice { uid: uid.to_string(), name: name.to_string(), direction: DeviceDirection::Input, present: true }
}

#[test]
fn a_device_is_matched_by_id_then_name_then_name_ignoring_case() {
    let available = [device("a1", "Virtual Chat"), device("a2", "virtual chat"), device("a3", "Headphones")];
    let own = [own("dev.example.mic", "Virtual Chat")];
    assert_eq!(resolve_device("a3", &available, &[]).as_deref(), Some("a3"));
    assert_eq!(resolve_device("Virtual Chat", &available, &[]).as_deref(), Some("a1"));
    assert_eq!(resolve_device("VIRTUAL CHAT", &available[1..], &[]).as_deref(), Some("a2"));
    assert_eq!(resolve_device("headphones", &available, &[]).as_deref(), Some("a3"));
    assert_eq!(resolve_device("dev.example.mic", &available, &own).as_deref(), Some("a1"));
    assert_eq!(resolve_device("dev.example.mic", &available, &[]), None);
    assert_eq!(resolve_device("Nothing", &available, &own), None);
}

#[test]
fn the_form_is_percent_encoded() {
    assert_eq!(token::form_encode(&[("a b", "x&y=z/é")]), "a%20b=x%26y%3Dz%2F%C3%A9");
}

#[test]
fn token_answers_are_sorted_by_status() {
    assert!(token::answer(200, "{}").is_ok());
    assert_eq!(token::answer(400, r#"{"error":"invalid_grant","error_description":"Invalid code"}"#), Err(TokenError::Rejected("Invalid code".into())));
    assert_eq!(token::answer(401, r#"{"error":"invalid_client"}"#), Err(TokenError::BadClient("invalid_client".into())));
    for (status, body) in [(400, r#"{"error":"invalid_request"}"#), (401, "nope"), (403, ""), (408, ""), (429, r#"{"error":"invalid_grant"}"#)] {
        assert!(matches!(token::answer(status, body), Err(TokenError::Unavailable(_))), "{status}");
    }
    assert!(matches!(token::answer(502, ""), Err(TokenError::Unavailable(_))));
    let grant = token::parse_grant(r#"{"access_token":"a","refresh_token":"r","expires_in":100}"#, 1000).unwrap();
    assert_eq!((grant.access_token.as_str(), grant.refresh_token.as_str(), grant.expires_at), ("a", "r", 1100));
    assert!(token::parse_grant(r#"{"access_token":"a"}"#, 0).is_err());
}

#[test]
fn the_stored_file_is_private_and_round_trips() {
    let dir = temp_dir();
    let path = dir.join("support").join(store::FILE);
    let mut stored = Stored::new("123", "secret");
    stored.access_token = Some("access".into());
    stored.input = Some("mic".into());
    store::save(&path, &stored).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    store::save(&path, &stored).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(store::load(&path) == Some(stored));
    store::remove(&path);
    assert!(store::load(&path).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A token endpoint that answers from a script and remembers the forms it got, without secrets in a log.
struct FakeTokens {
    forms: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    answers: Mutex<Vec<Result<String, TokenError>>>,
}

impl TokenClient for FakeTokens {
    fn post(&self, form: &[(&str, &str)]) -> Result<String, TokenError> {
        self.forms.lock().unwrap().push(form.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        self.answers.lock().unwrap().remove(0)
    }
}

fn grant_body(access: &str) -> String {
    json!({"access_token": access, "refresh_token": "refresh-2", "expires_in": 3600}).to_string()
}

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// A Discord that answers the commands the worker sends and keeps its voice settings.
struct FakeDiscord {
    seen: Seen,
    accepts: &'static str,
}

impl FakeDiscord {
    fn serve(self, path: &Path) {
        let listener = UnixListener::bind(path).unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                self.session(stream);
            }
        });
    }

    fn session(&self, mut stream: UnixStream) {
        let mut buffer = FrameBuffer::default();
        let mut voice = json!({
            "input": {"device_id": "default", "available_devices": [{"id": "default", "name": "Default"}, {"id": "vc", "name": "Virtual Chat"}]},
            "output": {"device_id": "default", "available_devices": [{"id": "default", "name": "Default"}, {"id": "hp", "name": "Headphones"}]},
            "mute": false, "deaf": false
        });
        let mut chunk = [0_u8; 4096];
        loop {
            let n = match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            buffer.push(&chunk[..n]);
            while let Some(frame) = buffer.next_frame().unwrap() {
                let mut send = |op: u32, body: Value| stream.write_all(&ipc::encode(op, &body)).unwrap();
                if frame.op == HANDSHAKE {
                    self.seen.lock().unwrap().push(("HANDSHAKE".into(), frame.body.clone()));
                    send(FRAME, json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}}));
                    continue;
                }
                if frame.op != FRAME {
                    continue;
                }
                let cmd = frame.body["cmd"].as_str().unwrap_or_default().to_string();
                let args = frame.body["args"].clone();
                self.seen.lock().unwrap().push((cmd.clone(), args.clone()));
                let nonce = frame.body["nonce"].clone();
                let reply = |data: Value| json!({"cmd": cmd, "data": data, "evt": null, "nonce": nonce});
                match cmd.as_str() {
                    "AUTHORIZE" => send(FRAME, reply(json!({"code": "the-code"}))),
                    "AUTHENTICATE" if args["access_token"] == self.accepts => send(FRAME, reply(json!({"user": {"id": "1"}}))),
                    "AUTHENTICATE" => send(FRAME, json!({"cmd": cmd, "evt": "ERROR", "data": {"code": 4009, "message": "Invalid token"}, "nonce": nonce})),
                    "GET_VOICE_SETTINGS" => send(FRAME, reply(voice.clone())),
                    "SUBSCRIBE" => send(FRAME, reply(json!({"evt": frame.body["evt"]}))),
                    "SET_VOICE_SETTINGS" if args.to_string().contains("gone") => {
                        send(FRAME, json!({"cmd": cmd, "evt": "ERROR", "data": {"code": 5000, "message": "no such device"}, "nonce": nonce}));
                    }
                    "SET_VOICE_SETTINGS" => {
                        for side in ["input", "output"] {
                            if let Some(id) = args[side]["device_id"].as_str() {
                                voice[side]["device_id"] = json!(id);
                            }
                        }
                        for flag in ["mute", "deaf"] {
                            if let Some(value) = args.get(flag) {
                                voice[flag] = value.clone();
                            }
                        }
                        send(FRAME, reply(voice.clone()));
                        send(FRAME, json!({"cmd": "DISPATCH", "evt": "VOICE_SETTINGS_UPDATE", "data": voice.clone()}));
                    }
                    _ => send(FRAME, json!({"cmd": cmd, "evt": "ERROR", "data": {"code": 1000, "message": "unknown"}, "nonce": nonce})),
                }
            }
        }
    }
}

struct Rig {
    dir: PathBuf,
    jobs: Sender<Job>,
    reports: Receiver<Report>,
    seen: Seen,
    forms: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    /// The voice settings of the last voice report, which `status` may have read already.
    voice: Mutex<Voice>,
}

impl Rig {
    fn new(stored: Option<Stored>, accepts: &'static str, answers: Vec<Result<String, TokenError>>, serve: bool) -> Rig {
        Rig::with_authorize_for(stored, accepts, answers, serve, Duration::from_secs(300))
    }

    fn with_authorize_for(stored: Option<Stored>, accepts: &'static str, answers: Vec<Result<String, TokenError>>, serve: bool, authorize_for: Duration) -> Rig {
        let dir = temp_dir();
        let store_path = dir.join(store::FILE);
        if let Some(stored) = &stored {
            store::save(&store_path, stored).unwrap();
        }
        let seen: Seen = Arc::default();
        if serve {
            FakeDiscord { seen: Arc::clone(&seen), accepts }.serve(&dir.join("discord-ipc-0"));
        }
        let forms = Arc::default();
        let tokens = FakeTokens { forms: Arc::clone(&forms), answers: Mutex::new(answers) };
        let (report, reports) = mpsc::channel();
        let settings = Settings { socket_dir: dir.clone(), store_path, tokens: Box::new(tokens), retry: Duration::from_millis(50), authorize_for };
        let (jobs, queue) = mpsc::channel();
        let worker = Worker::new(settings, queue, move |r| report.send(r).is_ok());
        thread::spawn(move || worker.run());
        Rig { dir, jobs, reports, seen, forms, voice: Mutex::default() }
    }

    /// Reports until one matches, so a test does not depend on how many come before.
    fn until(&self, what: &str, mut done: impl FnMut(&Report) -> bool) -> Report {
        for _ in 0..300 {
            if let Ok(report) = self.reports.recv_timeout(Duration::from_millis(20)) {
                if let Report::Voice(voice) = &report {
                    *self.voice.lock().unwrap() = voice.clone();
                }
                if done(&report) {
                    return report;
                }
            }
        }
        panic!("timed out waiting for {what}; the worker saw {:?}", self.commands());
    }

    fn status(&self, wanted: DiscordStatus) -> Option<String> {
        match self.until(&format!("{wanted:?}"), |r| matches!(r, Report::Status { status, .. } if *status == wanted)) {
            Report::Status { message, .. } => message,
            Report::Voice(_) => None,
        }
    }

    fn wait_voice(&self, what: &str, done: impl Fn(&Voice) -> bool) -> Voice {
        let mut last = self.voice.lock().unwrap().clone();
        if done(&last) {
            return last;
        }
        self.until(what, |_| {
            last = self.voice.lock().unwrap().clone();
            done(&last)
        });
        last
    }

    fn commands(&self) -> Vec<String> {
        self.seen.lock().unwrap().iter().map(|(cmd, _)| cmd.clone()).collect()
    }

    fn args(&self, cmd: &str) -> Vec<Value> {
        self.seen.lock().unwrap().iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn authorized(access: &str, expires_at: u64) -> Stored {
    let mut stored = Stored::new("123", "the-secret");
    stored.access_token = Some(access.into());
    stored.refresh_token = Some("refresh-1".into());
    stored.expires_at = expires_at;
    stored
}

const FAR: u64 = 4_000_000_000;

#[test]
fn a_stored_token_signs_in_reads_the_settings_and_sets_devices() {
    let rig = Rig::new(Some(authorized("good", FAR)), "good", vec![], true);
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.commands(), ["HANDSHAKE", "AUTHENTICATE", "GET_VOICE_SETTINGS", "SUBSCRIBE"]);
    assert_eq!(rig.args("AUTHENTICATE"), [json!({"access_token": "good"})]);
    let voice = rig.voice.lock().unwrap().clone();
    assert_eq!(voice.input_id.as_deref(), Some("default"));
    assert_eq!(voice.output_devices, [device("default", "Default"), device("hp", "Headphones")]);
    assert_eq!(rig.seen.lock().unwrap()[0].1, json!({"v": 1, "client_id": "123"}));

    rig.jobs.send(Job::Devices { input: Some("vc".into()), output: Some("hp".into()) }).unwrap();
    rig.wait_voice("the new devices", |v| v.input_id.as_deref() == Some("vc") && v.output_id.as_deref() == Some("hp"));
    assert_eq!(rig.args("SET_VOICE_SETTINGS"), [json!({"input": {"device_id": "vc"}, "output": {"device_id": "hp"}})]);
    rig.jobs.send(Job::Mute(true)).unwrap();
    rig.wait_voice("mute", |v| v.mute);
    rig.jobs.send(Job::Deaf(true)).unwrap();
    rig.wait_voice("deaf", |v| v.deaf);
    assert_eq!(rig.args("SET_VOICE_SETTINGS")[1], json!({"mute": true}));
    assert_eq!(rig.args("SET_VOICE_SETTINGS")[2], json!({"deaf": true}));
    assert!(rig.forms.lock().unwrap().is_empty(), "a valid token needs no token call");
    let saved = store::load(&rig.dir.join(store::FILE)).unwrap();
    assert_eq!((saved.input.as_deref(), saved.output.as_deref()), (Some("vc"), Some("hp")));
}

#[test]
fn the_last_devices_are_set_again_on_reconnect() {
    let mut stored = authorized("good", FAR);
    stored.input = Some("vc".into());
    stored.output = Some("hp".into());
    let rig = Rig::new(Some(stored), "good", vec![], true);
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.args("SET_VOICE_SETTINGS"), [json!({"input": {"device_id": "vc"}, "output": {"device_id": "hp"}})]);
}

#[test]
fn an_expired_token_is_refreshed_without_a_prompt() {
    let rig = Rig::new(Some(authorized("old", 1)), "fresh", vec![Ok(grant_body("fresh"))], true);
    rig.status(DiscordStatus::Connected);
    assert!(rig.args("AUTHORIZE").is_empty());
    assert_eq!(rig.args("AUTHENTICATE"), [json!({"access_token": "fresh"})]);
    let forms = rig.forms.lock().unwrap();
    let form: Vec<(&str, &str)> = forms[0].iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert!(form.contains(&("grant_type", "refresh_token")) && form.contains(&("refresh_token", "refresh-1")));
    let saved = store::load(&rig.dir.join(store::FILE)).unwrap();
    assert_eq!(saved.access_token.as_deref(), Some("fresh"));
    assert_eq!(saved.refresh_token.as_deref(), Some("refresh-2"));
}

#[test]
fn a_refused_token_is_refreshed_and_then_asks_the_user_when_that_fails() {
    let rig = Rig::new(Some(authorized("bad", FAR)), "fresh", vec![Ok(grant_body("fresh"))], true);
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.args("AUTHENTICATE").len(), 2);

    let rig = Rig::new(Some(authorized("bad", FAR)), "good", vec![Err(TokenError::Rejected("Invalid refresh token".into()))], true);
    let message = rig.status(DiscordStatus::NeedsAuthorization).unwrap();
    assert!(message.contains("Invalid refresh token"), "{message}");
    assert!(rig.args("AUTHORIZE").is_empty(), "the prompt never shows by itself");
    assert!(!store::load(&rig.dir.join(store::FILE)).unwrap().has_tokens());
}

#[test]
fn the_prompt_shows_only_on_connect_and_the_code_is_traded_for_tokens() {
    let rig = Rig::new(Some(Stored::new("123", "the-secret")), "fresh", vec![Ok(grant_body("fresh"))], true);
    rig.status(DiscordStatus::NeedsAuthorization);
    thread::sleep(Duration::from_millis(200));
    assert!(rig.commands().is_empty(), "nothing is sent before the user asks");

    rig.jobs.send(Job::Connect).unwrap();
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.commands()[..3], ["HANDSHAKE", "AUTHORIZE", "AUTHENTICATE"]);
    assert_eq!(rig.args("AUTHORIZE"), [json!({"client_id": "123", "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write"]})]);
    let forms = rig.forms.lock().unwrap();
    let form: Vec<(&str, &str)> = forms[0].iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    for wanted in [("client_id", "123"), ("client_secret", "the-secret"), ("grant_type", "authorization_code"), ("code", "the-code")] {
        assert!(form.contains(&wanted), "{wanted:?}");
    }
    assert_eq!(store::load(&rig.dir.join(store::FILE)).unwrap().access_token.as_deref(), Some("fresh"));
}

#[test]
fn a_missing_discord_is_retried_until_it_appears() {
    let rig = Rig::new(Some(authorized("good", FAR)), "good", vec![], false);
    let message = rig.until("the wait", |r| matches!(r, Report::Status { message: Some(_), .. }));
    assert!(matches!(message, Report::Status { status: DiscordStatus::Connecting, .. }));
    FakeDiscord { seen: Arc::clone(&rig.seen), accepts: "good" }.serve(&rig.dir.join("discord-ipc-0"));
    rig.status(DiscordStatus::Connected);
}

#[test]
fn clearing_the_application_removes_the_file_and_the_tokens() {
    let rig = Rig::new(Some(authorized("good", FAR)), "good", vec![], true);
    rig.status(DiscordStatus::Connected);
    rig.jobs.send(Job::SetApp { client_id: String::new(), client_secret: String::new() }).unwrap();
    rig.status(DiscordStatus::Off);
    assert!(store::load(&rig.dir.join(store::FILE)).is_none());
    assert!(!rig.dir.join(store::FILE).exists());
    rig.jobs.send(Job::SetApp { client_id: "9".into(), client_secret: "s".into() }).unwrap();
    rig.status(DiscordStatus::NeedsAuthorization);
    assert_eq!(store::load(&rig.dir.join(store::FILE)).unwrap().client_id, "9");
    assert_eq!(std::fs::metadata(rig.dir.join(store::FILE)).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_refused_setting_keeps_the_connection_usable_and_is_not_saved() {
    let rig = Rig::new(Some(authorized("good", FAR)), "good", vec![], true);
    rig.status(DiscordStatus::Connected);
    rig.jobs.send(Job::Devices { input: Some("gone".into()), output: None }).unwrap();
    let message = rig.until("the note", |r| matches!(r, Report::Status { status: DiscordStatus::Connected, message: Some(_) }));
    assert!(matches!(message, Report::Status { .. }));
    assert_eq!(store::load(&rig.dir.join(store::FILE)).unwrap().input, None, "only accepted devices are saved");
    rig.jobs.send(Job::Mute(true)).unwrap();
    rig.until("the status to clear", |r| matches!(r, Report::Status { status: DiscordStatus::Connected, message: None }));
    rig.wait_voice("mute", |v| v.mute);
}

#[test]
fn a_stale_stored_device_does_not_block_connecting() {
    let mut stored = authorized("good", FAR);
    stored.input = Some("gone".into());
    let rig = Rig::new(Some(stored), "good", vec![], true);
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.args("SET_VOICE_SETTINGS").len(), 1);
    assert_eq!(store::load(&rig.dir.join(store::FILE)).unwrap().input.as_deref(), Some("gone"));
}

#[test]
fn an_unreachable_token_endpoint_keeps_the_tokens() {
    let rig = Rig::new(Some(authorized("old", 1)), "fresh", vec![Err(TokenError::Unavailable("Discord answered 429".into()))], true);
    let message = rig.status(DiscordStatus::Error).unwrap();
    assert!(message.contains("429"), "{message}");
    assert!(store::load(&rig.dir.join(store::FILE)).unwrap().has_tokens());
}

#[test]
fn the_code_is_kept_when_the_trade_fails_so_the_user_approves_once() {
    let answers = vec![Err(TokenError::Unavailable("offline".into())), Ok(grant_body("fresh"))];
    let rig = Rig::new(Some(Stored::new("123", "the-secret")), "fresh", answers, true);
    rig.status(DiscordStatus::NeedsAuthorization);
    rig.jobs.send(Job::Connect).unwrap();
    rig.status(DiscordStatus::Connected);
    assert_eq!(rig.args("AUTHORIZE").len(), 1);
    assert_eq!(rig.forms.lock().unwrap().len(), 2);
}

#[test]
fn connect_expires_so_the_prompt_never_shows_much_later() {
    let rig = Rig::with_authorize_for(Some(Stored::new("123", "the-secret")), "fresh", vec![], false, Duration::from_millis(150));
    rig.status(DiscordStatus::NeedsAuthorization);
    rig.jobs.send(Job::Connect).unwrap();
    rig.until("the wait", |r| matches!(r, Report::Status { status: DiscordStatus::Connecting, .. }));
    rig.until("the expiry", |r| matches!(r, Report::Status { status: DiscordStatus::NeedsAuthorization, .. }));
    FakeDiscord { seen: Arc::clone(&rig.seen), accepts: "fresh" }.serve(&rig.dir.join("discord-ipc-0"));
    thread::sleep(Duration::from_millis(300));
    assert!(rig.commands().is_empty(), "no prompt after the time is up");
}

#[test]
fn a_new_application_cancels_a_prompt_that_waits() {
    let rig = Rig::new(Some(Stored::new("123", "the-secret")), "fresh", vec![], true);
    rig.status(DiscordStatus::NeedsAuthorization);
    // This Discord never answers AUTHORIZE.
    let listener = UnixListener::bind(rig.dir.join("discord-ipc-1")).unwrap();
    std::fs::remove_file(rig.dir.join("discord-ipc-0")).unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut chunk = [0_u8; 4096];
        let mut first = true;
        while let Ok(n) = stream.read(&mut chunk) {
            if n == 0 {
                return;
            }
            if first {
                first = false;
                stream.write_all(&ipc::encode(FRAME, &json!({"cmd": "DISPATCH", "evt": "READY", "data": {}}))).unwrap();
            }
        }
    });
    rig.jobs.send(Job::Connect).unwrap();
    rig.until("the wait", |r| matches!(r, Report::Status { message: Some(m), .. } if m.contains("approval")));
    rig.jobs.send(Job::SetApp { client_id: "9".into(), client_secret: "s".into() }).unwrap();
    rig.until("the new application", |r| matches!(r, Report::Status { status: DiscordStatus::NeedsAuthorization, .. }));
    assert_eq!(store::load(&rig.dir.join(store::FILE)).unwrap().client_id, "9");
}

#[test]
fn a_missing_discord_publishes_one_waiting_state_not_two_that_alternate() {
    let rig = Rig::new(Some(authorized("good", FAR)), "good", vec![], false);
    thread::sleep(Duration::from_millis(400));
    let statuses: Vec<Report> = rig.reports.try_iter().filter(|r| matches!(r, Report::Status { .. })).collect();
    assert!(statuses.len() <= 2, "{statuses:?}");
}

mod through_control {
    use super::*;
    use control::testing::devices_rig;
    use control::{Control, CoreHandle, Mailbox, Message, Request, submitter};
    use model::{Command, State, StateStore};

    #[test]
    fn the_commands_reach_discord_and_the_state_follows_it() {
        let dir = temp_dir();
        FakeDiscord { seen: Arc::default(), accepts: "good" }.serve(&dir.join("discord-ipc-0"));
        store::save(&dir.join(store::FILE), &authorized("good", FAR)).unwrap();
        let rig = devices_rig();
        let (tx, rx) = mpsc::channel::<Message>();
        let state = State::new();
        let core = CoreHandle::new(state.clone(), submitter(tx.clone()));
        let settings = Settings { socket_dir: dir.clone(), store_path: dir.join(store::FILE), tokens: Box::new(FakeTokens { forms: Arc::default(), answers: Mutex::new(vec![]) }), retry: Duration::from_millis(50), authorize_for: Duration::from_secs(300) };
        let discord = crate::DiscordRuntime::spawn_with(settings, Mailbox::new(tx.clone(), crate::ID)).unwrap();
        let thread = Control::new(state, rig.runtime, StateStore::new(&dir), core.clone(), Vec::new()).register(discord).spawn(rx).unwrap();
        let send = |command: Command| {
            let (reply, outcome) = tokio::sync::oneshot::channel();
            tx.send(Message::Command(Request { command, owner: None, reply })).unwrap();
            outcome.blocking_recv().unwrap()
        };
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            for _ in 0..300 {
                if done() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            panic!("timed out waiting for {what}");
        };

        wait("the app flag", &|| core.state().discord.configured);
        wait("connected", &|| core.state().discord.status == DiscordStatus::Connected && !core.state().discord.input_devices.is_empty());
        assert_eq!(send(Command::SetDiscordDevices { input: Some("virtual chat".into()), output: Some("headphones".into()) }), Ok(()));
        wait("the devices", &|| core.state().discord.input_id.as_deref() == Some("vc") && core.state().discord.output_id.as_deref() == Some("hp"));
        assert!(send(Command::SetDiscordDevices { input: Some("Nope".into()), output: None }).is_err());
        assert_eq!(send(Command::SetDiscordMute { muted: true }), Ok(()));
        wait("mute", &|| core.state().discord.mute);
        assert_eq!(send(Command::SetDiscordDeaf { deafened: true }), Ok(()));
        wait("deaf", &|| core.state().discord.deaf);
        assert_eq!(send(Command::SetDiscordApp { client_id: String::new(), client_secret: String::new() }), Ok(()));
        wait("cleared", &|| !core.state().discord.configured && core.state().discord.status == DiscordStatus::Off && core.state().discord.input_devices.is_empty());
        assert!(send(Command::ConnectDiscord).is_err());

        tx.send(Message::Shutdown).unwrap();
        thread.join().unwrap();
        let saved = std::fs::read_to_string(dir.join("state.json")).unwrap_or_default();
        assert!(!saved.contains("iscord") && !saved.contains("the-secret"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
