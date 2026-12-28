// the line to a browser that lets mochy watch the page it opened, a small websocket client that only ever talks to this computer

use serde_json::{json, Value};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::TcpStream;
use std::time::Duration;

const WAIT: Duration = Duration::from_millis(150);
// far more than any answer, so a broken one can't eat all the memory
const LONGEST: usize = 64 * 1024 * 1024;

pub(super) struct Link {
    stream: TcpStream,
    // what came in and wasn't a whole piece yet
    raw: Vec<u8>,
    // the pieces of a message that comes in several
    message: Vec<u8>,
    sent: u64,
}

fn broken(why: &str) -> Error {
    Error::new(ErrorKind::InvalidData, why)
}

// asks the browser's own small web server something, used to find the page
pub(super) fn ask(port: u16, path: &str) -> Result<Value> {
    let mut stream = open(port)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
    let (mut raw, mut part) = (Vec::new(), [0u8; 4096]);
    loop {
        let whole = head_end(&raw).filter(|end| raw.len() >= end + body_length(&raw[..*end]));
        if let Some(end) = whole {
            return serde_json::from_slice(&raw[end..]).map_err(Error::other);
        }
        match stream.read(&mut part)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => raw.extend_from_slice(&part[..n]),
        }
    }
}

fn open(port: u16) -> Result<TcpStream> {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))
}

fn head_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|four| four == b"\r\n\r\n").map(|at| at + 4)
}

fn body_length(head: &[u8]) -> usize {
    let head = String::from_utf8_lossy(head).to_lowercase();
    head.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0)
}

impl Link {
    pub fn connect(port: u16, path: &str) -> Result<Self> {
        let mut stream = open(port)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: bW9jaHktc2lnbi1pbi0wMQ==\r\n\r\n")?;
        let (mut raw, mut part) = (Vec::new(), [0u8; 4096]);
        let end = loop {
            if let Some(end) = head_end(&raw) {
                break end;
            }
            match stream.read(&mut part)? {
                0 => return Err(ErrorKind::UnexpectedEof.into()),
                n => raw.extend_from_slice(&part[..n]),
            }
        };
        if !raw.starts_with(b"HTTP/1.1 101") {
            return Err(broken("the browser didn't pick up"));
        }
        raw.drain(..end);
        stream.set_read_timeout(Some(WAIT))?;
        Ok(Self { stream, raw, message: Vec::new(), sent: 0 })
    }

    // sends an order and gives back the number its answer will carry
    pub fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.sent += 1;
        self.write(1, json!({ "id": self.sent, "method": method, "params": params }).to_string().as_bytes())?;
        Ok(self.sent)
    }

    fn write(&mut self, kind: u8, bytes: &[u8]) -> Result<()> {
        // the mask is part of the format, and an empty one is fine for a line that never leaves this computer
        let mut frame = vec![0x80 | kind];
        match bytes.len() {
            n @ 0..=125 => frame.push(0x80 | n as u8),
            n @ 126..=65_535 => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        frame.extend_from_slice(&[0; 4]);
        frame.extend_from_slice(bytes);
        self.stream.write_all(&frame)
    }

    // the next thing the browser says, none when it's quiet for a moment
    pub fn next(&mut self) -> Result<Option<Value>> {
        let mut part = [0u8; 16 * 1024];
        loop {
            while let Some((is_last, kind, bytes)) = take_frame(&mut self.raw)? {
                match kind {
                    0..=2 => {
                        self.message.extend(bytes);
                        if is_last {
                            return serde_json::from_slice(&std::mem::take(&mut self.message)).map(Some).map_err(Error::other);
                        }
                    }
                    8 => return Err(ErrorKind::ConnectionAborted.into()),
                    9 => self.write(10, &bytes)?,
                    _ => {}
                }
            }
            match self.stream.read(&mut part) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.raw.extend_from_slice(&part[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

// takes one whole piece off the front, with whether it ends a message and what kind it is
fn take_frame(raw: &mut Vec<u8>) -> Result<Option<(bool, u8, Vec<u8>)>> {
    let [first, second, ..] = raw[..] else { return Ok(None) };
    let (start, length) = match second & 0x7f {
        126 if raw.len() >= 4 => (4, u16::from_be_bytes([raw[2], raw[3]]) as usize),
        127 if raw.len() >= 10 => (10, u64::from_be_bytes(raw[2..10].try_into().map_err(Error::other)?) as usize),
        126 | 127 => return Ok(None),
        n => (2, n as usize),
    };
    if length > LONGEST {
        return Err(broken("that answer is far too long"));
    }
    if raw.len() < start + length {
        return Ok(None);
    }
    let bytes = raw[start..start + length].to_vec();
    raw.drain(..start + length);
    Ok(Some((first & 0x80 != 0, first & 0x0f, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_of_every_length_are_put_together() {
        for length in [5usize, 126, 300, 70_000] {
            let mut frame = vec![0x81];
            match length {
                0..=125 => frame.push(length as u8),
                126..=65_535 => {
                    frame.push(126);
                    frame.extend_from_slice(&(length as u16).to_be_bytes());
                }
                _ => {
                    frame.push(127);
                    frame.extend_from_slice(&(length as u64).to_be_bytes());
                }
            }
            frame.extend(std::iter::repeat_n(b'a', length));
            let mut raw = frame[..frame.len() - 1].to_vec();
            assert!(take_frame(&mut raw).unwrap().is_none());
            raw.push(b'a');
            raw.extend([0x81, 0]);
            let (is_last, kind, bytes) = take_frame(&mut raw).unwrap().unwrap();
            assert_eq!((is_last, kind, bytes.len(), raw.len()), (true, 1, length, 2));
        }
    }
}
