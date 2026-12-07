//! Discord's OAuth token endpoint, called through `/usr/bin/curl` so no HTTP client is linked.
//! The form goes to curl on stdin, so the secret and the code are never in its arguments.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

const ENDPOINT: &str = "https://discord.com/api/oauth2/token";
/// Discord checks the redirect of the code exchange against the application's list.
pub const REDIRECT_URI: &str = "http://localhost";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub access_token: String,
    pub refresh_token: String,
    /// Seconds since the Unix epoch.
    pub expires_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TokenError {
    /// `invalid_grant`: the code or the refresh token is no longer valid.
    Rejected(String),
    /// `invalid_client`: Discord does not accept the application's ID or secret.
    BadClient(String),
    /// No usable answer, or one that may pass: curl failed, rate limits, timeouts, Discord's own problems.
    Unavailable(String),
}

pub trait TokenClient: Send {
    fn post(&self, form: &[(&str, &str)]) -> Result<String, TokenError>;
}

pub struct Curl;

impl TokenClient for Curl {
    fn post(&self, form: &[(&str, &str)]) -> Result<String, TokenError> {
        let unavailable = |what: &str, e: std::io::Error| TokenError::Unavailable(format!("{what}: {e}"));
        let mut child = Command::new("/usr/bin/curl")
            .arg("-q")
            .args(["--silent", "--show-error", "--max-time", "20", "--request", "POST"])
            .args(["--user-agent", concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"))])
            .args(["--write-out", "\n%{http_code}", "--data", "@-", ENDPOINT])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| unavailable("cannot run curl", e))?;
        let body = form_encode(form);
        child.stdin.take().ok_or_else(|| TokenError::Unavailable("curl has no input".to_string()))?
            .write_all(body.as_bytes())
            .map_err(|e| unavailable("cannot write to curl", e))?;
        let output = child.wait_with_output().map_err(|e| unavailable("curl failed", e))?;
        if !output.status.success() {
            let why = String::from_utf8_lossy(&output.stderr);
            return Err(TokenError::Unavailable(why.lines().next().unwrap_or("curl failed").to_string()));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
        answer(code.trim().parse().unwrap_or(0), body)
    }
}

pub fn answer(status: u16, body: &str) -> Result<String, TokenError> {
    match status {
        200..=299 => Ok(body.to_string()),
        400 | 401 => {
            let value: Option<Value> = serde_json::from_str(body).ok();
            let code = value.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str);
            let why = problem(body).unwrap_or_else(|| format!("Discord answered {status}"));
            match code {
                Some("invalid_grant") => Err(TokenError::Rejected(why)),
                Some("invalid_client") => Err(TokenError::BadClient(why)),
                _ => Err(TokenError::Unavailable(why)),
            }
        }
        _ => Err(TokenError::Unavailable(format!("Discord answered {status}"))),
    }
}

fn problem(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    text("error_description").or_else(|| text("error")).or_else(|| text("message"))
}

pub fn form_encode(form: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (name, value) in form {
        if !out.is_empty() {
            out.push('&');
        }
        percent_encode(name, &mut out);
        out.push('=');
        percent_encode(value, &mut out);
    }
    out
}

fn percent_encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
}

pub fn parse_grant(body: &str, now: u64) -> Result<Grant, TokenError> {
    let value: Value = serde_json::from_str(body).map_err(|_| TokenError::Unavailable("Discord sent an answer that is not JSON".to_string()))?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(access_token), Some(refresh_token)) = (text("access_token"), text("refresh_token")) else {
        return Err(TokenError::Unavailable("Discord sent no tokens".to_string()));
    };
    let lifetime = value.get("expires_in").and_then(Value::as_u64).unwrap_or(0);
    Ok(Grant { access_token, refresh_token, expires_at: now + lifetime })
}

pub fn exchange_code(client: &dyn TokenClient, id: &str, secret: &str, code: &str, now: u64) -> Result<Grant, TokenError> {
    let form = [("client_id", id), ("client_secret", secret), ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", REDIRECT_URI)];
    parse_grant(&client.post(&form)?, now)
}

pub fn refresh(client: &dyn TokenClient, id: &str, secret: &str, refresh_token: &str, now: u64) -> Result<Grant, TokenError> {
    let form = [("client_id", id), ("client_secret", secret), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)];
    parse_grant(&client.post(&form)?, now)
}
