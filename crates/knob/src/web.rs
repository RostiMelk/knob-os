//! `house::net::Net`, on the knob.

use alloc::boxed::Box;
use alloc::ffi::CString;
use core::cell::{Cell, RefCell};
use core::ffi::CStr;
use alloc::vec;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_net::dns::DnsQueryType;
use embassy_net::tcp::TcpSocket;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, Stack};
use embassy_time::{Duration, with_timeout};
use esp_println::println;
use house::http::talk;
use house::net::{Answer, Ask, Conversation, Net, Trouble, Wire, split};
use mbedtls_rs::{AuthMode, Certificate, ClientSessionConfig, Session, SessionConfig, Tls, TlsVersion, X509};

#[derive(Clone, Copy)]
pub struct Web {
    pub stack: Stack<'static>,
    pub tls: &'static Tls<'static>,
    /// Who may vouch for a server.
    pub roots: &'static Certificate<'static>,
}

/// The ones behind Spotify, OpenAI, GitHub, the weather and most others, from
/// Mozilla's list.
const ROOTS: &str = concat!(include_str!("roots.pem"), "\0");

pub fn roots() -> Certificate<'static> {
    let text = CStr::from_bytes_with_nul(ROOTS.as_bytes()).expect("no zeros in it");
    Certificate::new(X509::PEM(text)).expect("they're fine")
}

/// How long a server has to let us in.
const DOOR: Duration = Duration::from_secs(8);

impl Web {
    async fn lead(&self, host: &str) -> Result<IpAddress, Trouble> {
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            return Ok(ip.into());
        }
        let found = self.stack.dns_query(host, DnsQueryType::A).await.map_err(|e| {
            println!("no address for {host}: {e:?}");
            Trouble::Address
        })?;
        found.first().copied().ok_or(Trouble::Address)
    }

    async fn go(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let (scheme, host, port, path) = split(ask.url).ok_or(Trouble::Address)?;
        let secret = scheme == "https";
        let port = match port {
            0 if secret => 443,
            0 => 80,
            port => port,
        };
        let at = self.lead(host).await?;
        let (mut rx, mut tx) = (vec![0; 8 * 1024], vec![0; 4 * 1024]);
        let mut socket = TcpSocket::new(self.stack, &mut rx, &mut tx);
        socket.connect((at, port)).await.map_err(|_| Trouble::Unreachable)?;
        if !secret {
            return talk(&mut socket, host, path, ask).await;
        }
        let name = CString::new(host).map_err(|_| Trouble::Address)?;
        let mut session = self.secret(&mut socket, &name, ask.anyone).await?;
        talk(&mut session, host, path, ask).await
    }

    /// Nobody else can follow from here. With `anyone`, it doesn't have to be
    /// who it says it is.
    async fn secret<'s, 'a>(&self, socket: &'s mut TcpSocket<'a>, host: &'s CStr, anyone: bool) -> Result<Session<'s, &'s mut TcpSocket<'a>>, Trouble> {
        let config = ClientSessionConfig {
            server_name: Some(host),
            auth_mode: if anyone { AuthMode::None } else { AuthMode::Required },
            ca_chain: (!anyone).then(|| self.roots.clone()),
            min_version: TlsVersion::Tls1_2,
            ..ClientSessionConfig::new()
        };
        let refused = |e| {
            println!("no secret with {host:?}: {e:?}");
            Trouble::Unreachable
        };
        let mut session = Session::new(self.tls.reference(), socket, &SessionConfig::Client(config)).map_err(refused)?;
        session.connect().await.map_err(refused)?;
        Ok(session)
    }
}

/// Packets to and from the lamps' gateway.
pub struct Line {
    socket: RefCell<UdpSocket<'static>>,
    to: Cell<Option<SocketAddrV4>>,
}

impl Line {
    /// There's only ever one, so it keeps what it needs.
    pub fn new(stack: Stack<'static>) -> Line {
        let about = || Box::leak(Box::new([PacketMetadata::EMPTY; 4]));
        let space = || Box::leak(Box::new([0; 2048]));
        Line { socket: RefCell::new(UdpSocket::new(stack, about(), space(), about(), space())), to: Cell::new(None) }
    }
}

impl Wire for Line {
    fn aim(&self, to: SocketAddrV4) -> Result<(), Trouble> {
        // From another port, so nothing meant for the last connection gets in.
        let mut socket = self.socket.borrow_mut();
        socket.close();
        socket.bind(0).map_err(|_| Trouble::Unreachable)?;
        self.to.set(Some(to));
        Ok(())
    }

    // `aim` only happens between conversations.
    #[allow(clippy::await_holding_refcell_ref)]
    async fn send(&self, packet: &[u8]) -> Result<(), Trouble> {
        let to = self.to.get().ok_or(Trouble::Address)?;
        self.socket.borrow().send_to(packet, to).await.map_err(|_| Trouble::Unreachable)
    }

    #[allow(clippy::await_holding_refcell_ref)]
    async fn hear(&self, into: &mut [u8]) -> Result<usize, Trouble> {
        loop {
            let (n, from) = self.socket.borrow().recv_from(into).await.map_err(|_| Trouble::TooLong)?;
            if self.to.get().is_some_and(|to| from.endpoint == to.into()) {
                return Ok(n);
            }
        }
    }
}

impl Net for Web {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        with_timeout(ask.wait, self.go(ask)).await.map_err(|_| Trouble::Slow)?
    }

    async fn shout(&self, to: SocketAddrV4, text: &[u8], wait: Duration) -> Option<Vec<u8>> {
        let (mut rx, mut tx) = (vec![0; 2048], vec![0; 512]);
        let (mut rx_about, mut tx_about) = ([PacketMetadata::EMPTY; 4], [PacketMetadata::EMPTY; 2]);
        let mut socket = UdpSocket::new(self.stack, &mut rx_about, &mut rx, &mut tx_about, &mut tx);
        socket.bind(0).ok()?;
        // Twice, as such a thing gets lost easily.
        for _ in 0..2 {
            socket.send_to(text, to).await.ok()?;
        }
        let mut answer = vec![0; 2048];
        let (n, _) = with_timeout(wait, socket.recv_from(&mut answer)).await.ok()?.ok()?;
        answer.truncate(n);
        Some(answer)
    }

    async fn stay(&self, host: &str, with: &mut impl Conversation) -> Result<(), Trouble> {
        let (mut rx, mut tx) = (vec![0; 16 * 1024], vec![0; 16 * 1024]);
        let mut socket = TcpSocket::new(self.stack, &mut rx, &mut tx);
        let name = CString::new(host).map_err(|_| Trouble::Address)?;
        let mut session = with_timeout(DOOR, async {
            let at = self.lead(host).await?;
            socket.connect((at, 443)).await.map_err(|_| Trouble::Unreachable)?;
            self.secret(&mut socket, &name, false).await
        })
        .await
        .map_err(|_| Trouble::Slow)??;
        with.over(&mut session).await
    }

    async fn find(&self, host: &str) -> Option<Ipv4Addr> {
        let IpAddress::Ipv4(at) = self.lead(host).await.ok()?;
        Some(at)
    }

    fn address(&self) -> Option<Ipv4Addr> {
        self.stack.config_v4().map(|c| c.address.address())
    }
}
