//! One question and its answer over a connection, HTTP/1.1.

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use embedded_io_async::{Read, Write};

use crate::net::{Answer, Ask, Trouble};

const CHUNK: usize = 2048;

/// Reads by the line or by the lump.
struct Reader<'a, T> {
    io: &'a mut T,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
}

impl<T: Read> Reader<'_, T> {
    /// What's here, or what comes next. Empty at the end.
    async fn some(&mut self, most: usize) -> Result<&[u8], Trouble> {
        if self.at == self.end {
            self.end = self.io.read(&mut self.buffer).await.map_err(|_| Trouble::Garbled)?;
            self.at = 0;
        }
        let from = self.at;
        self.at = self.end.min(from.saturating_add(most));
        Ok(&self.buffer[from..self.at])
    }

    /// Without its line break. A line too long is cut off.
    async fn line(&mut self) -> Result<Vec<u8>, Trouble> {
        let mut line = Vec::new();
        loop {
            match self.some(1).await? {
                [] => return Err(Trouble::Garbled),
                [b'\n'] => break,
                [c] if line.len() < 1024 => line.push(*c),
                _ => {}
            }
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Ok(line)
    }

    async fn pass(&mut self, left: usize, body: &mut Body<'_>) -> Result<(), Trouble> {
        let end = body.length.saturating_add(left);
        while body.length < end {
            match self.some(end - body.length).await? {
                [] => return Err(Trouble::Garbled),
                some => body.take(some)?,
            }
        }
        Ok(())
    }
}

struct Body<'a> {
    bytes: Vec<u8>,
    length: usize,
    status: u16,
    ask: &'a Ask<'a>,
}

impl Body<'_> {
    fn take(&mut self, some: &[u8]) -> Result<(), Trouble> {
        self.length += some.len();
        match self.ask.arrived {
            Some(arrived) => arrived(self.status, some),
            None if self.length > self.ask.limit => return Err(Trouble::TooLong),
            None => self.bytes.extend_from_slice(some),
        }
        Ok(())
    }
}

pub async fn talk<T: Read + Write>(io: &mut T, host: &str, path: &str, ask: &Ask<'_>) -> Result<Answer, Trouble> {
    let mut head = format!("{} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n", ask.method);
    for (name, value) in ask.headers {
        head += &format!("{name}: {value}\r\n");
    }
    if !ask.body.is_empty() || ask.method != "GET" {
        head += &format!("Content-Length: {}\r\n", ask.body.len());
    }
    head += "\r\n";
    // In one go where it's small, for speakers that expect it to come so.
    let mut first = head.into_bytes();
    let with = ask.body.len().min(CHUNK);
    first.extend_from_slice(&ask.body[..with]);
    let gone = |_| Trouble::Unreachable;
    io.write_all(&first).await.map_err(gone)?;
    io.write_all(&ask.body[with..]).await.map_err(gone)?;
    io.flush().await.map_err(gone)?;

    let mut r = Reader { io, buffer: vec![0; CHUNK], at: 0, end: 0 };
    loop {
        let line = r.line().await?;
        let status = core::str::from_utf8(&line).ok().and_then(|l| l.split(' ').nth(1)?.parse::<u16>().ok());
        let status = status.ok_or(Trouble::Garbled)?;
        let (mut length, mut chunked) = (None, false);
        loop {
            let line = r.line().await?;
            if line.is_empty() {
                break;
            }
            let Some((name, value)) = core::str::from_utf8(&line).ok().and_then(|l| l.split_once(':')) else { continue };
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().ok();
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value.to_ascii_lowercase().contains("chunked");
            }
        }
        // "Hold on", and then the real one.
        if (100..200).contains(&status) {
            continue;
        }
        let mut body = Body { bytes: Vec::new(), length: 0, status, ask };
        // These two never have one, whatever they say of it.
        if matches!(status, 204 | 304) {
            (length, chunked) = (Some(0), false);
        }
        if chunked {
            loop {
                let line = r.line().await?;
                let size = core::str::from_utf8(&line).ok().and_then(|l| l.split(';').next());
                let size = size.and_then(|s| usize::from_str_radix(s.trim(), 16).ok()).ok_or(Trouble::Garbled)?;
                if size == 0 {
                    break;
                }
                r.pass(size, &mut body).await?;
                r.line().await?;
            }
        } else if let Some(length) = length {
            r.pass(length, &mut body).await?;
        } else {
            loop {
                match r.some(usize::MAX).await? {
                    [] => break,
                    some => body.take(some)?,
                }
            }
        }
        return Ok(Answer { status, body: body.bytes });
    }
}
