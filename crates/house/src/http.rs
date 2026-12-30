//! One question and its answer over a connection, HTTP/1.1.

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use embedded_io_async::{Read, Write};

use crate::net::{Ask, Trouble};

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

    async fn pass(&mut self, mut left: usize, take: &mut impl FnMut(&[u8]) -> Result<(), Trouble>) -> Result<(), Trouble> {
        while left > 0 {
            let some = self.some(left).await?;
            if some.is_empty() {
                return Err(Trouble::Garbled);
            }
            left -= some.len();
            take(some)?;
        }
        Ok(())
    }
}

/// Asks, and hands over the body of the answer as it comes in, if the status
/// says it's what was asked for. Gives back the status.
pub async fn talk<T: Read + Write>(
    io: &mut T,
    host: &str,
    path: &str,
    ask: &Ask<'_>,
    mut take: impl FnMut(u16, &[u8]) -> Result<(), Trouble>,
) -> Result<u16, Trouble> {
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
        let mut take = |some: &[u8]| take(status, some);
        if status == 204 || status == 304 {
        } else if chunked {
            loop {
                let line = r.line().await?;
                let size = core::str::from_utf8(&line).ok().and_then(|l| l.split(';').next());
                let size = size.and_then(|s| usize::from_str_radix(s.trim(), 16).ok()).ok_or(Trouble::Garbled)?;
                if size == 0 {
                    break;
                }
                r.pass(size, &mut take).await?;
                r.line().await?;
            }
        } else if let Some(length) = length {
            r.pass(length, &mut take).await?;
        } else {
            loop {
                match r.some(usize::MAX).await? {
                    [] => break,
                    some => take(some)?,
                }
            }
        }
        return Ok(status);
    }
}
