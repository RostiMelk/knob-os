use house::portal::{Addresses, Found, Portal, State, US, code, own, resolve};

fn portal() -> Portal {
    Portal {
        networks: vec![
            Found { name: "The \"den\"".into(), open: false, bars: 3 },
            Found { name: "Café".into(), open: true, bars: 1 },
        ],
        state: State::Waiting,
        chosen: Some("The \"den\"".into()),
        zone: None,
    }
}

#[test]
fn the_phone_says_where_it_is() {
    let mut p = portal();
    p.answer("POST", "/join", "name=Cafe&password=&zone=America%2FNew_York");
    assert_eq!(p.zone.as_deref(), Some("America/New_York"));
    p.answer("POST", "/join", "name=Cafe&password=&zone=Moon");
    assert_eq!(p.zone, None);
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
    let code = code(&name, &key);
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
    let mut p = portal();
    for path in ["/hotspot-detect.html", "/generate_204", "/connecttest.txt"] {
        let (answer, _) = p.answer("GET", path, "");
        assert!(answer.head().contains("302 Found\r\n") && answer.head().contains("Location: http://192.168.4.1/\r\n"));
    }
    assert!(p.answer("GET", "/", "").0.body.contains("<title>"));
    let state = p.answer("GET", "/state", "").0.body;
    assert_eq!(
        state,
        r#"{"state":"waiting","chosen":"The \"den\"","networks":[{"name":"The \"den\"","open":false,"bars":3},{"name":"Café","open":true,"bars":1}]}"#
    );
}

#[test]
fn a_chosen_network_comes_back_whole() {
    let mut p = portal();
    let (answer, chosen) = p.answer("POST", "/join", "name=Caf%C3%A9+%26+bar&password=a%2Bb%3D%25+cd%C3%B8");
    assert_eq!(answer.status, "200 OK");
    assert_eq!(chosen, Some(("Café & bar".into(), "a+b=% cdø".into())));
    assert_eq!(p.state, State::Joining);
    for wrong in ["", "name=", "name=x&password=short", "name=%F&password=", "password=longenough"] {
        assert_eq!(p.answer("POST", "/join", wrong).1, None, "{wrong}");
    }
}

#[test]
fn the_demo_shows_a_real_code() {
    let real = code("Knob 4F2A", "kobilamoduveta");
    assert_eq!((demo::CODE.side, demo::CODE.rows), (real.side, real.rows), "{:#010x?}", real.rows);
}
