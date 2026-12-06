//! A minimal HTTP and WebSocket client over `std::net`, enough to test the API without
//! another dependency.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub struct Response {
    pub status: u16,
    pub headers: String,
    pub body: String,
    pub body_bytes: Vec<u8>,
}

fn read_head(stream: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

fn status_of(head: &str) -> u16 {
    head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn connect(port: u16) -> io::Result<TcpStream> {
    let stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    Ok(stream)
}

/// One request with `Connection: close`. `extra` holds additional header lines.
pub fn http(port: u16, method: &str, path: &str, extra: &[&str], body: &str) -> io::Result<Response> {
    http_bytes(port, method, path, extra, body.as_bytes())
}

pub fn http_bytes(port: u16, method: &str, path: &str, extra: &[&str], body: &[u8]) -> io::Result<Response> {
    let mut stream = connect(port)?;
    let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    if !extra.iter().any(|h| h.to_ascii_lowercase().starts_with("content-length:")) {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    if !extra.iter().any(|h| h.to_ascii_lowercase().starts_with("host:")) {
        request.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for header in extra {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    // One write, so a server that answers before reading the body still has the
    // whole request buffered and closes without resetting the connection.
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(body);
    stream.write_all(&bytes)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw.len(), |at| at + 4);
    let headers = String::from_utf8_lossy(&raw[..split]).trim_end().to_string();
    let body_bytes = raw[split..].to_vec();
    Ok(Response { status: status_of(&headers), headers, body: String::from_utf8_lossy(&body_bytes).into_owned(), body_bytes })
}

pub struct WebSocket {
    stream: TcpStream,
}

impl WebSocket {
    pub fn connect(port: u16, path_and_query: &str, extra: &[&str]) -> io::Result<WebSocket> {
        let mut stream = connect(port)?;
        let mut request = format!(
            "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n"
        );
        for header in extra {
            request.push_str(header);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes())?;
        let head = read_head(&mut stream)?;
        if status_of(&head) != 101 {
            return Err(io::Error::other(format!("upgrade refused: {}", head.lines().next().unwrap_or(""))));
        }
        Ok(WebSocket { stream })
    }

    pub fn send_text(&mut self, text: &str) -> io::Result<()> {
        let payload = text.as_bytes();
        let mut frame = vec![0x81_u8];
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n < 65536 => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        // Client frames are masked; a zero key leaves the payload as is.
        frame.extend_from_slice(&[0, 0, 0, 0]);
        frame.extend_from_slice(payload);
        self.stream.write_all(&frame)
    }

    pub fn read_text(&mut self) -> io::Result<Option<String>> {
        loop {
            let mut head = [0_u8; 2];
            self.stream.read_exact(&mut head)?;
            let opcode = head[0] & 0x0f;
            let length = match head[1] & 0x7f {
                126 => {
                    let mut bytes = [0_u8; 2];
                    self.stream.read_exact(&mut bytes)?;
                    usize::from(u16::from_be_bytes(bytes))
                }
                127 => {
                    let mut bytes = [0_u8; 8];
                    self.stream.read_exact(&mut bytes)?;
                    usize::try_from(u64::from_be_bytes(bytes)).map_err(io::Error::other)?
                }
                n => usize::from(n),
            };
            let mut payload = vec![0_u8; length];
            self.stream.read_exact(&mut payload)?;
            match opcode {
                0x1 => return Ok(Some(String::from_utf8_lossy(&payload).into_owned())),
                0x8 => return Ok(None),
                _ => {}
            }
        }
    }
}
