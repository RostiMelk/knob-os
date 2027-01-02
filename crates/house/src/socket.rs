//! Texts back and forth over one connection: a WebSocket, from the side that
//! asks for it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use embassy_time::Instant;
use embedded_io_async::{Read, Write};

use crate::base64;
use crate::net::Trouble;

const CHUNK: usize = 4096;
/// The most there can be in one text.
const MOST: usize = 1024 * 1024;

const TEXT: u8 = 1;
const BYE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
const LAST: u8 = 0x80;
const MASKED: u8 = 0x80;

pub struct Socket<'a, T, R> {
    io: &'a mut T,
    random: R,
    chunk: Vec<u8>,
    /// What has come and isn't taken yet.
    here: Vec<u8>,
    /// A text that comes in parts.
    text: Vec<u8>,
    /// What to answer to a ping, along with the next thing to say.
    owed: Option<Vec<u8>>,
    heard_at: Instant,
}

impl<'a, T: Read + Write, R: Fn() -> u32> Socket<'a, T, R> {
    /// If the server doesn't want to, it's the status it gives.
    pub async fn open(io: &'a mut T, host: &str, path: &str, headers: &[(&str, &str)], random: R) -> Result<Result<Self, u16>, Trouble> {
        let nonce: Vec<u8> = (0..4).flat_map(|_| random().to_le_bytes()).collect();
        let mut ask = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {}\r\n",
            base64::encode(&nonce)
        );
        for (name, value) in headers {
            ask += &format!("{name}: {value}\r\n");
        }
        ask += "\r\n";
        let mut socket = Socket { io, random, chunk: vec![0; CHUNK], here: Vec::new(), text: Vec::new(), owed: None, heard_at: Instant::now() };
        socket.write(ask.as_bytes()).await?;
        let end = loop {
            if let Some(end) = socket.here.windows(4).position(|w| w == b"\r\n\r\n") {
                break end + 4;
            }
            socket.more().await?;
        };
        let head = core::str::from_utf8(&socket.here[..end]).map_err(|_| Trouble::Garbled)?;
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or(Trouble::Garbled)?;
        socket.here.drain(..end);
        // The server has shown who it is already, so what it makes of the key
        // proves nothing more.
        Ok(if status == 101 { Ok(socket) } else { Err(status) })
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), Trouble> {
        self.io.write_all(bytes).await.map_err(|_| Trouble::Unreachable)?;
        self.io.flush().await.map_err(|_| Trouble::Unreachable)
    }

    async fn more(&mut self) -> Result<(), Trouble> {
        match self.io.read(&mut self.chunk).await {
            Ok(n @ 1..) if self.here.len() + n <= MOST + CHUNK => {
                self.here.extend_from_slice(&self.chunk[..n]);
                self.heard_at = Instant::now();
                Ok(())
            }
            Ok(1..) => Err(Trouble::TooLong),
            Ok(0) | Err(_) => Err(Trouble::Unreachable),
        }
    }

    async fn send(&mut self, kind: u8, bytes: &[u8]) -> Result<(), Trouble> {
        let mask = (self.random)().to_le_bytes();
        let mut frame = Vec::with_capacity(bytes.len() + 14);
        frame.push(LAST | kind);
        match bytes.len() {
            n @ 0..126 => frame.push(MASKED | n as u8),
            n @ 126..0x1_0000 => {
                frame.push(MASKED | 126);
                frame.extend((n as u16).to_be_bytes());
            }
            n => {
                frame.push(MASKED | 127);
                frame.extend((n as u64).to_be_bytes());
            }
        }
        frame.extend(mask);
        frame.extend(bytes.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        self.write(&frame).await
    }

    async fn settle(&mut self) -> Result<(), Trouble> {
        match self.owed.take() {
            Some(owed) => self.send(PONG, &owed).await,
            None => Ok(()),
        }
    }

    pub async fn say(&mut self, text: &str) -> Result<(), Trouble> {
        self.settle().await?;
        self.send(TEXT, text.as_bytes()).await
    }

    /// Asks if anyone's still there. `hear` notices what comes back.
    pub async fn ping(&mut self) -> Result<(), Trouble> {
        self.settle().await?;
        self.send(PING, &[]).await
    }

    /// When anything last came, even if there's nothing to say about it.
    pub fn heard_at(&self) -> Instant {
        self.heard_at
    }

    /// The next text. Can be given up at any time and loses nothing.
    pub async fn hear(&mut self) -> Result<String, Trouble> {
        loop {
            while let Some((head, payload)) = self.frame()? {
                match head & 15 {
                    BYE => return Err(Trouble::Unreachable),
                    PING => self.owed = Some(payload),
                    PONG => {}
                    _ => {
                        self.text.extend(payload);
                        if self.text.len() > MOST {
                            return Err(Trouble::TooLong);
                        }
                        if head & LAST != 0 {
                            return String::from_utf8(core::mem::take(&mut self.text)).map_err(|_| Trouble::Garbled);
                        }
                    }
                }
            }
            self.more().await?;
        }
    }

    /// The next one, if all of it is here.
    fn frame(&mut self) -> Result<Option<(u8, Vec<u8>)>, Trouble> {
        let here = &self.here;
        let [head, length, ..] = here[..] else { return Ok(None) };
        let wide = |n: usize| here.get(2..2 + n).map(|b| b.iter().fold(0u64, |all, b| all << 8 | *b as u64));
        let (start, length) = match length {
            126 => (4, wide(2)),
            127 => (10, wide(8)),
            // Only our side has to mask.
            MASKED.. => return Err(Trouble::Garbled),
            n => (2, Some(n as u64)),
        };
        let Some(length) = length else { return Ok(None) };
        if length > MOST as u64 {
            return Err(Trouble::TooLong);
        }
        let end = start + length as usize;
        if here.len() < end {
            return Ok(None);
        }
        let payload = here[start..end].to_vec();
        self.here.drain(..end);
        Ok(Some((head, payload)))
    }
}
