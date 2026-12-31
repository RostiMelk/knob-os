//! A name for the knob on the network it's on, for what should still lead there
//! once its address has changed. It's asked for over mDNS (RFC 6762).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

/// Where everyone hears everyone's questions and answers.
pub const EVERYONE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);

const A: u16 = 1;
const AAAA: u16 = 28;
const NSEC: u16 = 47;
const ANY: u16 = 255;
/// Of what kind the names are, and that this is all there is to know.
const IN: u16 = 1;
const ALL: u16 = 0x8000;
/// How long they may keep it, in seconds.
const KEEP: u32 = 120;

/// Each knob has its own, the same as its network during setup.
pub fn of(mac: [u8; 6]) -> String {
    format!("knob-{:02x}{:02x}.local", mac[4], mac[5])
}

fn written(name: &str) -> impl Iterator<Item = u8> {
    name.split('.').flat_map(|part| core::iter::once(part.len() as u8).chain(part.bytes())).chain([0])
}

/// Tells everyone, whether they asked or not.
pub fn tell(name: &str, us: Ipv4Addr) -> Vec<u8> {
    let mut out = Vec::from([0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 1]);
    answer(&mut out, name, us, IN | ALL, KEEP);
    out
}

fn answer(out: &mut Vec<u8>, name: &str, us: Ipv4Addr, class: u16, keep: u32) {
    let mut record = |kind: u16, data: &[u8]| {
        out.extend(written(name));
        out.extend(kind.to_be_bytes().into_iter().chain(class.to_be_bytes()).chain(keep.to_be_bytes()));
        out.extend((data.len() as u16).to_be_bytes());
        out.extend(data);
    };
    record(A, &us.octets());
    // Or they'd wait for one of the new kind.
    let nothing_else: Vec<u8> = written(name).chain([0, 1, 0x80 >> A]).collect();
    record(NSEC, &nothing_else);
}

/// What to say if they ask for `name`, and to whom.
pub fn resolve(asked: &[u8], from: SocketAddrV4, name: &str, us: Ipv4Addr) -> Option<(Vec<u8>, SocketAddrV4)> {
    let short = |at: usize| Some(u16::from_be_bytes(asked.get(at..at + 2)?.try_into().ok()?));
    if short(2)? & 0x8000 != 0 {
        return None;
    }
    let mut at = 12;
    for _ in 0..short(4)? {
        let (ours, after) = is(name, asked, at)?;
        let (kind, class) = (short(after)?, short(after + 2)?);
        at = after + 4;
        if !ours || !matches!(kind, A | AAAA | ANY) || class & !ALL != IN {
            continue;
        }
        if from.port() == EVERYONE.port() {
            return Some((tell(name, us), EVERYONE));
        }
        // They only know DNS: they want to hear their question again, and must
        // not keep the answer for long.
        let mut out = Vec::from([asked[0], asked[1], 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 1]);
        out.extend(written(name).chain(kind.to_be_bytes()).chain(IN.to_be_bytes()));
        answer(&mut out, name, us, IN, 10);
        return Some((out, from));
    }
    None
}

/// Whether that's the name at `at`, and where it ends.
fn is(name: &str, asked: &[u8], mut at: usize) -> Option<(bool, usize)> {
    let mut name = written(name);
    let (mut same, mut end, mut limit) = (true, None, at);
    loop {
        let n = *asked.get(at)?;
        // It goes on where another one did. Only ever further back, or it might
        // never end.
        if n >= 0xc0 {
            end = end.or(Some(at + 2));
            at = (n as usize & 0x3f) << 8 | *asked.get(at + 1)? as usize;
            (at < limit).then_some(())?;
            limit = at;
            continue;
        }
        let past = at + 1 + n as usize;
        for byte in asked.get(at..past)? {
            same &= name.next().is_some_and(|b| b.eq_ignore_ascii_case(byte));
        }
        at = past;
        if n == 0 {
            return Some((same, end.unwrap_or(at)));
        }
    }
}
