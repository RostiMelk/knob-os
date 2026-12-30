#[allow(dead_code)]
mod common;

use common::Notes;
use embassy_futures::block_on;
use embassy_futures::select::{Either, select};
use house::memory::{Network, networks};
use house::pages::{Reply, Request};
use house::portal::{Addresses, Found, Portal, US, own, resolve};
use house::{Key, Memory, qr};

fn portal() -> Portal {
    let p = Portal::new();
    let found = vec![
        Found { name: "The \"den\"".into(), open: false, bars: 3 },
        Found { name: "Café".into(), open: true, bars: 1 },
    ];
    p.open(found, "The \"den\"".into());
    p
}

fn get(p: &Portal, path: &str) -> Reply {
    p.answer(&Request { method: "GET", path, query: "", body: "", bytes: b"", from: 0 })
}

fn join(p: &Portal, body: &str) -> Reply {
    p.answer(&Request { method: "POST", path: "/join", query: "", body, bytes: body.as_bytes(), from: 0 })
}

fn typed(p: &Portal) -> Option<Network> {
    match block_on(select(p.typed(), async {})) {
        Either::First(network) => Some(network),
        Either::Second(()) => None,
    }
}

fn state(p: &Portal) -> String {
    let Reply::Json(text) = get(p, "/state") else { panic!() };
    text.split('"').nth(3).unwrap().into()
}

#[test]
fn a_typed_network_is_joined_and_learned() {
    let (p, notes) = (portal(), Notes::default());
    let body = "name=Caf%C3%A9+%26+bar&password=a%2Bb%3D%25+cd%C3%B8&zone=America%2FNew_York";
    assert!(matches!(join(&p, body), Reply::Json(_)));
    let network = typed(&p).unwrap();
    assert_eq!(network, Network { name: "Café & bar".into(), password: "a+b=% cdø".into() });
    assert_eq!(state(&p), "joining");
    block_on(p.refused());
    assert_eq!(state(&p), "refused");
    block_on(p.joined(&notes, network.clone()));
    assert_eq!((state(&p).as_str(), networks(&notes)), ("online", vec![network]));
    assert_eq!(notes.get(Key::Zone).as_deref(), Some("America/New_York"));
}

#[test]
fn nonsense_is_turned_away() {
    let (p, notes) = (portal(), Notes::default());
    for wrong in ["", "name=", "name=x&password=short", "name=%F&password=", "password=longenough"] {
        assert!(matches!(join(&p, wrong), Reply::Bad(_)) && typed(&p).is_none(), "{wrong}");
    }
    assert!(matches!(join(&p, "name=Cafe&password=&zone=Moon"), Reply::Json(_)));
    block_on(p.joined(&notes, typed(&p).unwrap()));
    assert_eq!(notes.get(Key::Zone), None);
}

#[test]
fn the_code_says_name_and_password() {
    let mut n = 0;
    let (name, key) = own([1, 2, 3, 4, 0xAB, 5], || {
        n += 7;
        n
    });
    assert_eq!(name, "Knob AB05");
    assert_eq!(key.len(), 14);
    let code = qr::network(&name, &key);
    // The corner every code has.
    assert!(code.side >= 29);
    assert_eq!([0, 1, 2, 3].map(|y| code.rows[y] & 0x7f), [0x7f, 0x41, 0x5d, 0x5d]);
}

#[test]
fn every_name_leads_to_the_knob() {
    let mut query = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    query.extend(b"\x07captive\x05apple\x03com\0\0\x01\0\x01");
    let answer = resolve(&query).unwrap();
    assert_eq!(answer[..2], [0x12, 0x34]);
    assert_eq!(answer[2] & 0x80, 0x80);
    assert_eq!(answer[6..8], [0, 1]);
    assert_eq!(answer[answer.len() - 4..], US.octets());
    assert_eq!(US.to_string(), shell::ADDRESS, "the knob shows it too");

    // An address of the new kind doesn't exist, but the name does.
    let n = query.len();
    query[n - 3] = 28;
    assert_eq!(resolve(&query).unwrap()[6..8], [0, 0]);
    assert!(resolve(&query[..15]).is_none());
    assert!(resolve(&[]).is_none());
}

#[test]
fn a_phone_gets_an_address() {
    let mut addresses = Addresses::new(|| 0);
    let ask = |kind: u8, wants: &[u8]| {
        let mut p = vec![0; 236];
        (p[0], p[1], p[2]) = (1, 1, 6);
        p[4..8].copy_from_slice(&[9, 9, 9, 9]);
        p[28..34].copy_from_slice(&[2, 3, 4, 5, 6, 7]);
        p.extend([99, 130, 83, 99, 53, 1, kind]);
        // What phones like to know.
        p.extend([55, 3, 1, 3, 6]);
        p.extend(wants);
        p.push(255);
        p
    };
    let offer = addresses.answer(&ask(1, &[])).unwrap();
    assert_eq!(offer[4..8], [9, 9, 9, 9]);
    let ip = offer[16..20].to_vec();
    assert_eq!(ip[..3], [192, 168, 4]);
    let mut wants = vec![50, 4];
    wants.extend(&ip);
    wants.extend([54, 4]);
    wants.extend(US.octets());
    let ack = addresses.answer(&ask(3, &wants)).unwrap();
    assert_eq!(ack[16..20], ip);
    assert!(ack.windows(3).any(|w| w == [53, 1, 5]), "it's settled");
    assert!(ack.windows(6).any(|w| w == [6, 4, 192, 168, 4, 1]), "and asks us for names");
    assert!(addresses.answer(b"nonsense").is_none());
}

#[test]
fn phones_are_led_to_the_page() {
    let p = portal();
    for path in ["/hotspot-detect.html", "/generate_204", "/connecttest.txt"] {
        let head = get(&p, path).head();
        assert!(head.contains("302 Found\r\n") && head.contains("Location: http://192.168.4.1/\r\n"));
    }
    assert!(matches!(get(&p, "/"), Reply::Page(_)));
    let state = r#"{"state":"waiting","chosen":"The \"den\"","networks":[{"name":"The \"den\"","open":false,"bars":3},{"name":"Café","open":true,"bars":1}]}"#;
    assert_eq!(get(&p, "/state"), Reply::Json(state.into()));
}

#[test]
fn the_demo_shows_a_real_code() {
    let real = qr::network("Knob 4F2A", "kobilamoduveta");
    assert_eq!((demo::CODE.side, demo::CODE.rows), (real.side, real.rows), "{:#010x?}", real.rows);
}
