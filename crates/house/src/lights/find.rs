//! Finding the gateway: everything on the network that speaks CoAP says so when
//! asked over mDNS (RFC 6762), and this one's name starts with `gw-`.

use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_time::Duration;

use crate::net::Net;

const EVERYONE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);
/// Who offers `_coap._udp.local`? One question, and answers straight to us.
pub const QUESTION: &[u8] = b"\0\0\0\0\0\x01\0\0\0\0\0\0\x05_coap\x04_udp\x05local\0\0\x0c\x80\x01";

pub async fn gateway(net: &impl Net) -> Option<Ipv4Addr> {
    for _ in 0..3 {
        if let Some(answer) = net.shout(EVERYONE, QUESTION, Duration::from_millis(1500)).await
            && let Some(at) = read(&answer)
        {
            return Some(at);
        }
    }
    None
}

/// The address in an answer, if it's from a gateway.
pub fn read(answer: &[u8]) -> Option<Ipv4Addr> {
    let short = |at: usize| Some(u16::from_be_bytes(answer.get(at..at + 2)?.try_into().ok()?) as usize);
    // Names are parts with their lengths, and can end in where to read on.
    let past = |mut at: usize| loop {
        match *answer.get(at)? {
            0 => return Some(at + 1),
            n if n >= 0xc0 => return Some(at + 2),
            n => at += 1 + n as usize,
        }
    };
    answer.windows(4).find(|w| w[1..].eq_ignore_ascii_case(b"gw-"))?;
    let mut at = 12;
    for _ in 0..short(4)? {
        at = past(at)? + 4;
    }
    for _ in 0..short(6)? + short(8)? + short(10)? {
        at = past(at)?;
        let (kind, length) = (short(at)?, short(at + 8)?);
        let data = answer.get(at + 10..at + 10 + length)?;
        if let (1, [a, b, c, d]) = (kind, data) {
            return Some(Ipv4Addr::new(*a, *b, *c, *d));
        }
        at += 10 + length;
    }
    None
}
