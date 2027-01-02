//! What the rest needs of a network, small enough to fake in a test.

use alloc::format;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::yield_now;
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};

pub struct Ask<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a [u8],
    /// The most that may come back.
    pub limit: usize,
    pub wait: Duration,
    /// Speakers sign for themselves, so there's nobody to check that with.
    pub anyone: bool,
    /// Gets the body as it comes, with the status, for what's better not waited
    /// for. The answer then has none.
    pub arrived: Option<&'a dyn Fn(u16, &[u8])>,
}

impl<'a> Ask<'a> {
    pub fn get(url: &'a str) -> Ask<'a> {
        Ask {
            method: "GET",
            url,
            headers: &[],
            body: &[],
            limit: 64 * 1024,
            wait: Duration::from_secs(8),
            anyone: false,
            arrived: None,
        }
    }
}

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.body).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trouble {
    /// Not a URL this can do anything with, or a name nobody knows.
    Address,
    Unreachable,
    Slow,
    Garbled,
    TooLong,
    /// It's fine, but it doesn't do that.
    Refused,
}

/// Notices when the knob gets an address, and when it gets another.
#[derive(Default)]
pub struct Whereabouts(Option<Ipv4Addr>);

impl Whereabouts {
    pub fn changed(&mut self, net: &impl Net) -> Option<Ipv4Addr> {
        let us = net.address().filter(|us| self.0 != Some(*us))?;
        self.0 = Some(us);
        Some(us)
    }
}

#[allow(async_fn_in_trait)]
pub trait Net {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble>;

    /// Opens a connection that someone is about to need for this URL, which takes
    /// most of the time. The next `fetch` from there uses it.
    async fn prepare(&self, _url: &str) {}

    /// Says something to everyone at an address, and gives back the first
    /// answer.
    async fn shout(&self, to: SocketAddrV4, text: &[u8], wait: Duration) -> Option<Vec<u8>>;

    /// Where a name leads.
    async fn find(&self, host: &str) -> Option<Ipv4Addr>;

    /// Has a longer conversation with a server that proves who it is.
    async fn stay(&self, _host: &str, _with: &mut impl Conversation) -> Result<(), Trouble> {
        Err(Trouble::Refused)
    }

    /// Ours, while there's a network.
    fn address(&self) -> Option<Ipv4Addr>;
}

/// Someone waits for an answer, and the knob can only do so much at a time.
static HURRY: AtomicBool = AtomicBool::new(false);

pub(crate) fn hurry(on: bool) {
    HURRY.store(on, Ordering::Relaxed);
}

/// For what nobody waits for and takes the knob a while: lets those go first who
/// do wait.
pub(crate) async fn patience() {
    yield_now().await;
    while HURRY.load(Ordering::Relaxed) {
        Timer::after(Duration::from_millis(100)).await;
    }
}

/// The network, with that.
pub struct Patient<'a, N>(pub &'a N);

impl<N: Net> Net for Patient<'_, N> {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        patience().await;
        self.0.fetch(ask).await
    }

    async fn shout(&self, to: SocketAddrV4, text: &[u8], wait: Duration) -> Option<Vec<u8>> {
        self.0.shout(to, text, wait).await
    }

    async fn find(&self, host: &str) -> Option<Ipv4Addr> {
        self.0.find(host).await
    }

    fn address(&self) -> Option<Ipv4Addr> {
        self.0.address()
    }
}

/// What's said over a connection, until there's nothing left to say. A read can
/// be given up at any time and loses nothing.
#[allow(async_fn_in_trait)]
pub trait Conversation {
    async fn over<T: Read + Write>(&mut self, io: &mut T) -> Result<(), Trouble>;
}

/// Packets to and from one place, any of which can get lost.
#[allow(async_fn_in_trait)]
pub trait Wire {
    /// From now on it's about this one.
    fn aim(&self, to: SocketAddrV4) -> Result<(), Trouble>;

    async fn send(&self, packet: &[u8]) -> Result<(), Trouble>;

    /// The next one, however long that takes.
    async fn hear(&self, into: &mut [u8]) -> Result<usize, Trouble>;
}

impl<W: Wire> Wire for &W {
    fn aim(&self, to: SocketAddrV4) -> Result<(), Trouble> {
        (**self).aim(to)
    }

    async fn send(&self, packet: &[u8]) -> Result<(), Trouble> {
        (**self).send(packet).await
    }

    async fn hear(&self, into: &mut [u8]) -> Result<usize, Trouble> {
        (**self).hear(into).await
    }
}

/// How often it goes on with something that broke off, with nothing to show for
/// it.
const TRIES: u32 = 4;

/// Gets something large, from where it broke off if it did: `so_far` says how
/// much of it is here, and `more` takes what comes. Whether all of it came.
pub async fn piecemeal(net: &impl Net, url: &str, size: usize, so_far: &dyn Fn() -> usize, more: &dyn Fn(&[u8])) -> bool {
    let arrived = |status: u16, some: &[u8]| {
        let room = size.saturating_sub(so_far());
        if status == 206 && room > 0 {
            more(&some[..some.len().min(room)]);
        }
    };
    let mut tries = 0;
    while tries < TRIES {
        let before = so_far();
        let range = format!("bytes={before}-{}", size - 1);
        let ask = Ask { headers: &[("Range", &range)], wait: Duration::from_secs(90), arrived: Some(&arrived), ..Ask::get(url) };
        _ = net.fetch(&ask).await;
        if so_far() == size {
            return true;
        }
        tries = if so_far() > before { 0 } else { tries + 1 };
        Timer::after(Duration::from_secs(1)).await;
    }
    false
}

/// Splits `scheme://host:port/path`. No port is 0, no path is `/`.
pub fn split(url: &str) -> Option<(&str, &str, u16, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let (host, path) = rest.find('/').map_or((rest, "/"), |i| rest.split_at(i));
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host, 0),
    };
    (!host.is_empty()).then_some((scheme, host, port, path))
}
