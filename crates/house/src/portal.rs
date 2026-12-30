//! The knob's own network, which a phone joins to tell it about the real one.
//!
//! Everything here is bytes in, bytes out: whoever has the sockets passes on
//! what phones ask on ports 53 (names), 67 (addresses) and 80 (the page).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::Ipv4Addr;

use edge_dhcp::server::{Server, ServerOptions};
use edge_dhcp::{Options, Packet};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use shell::{Event, Progress};

use crate::form::field;
use crate::link::tell;
use crate::memory::{Network, learn};
use crate::pages::{Reply, Request, page};
use crate::{Key, Memory, zone};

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

/// How it goes with what someone typed.
enum State {
    Waiting,
    Joining,
    Refused,
    Online,
}

/// What the page shows and what comes of it.
pub struct Portal {
    shows: Mutex<CriticalSectionRawMutex, RefCell<Shows>>,
    typed: Signal<CriticalSectionRawMutex, Network>,
}

struct Shows {
    /// The strongest first.
    networks: Vec<Found>,
    state: State,
    /// The one they chose on the knob. Empty if it wasn't on the list.
    chosen: String,
    /// The time zone of the phone that's looking.
    zone: Option<String>,
}

impl Default for Portal {
    fn default() -> Self {
        Portal::new()
    }
}

impl Portal {
    pub const fn new() -> Portal {
        let shows = Shows { networks: Vec::new(), state: State::Waiting, chosen: String::new(), zone: None };
        Portal { shows: Mutex::new(RefCell::new(shows)), typed: Signal::new() }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Shows) -> R) -> R {
        self.shows.lock(|s| f(&mut s.borrow_mut()))
    }

    /// For the next phone.
    pub fn open(&self, networks: Vec<Found>, chosen: String) {
        self.with(|s| *s = Shows { networks, state: State::Waiting, chosen, zone: None });
        self.typed.reset();
    }

    /// The network someone typed the password of.
    pub async fn typed(&self) -> Network {
        self.typed.wait().await
    }

    pub async fn joined(&self, memory: &impl Memory, network: Network) {
        // Clocks where the phone is are clocks where the knob is.
        if let Some(zone) = self.with(|s| {
            s.state = State::Online;
            s.zone.take()
        }) {
            memory.set(Key::Zone, &zone);
        }
        learn(memory, network);
    }

    pub async fn refused(&self) {
        self.with(|s| s.state = State::Refused);
        tell(Event::Setup(Progress::Refused)).await;
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match (ask.method, ask.path) {
            ("GET", "/") => Reply::Page(page(PAGE)),
            ("GET", "/state") => Reply::Json(self.with(|s| s.told())),
            ("POST", "/join") => {
                let name = field(ask.body, "name").filter(|n| !n.is_empty() && n.len() <= 32);
                let password = field(ask.body, "password").unwrap_or_default();
                match name {
                    Some(name) if password.is_empty() || (8..=64).contains(&password.len()) => {
                        let told = self.with(|s| {
                            s.state = State::Joining;
                            s.zone = field(ask.body, "zone").filter(|z| zone::find(z).is_some());
                            s.told()
                        });
                        self.typed.signal(Network { name, password });
                        Reply::Json(told)
                    }
                    _ => Reply::Bad("".into()),
                }
            }
            _ => Reply::Elsewhere(format!("http://{US}/")),
        }
    }
}

impl Shows {
    fn told(&self) -> String {
        let state = match self.state {
            State::Waiting => "waiting",
            State::Joining => "joining",
            State::Refused => "refused",
            State::Online => "online",
        };
        let mut out = format!("{{\"state\":\"{state}\",\"chosen\":");
        quote(&mut out, &self.chosen);
        out.push_str(",\"networks\":[");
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
