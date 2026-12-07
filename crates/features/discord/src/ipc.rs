//! Discord's local IPC: a Unix socket named `discord-ipc-0` to `-9` in the temp folder, carrying
//! frames of a u32 LE opcode, a u32 LE length and a JSON body.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

pub const HANDSHAKE: u32 = 0;
pub const FRAME: u32 = 1;
pub const CLOSE: u32 = 2;
pub const PING: u32 = 3;
pub const PONG: u32 = 4;

const MAX_BODY: usize = 1 << 20;
const SOCKETS: u32 = 10;
const WRITE_WITHIN: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub op: u32,
    pub body: Value,
}

pub fn encode(op: u32, body: &Value) -> Vec<u8> {
    let body = body.to_string();
    let mut bytes = Vec::with_capacity(8 + body.len());
    bytes.extend_from_slice(&op.to_le_bytes());
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(body.as_bytes());
    bytes
}

/// Bytes read so far. A read may end anywhere, so frames are taken out only when complete.
#[derive(Default)]
pub struct FrameBuffer {
    bytes: Vec<u8>,
}

impl FrameBuffer {
    pub fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn next_frame(&mut self) -> Result<Option<Frame>, String> {
        if self.bytes.len() < 8 {
            return Ok(None);
        }
        let op = u32::from_le_bytes([self.bytes[0], self.bytes[1], self.bytes[2], self.bytes[3]]);
        let len = u32::from_le_bytes([self.bytes[4], self.bytes[5], self.bytes[6], self.bytes[7]]) as usize;
        if len > MAX_BODY {
            return Err("Discord sent a frame that is too large".to_string());
        }
        if self.bytes.len() < 8 + len {
            return Ok(None);
        }
        let body = serde_json::from_slice(&self.bytes[8..8 + len]).map_err(|_| "Discord sent a frame that is not JSON".to_string())?;
        self.bytes.drain(..8 + len);
        Ok(Some(Frame { op, body }))
    }
}

pub struct Connection {
    stream: UnixStream,
    buffer: FrameBuffer,
}

impl Connection {
    /// The first of the ten sockets that accepts a connection. None when Discord is not running.
    pub fn open(dir: &Path) -> Option<Connection> {
        (0..SOCKETS).find_map(|n| {
            let path: PathBuf = dir.join(format!("discord-ipc-{n}"));
            UnixStream::connect(path).ok()
        }).and_then(|stream| {
            stream.set_write_timeout(Some(WRITE_WITHIN)).ok()?;
            Some(Connection { stream, buffer: FrameBuffer::default() })
        })
    }

    pub fn send(&mut self, op: u32, body: &Value) -> Result<(), String> {
        self.stream.write_all(&encode(op, body)).map_err(|e| format!("cannot write to Discord: {e}"))
    }

    /// The next whole frame, waiting up to `wait` for bytes. None when the wait ended first.
    pub fn next_frame(&mut self, wait: Duration) -> Result<Option<Frame>, String> {
        if let Some(frame) = self.buffer.next_frame()? {
            return Ok(Some(frame));
        }
        self.stream.set_read_timeout(Some(wait.max(Duration::from_millis(1)))).map_err(|e| e.to_string())?;
        let mut chunk = [0_u8; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => Err("Discord closed the connection".to_string()),
            Ok(n) => {
                self.buffer.push(&chunk[..n]);
                self.buffer.next_frame()
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(None),
            Err(e) => Err(format!("cannot read from Discord: {e}")),
        }
    }
}
