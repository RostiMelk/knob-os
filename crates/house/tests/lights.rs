use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::process::{Child, Command, Stdio};

use embassy_futures::block_on;
use embassy_time::Timer;
use house::lights::dtls::connect;
use house::lights::{Bulb, Door, PAGE, bulb, dimmed, find, lamp, places, Place, meant, rooms};
use house::net::{Trouble, Wire};
use house::pages::{Reply, Request};
use shell::Dim;

/// Real packets, some of which get lost.
struct Udp<'a> {
    socket: UdpSocket,
    sent: Cell<u32>,
    loses: &'a [u32],
}

impl Wire for Udp<'_> {
    fn aim(&self, _: SocketAddrV4) -> Result<(), Trouble> {
        Ok(())
    }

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

fn light(id: u32, name: &str, on: u8, level: u8, more: &str) -> Bulb {
    let text = format!(
        r#"{{"9001":"{name}","9002":1500000000,"9003":{id},"9019":1,"9054":0,"5750":2,"3":{{"0":"IKEA of Sweden","1":"TRADFRI bulb E27","9":3}},"3311":[{{"5850":{on},"5851":{level},"9003":0{more}}}]}}"#
    );
    bulb(&text).unwrap()
}

#[test]
fn bulbs_and_plugs_are_understood_and_remotes_are_not() {
    let lamp = light(65537, "Desk", 1, 127, r#","5706":"efd275","5707":5427,"5708":42596"#);
    assert_eq!(lamp, Bulb { id: 65537, name: "Desk".into(), on: true, level: Some(127), color: 0xefd275, there: true });
    let plug = bulb(r#"{"9001":"Coffee","9003":65538,"9019":0,"3312":[{"5850":0,"9003":0}]}"#).unwrap();
    assert_eq!((plug.on, plug.level, plug.there), (false, None, false), "it's unplugged");
    assert_eq!(bulb(r#"{"9001":"Remote","9003":65539,"9019":1,"15009":[{"9003":0}]}"#), None);
    // Mixed in their app, and it only says how.
    let mixed = light(1, "x", 1, 254, r#","5706":"0","5707":0,"5708":65279"#).color;
    assert!(mixed >> 16 > 0xf0 && mixed & 0xffff < 0x0808, "{mixed:x} is red");
}

#[test]
fn numbered_lamps_are_one_and_the_rest_keep_their_names() {
    let mut all = vec![
        light(1, "Spot 2", 1, 254, ""),
        light(2, "spot", 0, 10, ""),
        light(3, "Floor 7", 0, 100, ""),
        light(4, "Spot 1", 1, 127, ""),
    ];
    all.push(Bulb { level: None, ..light(5, "Spot 3", 1, 1, "") });
    let there = places(&all, &nowhere(&all));
    let names: Vec<_> = there.iter().map(|p| (p.name.as_str(), p.of.len(), p.all)).collect();
    assert_eq!(names, [("Floor 7", 1, false), ("Spot", 3, false), ("Spot 3", 1, false), ("All lights", 5, true)]);

    let spots = lamp(&there[1], &all);
    assert_eq!((spots.on, spots.level), (true, Some(75)), "the one that's off doesn't count");
    all[0].there = false;
    assert_eq!(lamp(&there[1], &all).level, Some(50), "nor does one that doesn't answer");
    assert!(places(&all[..1], &nowhere(&all[..1])).iter().all(|p| !p.all), "there's nothing to add to one lamp");
    all[..4].iter_mut().for_each(|b| b.on = false);
    assert_eq!(lamp(&there[3], &all).level, Some(31), "a plug that's on is no reason not to dim the rest");
}

fn nowhere(all: &[Bulb]) -> Vec<String> {
    vec!["Elsewhere".into(); all.len()]
}

#[test]
fn lamps_are_in_the_room_someone_says_or_their_name_or_their_group() {
    let all = [
        light(1, "Kitchen shelf", 1, 254, ""),
        light(2, "Kitchen spot 1", 1, 254, ""),
        light(3, "Kitchen spot 2", 1, 254, ""),
        light(4, "Hallmark", 1, 254, ""),
        light(5, "Door", 0, 254, ""),
        light(6, "living room", 1, 127, ""),
        light(7, "Ceiling 1", 1, 254, ""),
    ];
    let group = |text: &str| house::lights::group(text);
    let bedroom = group(r#"{"9001":"Bedroom","9003":131075,"5850":0,"9108":0,"9018":{"15002":{"9003":[65540,5]}}}"#).unwrap();
    assert_eq!(group(r#"{"9001":"SuperGroup","9003":131073,"9108":2,"9018":{"15002":{"9003":[1,2,3,4,5]}}}"#), None);
    let rooms = rooms(&all, &[(7, "Kitchen".into())], &[bedroom]);
    assert_eq!(rooms, ["Kitchen", "Kitchen", "Kitchen", "Elsewhere", "Bedroom", "Living room", "Kitchen"]);
    let there = places(&all, &rooms);
    let names: Vec<_> = there.iter().map(|p| (p.name.as_str(), p.of.len(), p.inside)).collect();
    let expected = [
        ("Bedroom", 1, false),
        ("Kitchen", 4, false),
        ("Ceiling 1", 1, true),
        ("Shelf", 1, true),
        ("Spot", 2, true),
        ("Living room", 1, false),
        ("Elsewhere", 1, false),
        ("All lights", 7, false),
    ];
    assert_eq!(names, expected);
}

#[test]
fn a_room_comes_back_the_way_it_was() {
    let all = [light(1, "Desk", 1, 100, ""), light(2, "Fan", 0, 100, ""), light(3, "Shelf", 1, 100, "")];
    let room = Place { name: "Office".into(), of: vec![0, 1, 2], all: false, inside: false };
    assert_eq!(meant(&room, &all, &[], Dim::To(40)), [0, 2], "it only dims what's on");
    assert_eq!(meant(&room, &all, &[], Dim::To(0)), [0, 1, 2]);
    let off = all.map(|b| Bulb { on: false, ..b });
    assert_eq!(meant(&room, &off, &[1, 3], Dim::On), [0, 2]);
    assert_eq!(meant(&room, &off, &[], Dim::On), [0, 1, 2]);
    assert_eq!(meant(&room, &off, &[], Dim::To(5)), [0, 1, 2]);
}

#[test]
fn a_lamp_is_told_what_to_do() {
    let desk = light(1, "Desk", 0, 100, "");
    let (after, body) = dimmed(&desk, Dim::To(50));
    assert_eq!((after.on, after.level, body.as_str()), (true, Some(127), r#"{"3311":[{"5850":1,"5851":127}]}"#));
    let (after, body) = dimmed(&after, Dim::To(0));
    assert_eq!((after.on, after.level, body.as_str()), (false, Some(127), r#"{"3311":[{"5850":0}]}"#), "it knows how bright it was");
    assert_eq!(dimmed(&after, Dim::On).1, r#"{"3311":[{"5850":1}]}"#);
    assert_eq!(dimmed(&desk, Dim::To(1)).0.level, Some(2));
    let plug = Bulb { level: None, ..desk };
    assert_eq!(dimmed(&plug, Dim::To(50)).1, r#"{"3312":[{"5850":1}]}"#);
}

#[test]
fn a_phone_types_the_code() {
    let door = Door::new();
    let ask = |method, body: &str| door.answer(&Request { method, path: PAGE, query: "", body, bytes: body.as_bytes(), from: 0 });
    let shown = || match ask("GET", "") {
        Reply::Page(text) => ["Connecting…", "Select lamps", "Connect your lights", "capital letters"].map(|t| {
            let at = text.find(t).unwrap_or(0);
            // Neither the part of the page it's in, nor itself.
            let part = text[..at].rsplit("\n<div ").next().unwrap();
            at > 0 && !part.starts_with("hidden") && !part.rsplit('<').next().unwrap().contains("hidden")
        }),
        other => panic!("{other:?}"),
    };
    assert_eq!(shown(), [false, false, true, false]);
    assert_eq!(ask("POST", "code=no%22pe"), Reply::See(PAGE.into()));
    assert_eq!(shown(), [false, false, true, true]);
    ask("POST", "code=+aB3dE5gH7jK9mN1p+");
    assert_eq!(shown(), [true, false, false, false]);
}

#[test]
fn the_gateway_is_found_by_its_name() {
    let answer = |name: &str| {
        let mut out = vec![0, 0, 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 1];
        out.extend_from_slice(&find::QUESTION[12..]);
        let record = |out: &mut Vec<u8>, kind: u8, data: &[u8]| {
            out.extend_from_slice(&[0xc0, 12, 0, kind, 0, 1, 0, 0, 0, 10, 0, data.len() as u8]);
            out.extend_from_slice(data);
        };
        record(&mut out, 12, &[&[name.len() as u8], name.as_bytes(), &[0xc0, 12]].concat());
        record(&mut out, 1, &[192, 0, 2, 7]);
        out
    };
    let good = answer("gw-0123456789ab");
    assert_eq!(find::read(&good), Some(Ipv4Addr::new(192, 0, 2, 7)));
    assert_eq!(find::read(&answer("printer")), None);
    for n in 0..good.len() {
        assert_eq!(find::read(&good[..n]), None, "cut off after {n}");
    }
}
