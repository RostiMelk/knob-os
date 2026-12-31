use std::net::{Ipv4Addr, SocketAddrV4};

use house::name::{EVERYONE, of, resolve, tell};

const US: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 200);
const NAME: &str = "knob-4fc8.local";
const PHONE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 7), 5353);

fn asks(questions: &[(&[u8], u16)]) -> Vec<u8> {
    let mut out = vec![0, 9, 0, 0, 0, questions.len() as u8, 0, 0, 0, 0, 0, 0];
    for (name, kind) in questions {
        out.extend_from_slice(name);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&[0, 1]);
    }
    out
}

#[test]
fn everyone_hears_where_it_is() {
    assert_eq!(of([1, 2, 3, 4, 0x4f, 0xc8]), NAME);
    let us = b"\x09knob-4fc8\x05local\0";
    let answer = Some((tell(NAME, US), EVERYONE));
    assert_eq!(resolve(&asks(&[(us, 1)]), PHONE, NAME, US), answer);
    // For an address of the new kind too, or they'd wait for one.
    assert_eq!(resolve(&asks(&[(us, 28)]), PHONE, NAME, US), answer);
    // After another, which ends the same way.
    let second = asks(&[(b"\x05other\x05local\0", 1), (b"\x09KNOB-4fc8\xc0\x12", 1)]);
    assert_eq!(resolve(&second, PHONE, NAME, US), answer);
    assert!(answer.unwrap().0.windows(4).any(|w| w == US.octets()));
}

#[test]
fn whoever_only_knows_dns_gets_an_answer_of_their_own() {
    let asked = asks(&[(b"\x09knob-4fc8\x05local\0", 1)]);
    let from = SocketAddrV4::new(*PHONE.ip(), 50_000);
    let (answer, to) = resolve(&asked, from, NAME, US).unwrap();
    assert_eq!(to, from);
    assert_eq!((&answer[..2], &answer[12..asked.len()]), (&[0, 9][..], &asked[12..]));
}

#[test]
fn what_is_not_for_it_gets_no_answer() {
    for other in [&b"\x05other\x05local\0"[..], b"\x09knob-4fc8\0", b"\x09knob-4fc8\x05local\x01x\0", b"\xc0\x0c", b"\x01a\xc0\x0c", b"\x3f"] {
        assert_eq!(resolve(&asks(&[(other, 1)]), PHONE, NAME, US), None);
    }
    assert_eq!(resolve(&tell(NAME, US), PHONE, NAME, US), None);
    let whole = asks(&[(b"\x09knob-4fc8\x05local\0", 1)]);
    for short in 0..whole.len() {
        assert_eq!(resolve(&whole[..short], PHONE, NAME, US), None);
    }
}
