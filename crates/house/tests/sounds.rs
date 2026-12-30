use core::cell::RefCell;
use core::net::{Ipv4Addr, SocketAddrV4};
use std::fs;

use embassy_futures::block_on;
use embassy_futures::select::{Either, select};
use embassy_time::Duration;
use house::net::{Answer, Ask, Net, Trouble};
use house::sounds::{FRAME, FRAMES, Piece, Shelf, address, run};
use shell::Sound;

const MINUTE: usize = 2_500;

fn piece(sound: Sound, minutes: u16) -> Piece {
    Piece::parse(&address([10, 0, 0, 200].into(), sound, minutes)).unwrap()
}

fn recording(sound: Sound) -> Vec<u8> {
    fs::read(format!("../../assets/sounds/{}.mp3", sound.id())).unwrap()
}

/// The page they're on. It hangs up after so many bytes.
struct Page {
    most: usize,
    asked: RefCell<Vec<String>>,
}

impl Net for Page {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let range = ask.headers.iter().find(|h| h.0 == "Range").unwrap().1;
        let name = ask.url.rsplit('/').next().unwrap();
        self.asked.borrow_mut().push(format!("{name} {range}"));
        let all = fs::read(format!("../../assets/sounds/{name}")).unwrap();
        let from = range.trim_start_matches("bytes=").split('-').next().unwrap().parse::<usize>().unwrap();
        let some = &all[from..all.len().min(from.saturating_add(self.most))];
        some.chunks(1000).for_each(|some| ask.arrived.unwrap()(206, some));
        if from + some.len() == all.len() { Ok(Answer { status: 206, body: vec![] }) } else { Err(Trouble::Garbled) }
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        None
    }
}

fn page(most: usize) -> Page {
    Page { most, asked: Default::default() }
}

/// So much of it as a speaker gets it, from that byte on.
fn heard(page: &Page, shelf: &Shelf, p: Piece, from: usize, frames: usize) -> Vec<u8> {
    let listen = async {
        let (mut play, mut out, mut frame) = (shelf.play(p, from), vec![], [0; FRAME]);
        for _ in 0..frames {
            let Some(skip) = play.next(&mut frame).await else { break };
            out.extend_from_slice(&frame[skip..]);
        }
        out
    };
    match block_on(select(run(page, shelf), listen)) {
        Either::Second(out) => out,
    }
}

/// How loud a frame says it is, for each half of each channel.
fn loud(frame: &[u8]) -> [u32; 4] {
    let bits = |at: usize, n: usize| (at..at + n).fold(0, |all, i| all << 1 | (frame[i / 8] >> (7 - i % 8) & 1) as u32);
    [0, 1, 2, 3].map(|part| bits(32 + 20 + part * 59 + 21, 8))
}

#[test]
fn every_recording_goes_round_without_a_gap() {
    for sound in Sound::ALL {
        let all = recording(sound);
        assert_eq!(all.len(), FRAMES * FRAME, "{sound:?}");
        for (i, frame) in all.chunks(FRAME).enumerate() {
            // 160 kbit/s at 48 kHz, two channels, and nothing kept in the one before.
            assert_eq!(frame[..3], [0xff, 0xfb, 0xa4], "{sound:?} {i}");
            assert!(frame[3] >> 6 < 2 && frame[4] == 0 && frame[5] >> 7 == 0, "{sound:?} {i}");
        }
    }
}

#[test]
fn a_speaker_hears_it_over_and_over_as_long_as_it_was_told() {
    let (p, shelf, page) = (piece(Sound::Rain, 30), Shelf::new(), page(usize::MAX));
    assert_eq!(p.length(), 30 * MINUTE * FRAME);
    let all = recording(Sound::Rain);
    let second = heard(&page, &shelf, p, 0, 2 * FRAMES)[FRAMES * FRAME..].to_vec();
    assert!(second == all);
    // From anywhere in it, and up to its end.
    let end = heard(&page, &shelf, p, p.length() - 1001, 9);
    assert_eq!(end.len(), 1001);
    assert_eq!(page.asked.take(), ["rain.mp3 bytes=0-2399999"], "it's kept");
}

#[test]
fn it_comes_in_softly_and_fades_out() {
    let (p, shelf, page) = (piece(Sound::Rain, 30), Shelf::new(), page(usize::MAX));
    let all = recording(Sound::Rain);
    // In dB, below what's in the recording. `since` is where the speaker began.
    let below = |at: usize, since: usize| {
        let out = heard(&page, &shelf, p, since * FRAME, at - since + 1);
        let (is, was) = (loud(&out[(at - since) * FRAME..]), loud(&all[at % FRAMES * FRAME..]));
        // Silence has none, and stays so.
        let part = (0..4).find(|&i| was[i] > 150).unwrap();
        (was[part] - is[part]) as f32 * 1.505
    };
    for since in [0, 7 * MINUTE] {
        assert!(below(since, since) > 60.0 && (below(since + 42, since) - 12.0).abs() < 1.5 && below(since + 84, since) == 0.0);
    }
    let late = |second: usize| below(second * 1000 / 24, second * 1000 / 24 - 100);
    assert_eq!(late(1349), 0.0);
    assert!((late(1575) - 12.0).abs() < 1.5 && late(1790) > 60.0);
}

#[test]
fn a_download_that_breaks_off_goes_on_where_it_was() {
    let (shelf, page) = (Shelf::new(), page(900_001));
    let out = heard(&page, &shelf, piece(Sound::Waves, 60), 0, 2 * FRAMES);
    assert!(out[FRAMES * FRAME..] == recording(Sound::Waves));
    assert_eq!(page.asked.take(), ["waves.mp3 bytes=0-2399999", "waves.mp3 bytes=900001-2399999", "waves.mp3 bytes=1800002-2399999"]);
}

#[test]
fn another_sound_takes_its_place() {
    let (shelf, page) = (Shelf::new(), page(usize::MAX));
    let (rain, fire) = (piece(Sound::Rain, 60), piece(Sound::Fire, 60));
    heard(&page, &shelf, rain, 0, 200);
    let mut left = shelf.play(rain, 0);
    assert!(heard(&page, &shelf, fire, 0, 200)[100 * FRAME..] == recording(Sound::Fire)[100 * FRAME..200 * FRAME]);
    assert_eq!(block_on(left.next(&mut [0; FRAME])), None, "nobody listens to that anymore");
}

#[test]
fn without_the_internet_the_speaker_is_let_go() {
    let (shelf, page) = (Shelf::new(), page(0));
    assert!(heard(&page, &shelf, piece(Sound::Rain, 60), 0, 10).is_empty());
    assert_eq!(page.asked.take().len(), 4);
}

#[test]
fn only_what_it_gave_out_is_one_of_its_own() {
    assert_eq!(piece(Sound::Fire, 480).sound, Sound::Fire);
    for other in ["/timer.wav", "/ambiance/rain.mp3", "/ambiance/rain-0.mp3", "/ambiance/rain-9999.mp3", "/ambiance/frogs-60.mp3", "http://radio/ambiance/rain-60.wav"] {
        assert!(Piece::parse(other).is_none(), "{other}");
    }
}
