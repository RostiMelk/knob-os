//! Asking for things over CoAP (RFC 7252), which is HTTP for small packets.

use alloc::string::String;
use alloc::vec::Vec;

use embassy_time::{Duration, with_timeout};

use super::dtls::Session;
use crate::net::{Trouble, Wire};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Method {
    Get = 1,
    Post = 2,
    Put = 3,
}

const CONFIRM: u8 = 0;
const ACKNOWLEDGE: u8 = 2;
const URI_PATH: u8 = 11;
const PAYLOAD: u8 = 0xff;

pub struct Client<W> {
    session: Session<W>,
    last: u16,
}

/// `kind`, `code`, the number it answers, its token and what comes after.
fn read(packet: &[u8]) -> Option<(u8, u8, u16, &[u8], &[u8])> {
    let (head, rest) = packet.split_at_checked(4)?;
    let (token, rest) = rest.split_at_checked((head[0] & 15) as usize)?;
    Some((head[0] >> 4 & 3, head[1], u16::from_be_bytes([head[2], head[3]]), token, rest))
}

/// Past the options.
fn payload(mut rest: &[u8]) -> Option<&[u8]> {
    loop {
        let Some((&first, after)) = rest.split_first() else { return Some(&[]) };
        if first == PAYLOAD {
            return Some(after);
        }
        let mut at = 0;
        let mut long = |short: u8| {
            let more = match short {
                13 => 1,
                14 => 2,
                _ => return Some(short as usize),
            };
            let n = after.get(at..at + more)?.iter().fold(0, |n, b| n << 8 | *b as usize);
            at += more;
            Some(n + if more == 1 { 13 } else { 269 })
        };
        long(first >> 4)?;
        let length = long(first & 15)?;
        rest = after.get(at + length..)?;
    }
}

fn write(kind: u8, code: u8, number: u16, path: &str, body: &str) -> Vec<u8> {
    let token = number.to_be_bytes();
    let mut out = Vec::from([1 << 6 | kind << 4 | 2, code, token[0], token[1], token[0], token[1]]);
    let mut option = URI_PATH;
    for part in path.split('/') {
        // Ours are all numbers, shorter than 13.
        out.push(option << 4 | part.len() as u8);
        out.extend_from_slice(part.as_bytes());
        option = 0;
    }
    if !body.is_empty() {
        out.push(PAYLOAD);
        out.extend_from_slice(body.as_bytes());
    }
    out
}

impl<W: Wire> Client<W> {
    pub fn new(session: Session<W>, number: u16) -> Client<W> {
        Client { session, last: number }
    }

    /// Like `15001/65537`.
    pub async fn ask(&mut self, method: Method, path: &str, body: &str) -> Result<String, Trouble> {
        self.last = self.last.wrapping_add(1);
        let number = self.last;
        let packet = write(CONFIRM, method as u8, number, path, body);
        let mut wait = Duration::from_secs(2);
        self.session.say(&packet).await?;
        let mut arrived = false;
        loop {
            let Ok(heard) = with_timeout(wait, self.session.listen()).await else {
                if wait >= Duration::from_secs(8) {
                    return Err(Trouble::Slow);
                }
                wait *= 2;
                if !arrived {
                    self.session.say(&packet).await?;
                }
                continue;
            };
            let heard = heard?;
            let Some((kind, code, theirs, token, rest)) = read(&heard) else { continue };
            if kind == CONFIRM {
                let [a, b] = theirs.to_be_bytes();
                self.session.say(&[1 << 6 | ACKNOWLEDGE << 4, 0, a, b]).await?;
            }
            if kind == ACKNOWLEDGE && code == 0 && theirs == number {
                // The answer itself comes later.
                arrived = true;
            }
            if token != number.to_be_bytes() || code == 0 {
                continue;
            }
            return match code >> 5 {
                2 => String::from_utf8(payload(rest).ok_or(Trouble::Garbled)?.into()).map_err(|_| Trouble::Garbled),
                _ => Err(Trouble::Refused),
            };
        }
    }
}
