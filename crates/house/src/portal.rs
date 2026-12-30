//! The knob's own network, which a phone joins to tell it about the real one.
//!
//! Everything here is bytes in, bytes out: whoever has the sockets passes on
//! what phones ask on ports 53 (names), 67 (addresses) and 80 (the page).

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use edge_dhcp::server::{Server, ServerOptions};
use edge_dhcp::{Options, Packet};
use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};
use shell::gfx::Code;

pub const US: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);

/// Name and password for the knob's network, new ones each time: whoever sees
/// the screen can join, and nobody else reads along.
pub fn own(mac: [u8; 6], mut random: impl FnMut() -> u32) -> (String, String) {
    // It can be read out loud, and typed without changing the keyboard. There
    // are 30,000 billion of them, for a network that's there for minutes.
    const FIRST: &[u8] = b"bdfghjklmnprstvwz";
    const THEN: &[u8] = b"aeiou";
    let key = (0..14)
        .map(|i| if i % 2 == 0 { FIRST } else { THEN })
        .map(|some| some[random() as usize % some.len()] as char)
        .collect();
    (format!("Knob {:02X}{:02X}", mac[4], mac[5]), key)
}

/// What a phone's camera reads as "join this network".
pub fn code(name: &str, key: &str) -> Code {
    draw(&format!("WIFI:T:WPA;S:{name};P:{key};;"))
}

/// For our own texts, which are short.
pub fn draw(text: &str) -> Code {
    const V: Version = Version::new(6);
    let (mut a, mut b) = ([0; V.buffer_len()], [0; V.buffer_len()]);
    let code = QrCode::encode_text(text, &mut a, &mut b, QrCodeEcc::Medium, Version::MIN, V, None, true)
        .expect("it's short");
    let side = code.size();
    let mut rows = [0; 41];
    for (y, row) in rows.iter_mut().enumerate().take(side as usize) {
        *row = (0..side).filter(|x| code.get_module(*x, y as i32)).fold(0, |row, x| row | 1 << x);
    }
    Code { side: side as u8, rows }
}

/// Every name leads to the knob. That's how phones find out that they should
/// open its page.
pub fn resolve(query: &[u8]) -> Option<Vec<u8>> {
    const HEAD: usize = 12;
    if query.len() < HEAD || query[2] & 0x80 != 0 || query[4..6] != [0, 1] {
        return None;
    }
    let mut at = HEAD;
    while *query.get(at)? != 0 {
        at += *query.get(at)? as usize + 1;
    }
    let end = at + 5;
    let question = query.get(HEAD..end)?;
    // Only for addresses of the old kind. For the new kind, and all else, there's
    // nothing.
    let known = question[question.len() - 4..] == [0, 1, 0, 1];
    let mut out = vec![query[0], query[1], 0x84 | query[2] & 1, 0x80, 0, 1, 0, known as u8, 0, 0, 0, 0];
    out.extend_from_slice(question);
    if known {
        out.extend_from_slice(&[0xC0, HEAD as u8, 0, 1, 0, 1, 0, 0, 0, 10, 0, 4]);
        out.extend_from_slice(&US.octets());
    }
    Some(out)
}

/// Hands out addresses.
pub struct Addresses<F>(Server<F, 8>);

impl<F: FnMut() -> u64> Addresses<F> {
    /// `now` is in seconds.
    pub fn new(now: F) -> Self {
        Addresses(Server::new(now, US))
    }

    /// What to send to everyone on port 68.
    pub fn answer(&mut self, request: &[u8]) -> Option<Vec<u8>> {
        let request = Packet::decode(request).ok()?;
        let mut gateway = [US];
        let dns = [US];
        let mut options = ServerOptions::new(US, Some(&mut gateway));
        options.dns = &dns;
        let mut buf = Options::buf();
        let reply = self.0.handle_request(&mut buf, &options, &request)?;
        let mut out = vec![0; 576];
        let n = reply.encode(&mut out).ok()?.len();
        out.truncate(n);
        Some(out)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub name: String,
    pub open: bool,
    /// 1..=3.
    pub bars: u8,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Waiting,
    Joining,
    Refused,
    Online,
}

/// What the page shows.
pub struct Portal {
    /// The strongest first.
    pub networks: Vec<Found>,
    pub state: State,
    /// The one they chose on the knob. Empty if it wasn't on the list.
    pub chosen: Option<String>,
    /// The time zone of the phone that's looking.
    pub zone: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Answer {
    pub status: &'static str,
    pub kind: &'static str,
    pub body: Cow<'static, str>,
}

impl Answer {
    pub fn head(&self) -> String {
        let length = self.body.len();
        // Phones ask some page of their own and expect a certain answer. This
        // isn't it, so they show the one it leads to.
        let to = if self.status.starts_with("302") { format!("Location: http://{US}/\r\n") } else { String::new() };
        format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {length}\r\n{to}Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            self.status, self.kind
        )
    }
}

impl Portal {
    pub const fn new() -> Portal {
        Portal { networks: Vec::new(), state: State::Waiting, chosen: None, zone: None }
    }

    /// The network someone chose, if that's what they asked, comes back as name
    /// and password.
    pub fn answer(&mut self, method: &str, path: &str, body: &str) -> (Answer, Option<(String, String)>) {
        let ok = |kind, body: Cow<'static, str>| Answer { status: "200 OK", kind, body };
        let path = path.split('?').next().unwrap_or("");
        match (method, path) {
            ("GET", "/") => (ok("text/html; charset=utf-8", [crate::HEAD, PAGE].concat().into()), None),
            ("GET", "/state") => (ok("application/json", self.told().into()), None),
            ("POST", "/join") => {
                let name = field(body, "name").filter(|n| !n.is_empty() && n.len() <= 32);
                let password = field(body, "password").unwrap_or_default();
                match name {
                    Some(name) if password.is_empty() || (8..=64).contains(&password.len()) => {
                        self.state = State::Joining;
                        self.zone = field(body, "zone").and_then(|z| crate::zone::known(&z));
                        (ok("application/json", self.told().into()), Some((name, password)))
                    }
                    _ => (Answer { status: "400 Bad Request", kind: "text/plain", body: "".into() }, None),
                }
            }
            _ => (Answer { status: "302 Found", kind: "text/plain", body: "".into() }, None),
        }
    }

    fn told(&self) -> String {
        let state = match self.state {
            State::Waiting => "waiting",
            State::Joining => "joining",
            State::Refused => "refused",
            State::Online => "online",
        };
        let mut out = format!("{{\"state\":\"{state}\",");
        if let Some(name) = &self.chosen {
            out.push_str("\"chosen\":");
            quote(&mut out, name);
            out.push(',');
        }
        out.push_str("\"networks\":[");
        for (i, n) in self.networks.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            quote(&mut out, &n.name);
            out.push_str(&format!(",\"open\":{},\"bars\":{}}}", n.open, n.bars));
        }
        out.push_str("]}");
        out
    }
}

impl Default for Portal {
    fn default() -> Self {
        Portal::new()
    }
}

const PAGE: &str = include_str!("../pages/wifi.html");

fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// From a form, as browsers send it.
pub fn field(body: &str, name: &str) -> Option<String> {
    let value = body.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    let mut out = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let mut digit = || (bytes.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            b => b,
        });
    }
    core::str::from_utf8(&out).ok().map(ToString::to_string)
}
