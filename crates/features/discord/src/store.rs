//! `discord.json` in the support folder: the application's client ID and secret, the tokens and
//! the devices the user chose last. Readable by the user only. Nothing here goes in the state or the logs.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde_json::{Value, json};

pub const FILE: &str = "discord.json";

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Stored {
    pub client_id: String,
    pub client_secret: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    /// Seconds since the Unix epoch.
    pub expires_at: u64,
    /// Discord device ids, applied again when the app reconnects.
    pub input: Option<String>,
    pub output: Option<String>,
}

impl Stored {
    pub fn new(client_id: &str, client_secret: &str) -> Stored {
        Stored { client_id: client_id.to_string(), client_secret: client_secret.to_string(), ..Stored::default() }
    }

    pub fn has_tokens(&self) -> bool {
        self.access_token.is_some() || self.refresh_token.is_some()
    }

    pub fn clear_tokens(&mut self) {
        self.access_token = None;
        self.refresh_token = None;
        self.expires_at = 0;
    }

    fn to_json(&self) -> Value {
        json!({
            "clientId": self.client_id,
            "clientSecret": self.client_secret,
            "accessToken": self.access_token,
            "refreshToken": self.refresh_token,
            "expiresAt": self.expires_at,
            "input": self.input,
            "output": self.output,
        })
    }

    fn from_json(value: &Value) -> Option<Stored> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
        Some(Stored {
            client_id: text("clientId")?,
            client_secret: text("clientSecret")?,
            access_token: text("accessToken"),
            refresh_token: text("refreshToken"),
            expires_at: value.get("expiresAt").and_then(Value::as_u64).unwrap_or(0),
            input: text("input"),
            output: text("output"),
        })
    }
}

/// None when the file is missing or unreadable: the application is then not set up.
pub fn load(path: &Path) -> Option<Stored> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Stored::from_json(&value),
        Err(_) => {
            tracing::warn!("{FILE} is not valid JSON, ignoring it");
            None
        }
    }
}

/// Writes through a temp file created with mode 0600 and renames it over the old one.
pub fn save(path: &Path, stored: &Stored) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    let _ = fs::remove_file(&temp);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    let written = file.write_all(stored.to_json().to_string().as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn remove(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        if e.kind() != io::ErrorKind::NotFound {
            tracing::warn!("cannot remove {FILE}: {e}");
        }
    }
}
