use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::net::UdpSocket;
use std::process::{Child, Command, Stdio};

use embassy_futures::block_on;
use embassy_time::Timer;
use house::lights::dtls::connect;
use house::net::{Trouble, Wire};

/// Real packets, some of which get lost.
struct Udp<'a> {
    socket: UdpSocket,
    sent: Cell<u32>,
    loses: &'a [u32],
}

impl Wire for Udp<'_> {
    async fn send(&self, packet: &[u8]) -> Result<(), Trouble> {
        self.sent.set(self.sent.get() + 1);
        if !self.loses.contains(&self.sent.get()) {
            // Nobody there yet: that one's lost, too.
            _ = self.socket.send(packet);
        }
        Ok(())
    }

    async fn hear(&self, into: &mut [u8]) -> Result<usize, Trouble> {
        loop {
            match self.socket.recv(into) {
                Ok(n) => return Ok(n),
                Err(_) => Timer::after_millis(2).await,
            }
        }
    }
}

/// Someone else's DTLS to talk to, if there's an `openssl` that can.
struct Server(Child, u16);

impl Server {
    fn start(key: &str) -> Option<Server> {
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut child = Command::new("openssl")
            .args(["s_server", "-dtls1_2", "-quiet", "-nocert", "-cipher", "PSK-AES128-CCM8:@SECLEVEL=0", "-psk", key])
            .args(["-psk_identity", "knob", "-accept", &format!("127.0.0.1:{port}")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        std::thread::sleep(std::time::Duration::from_millis(300));
        if child.try_wait().unwrap().is_some() {
            eprintln!("this openssl can't");
            return None;
        }
        Some(Server(child, port))
    }

    fn wire<'a>(&self, loses: &'a [u32]) -> Udp<'a> {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(("127.0.0.1", self.1)).unwrap();
        socket.set_nonblocking(true).unwrap();
        Udp { socket, sent: Cell::new(0), loses }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

const KEY: &str = "61626364313233343536373839303132";

fn random() -> u32 {
    0x1234_5678
}

#[test]
fn talks_to_someone_with_the_same_key_even_when_packets_get_lost() {
    // The greeting's second and its last few get lost, once each.
    for loses in [&[][..], &[1], &[2], &[3, 5]] {
        let Some(mut server) = Server::start(KEY) else { return };
        let (mut to, from) = (server.0.stdin.take().unwrap(), server.0.stdout.take().unwrap());
        block_on(async {
            let mut session = connect(server.wire(loses), "knob", b"abcd123456789012", random).await.unwrap();
            session.say(b"hello there\n").await.unwrap();
            let mut heard = String::new();
            BufReader::new(from).read_line(&mut heard).unwrap();
            assert_eq!(heard, "hello there\n", "{loses:?}");
            to.write_all(b"and to you\n").unwrap();
            assert_eq!(session.listen().await.unwrap(), b"and to you\n");
        });
    }
}

#[test]
fn a_wrong_key_gets_nowhere() {
    let Some(server) = Server::start(KEY) else { return };
    let went = block_on(connect(server.wire(&[]), "knob", b"another one", random));
    assert!(matches!(went, Err(Trouble::Refused | Trouble::Slow)));
}
