//! Rain, waves and the like: recordings from outside, two minutes each, that end
//! where they begin. The knob gets one from the internet when it's first wanted
//! and keeps it until another is. A speaker gets it as one MP3 of the length
//! someone chose, over and over without a gap. It fades out by itself, so
//! nothing here has to stop it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::Ipv4Addr;

use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use shell::Sound;

use crate::net::{Ask, Net};

const FOLDER: &str = "/ambiance/";
const HOME: &str = "https://rostimelk.github.io/knob-os/sounds/";
/// An MP3 is a row of frames. At 160 kbit/s and 48 kHz each is as large as the
/// next, and 24 ms long. `assets/sounds/loop.py` makes them so that every one
/// stands alone, else the end wouldn't go with the start.
pub const FRAME: usize = 480;
const FRAMES_A_MINUTE: usize = 2_500;
/// In each recording.
pub const FRAMES: usize = 2 * FRAMES_A_MINUTE;
const LOOP: usize = FRAMES * FRAME;
/// The most a speaker can be asked to play.
const MOST_MINUTES: u16 = 12 * 60;
/// It comes in over two seconds, and goes out over the last quarter, though no
/// more than ten minutes.
const IN: usize = 2_000 / 24;
const OUT: usize = 10 * FRAMES_A_MINUTE;
const TRIES: u32 = 4;

/// Where a speaker gets it from a knob at that address.
pub fn address(knob: Ipv4Addr, sound: Sound, minutes: u16) -> String {
    format!("http://{knob}{FOLDER}{}-{minutes}.mp3", sound.id())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Piece {
    pub sound: Sound,
    minutes: u16,
}

impl Piece {
    /// From what `address` gives, or just the end of it.
    pub fn parse(url: &str) -> Option<Piece> {
        let (id, minutes) = url.split_once(FOLDER)?.1.strip_suffix(".mp3")?.split_once('-')?;
        let sound = Sound::ALL.into_iter().find(|s| s.id() == id)?;
        let minutes = minutes.parse().ok().filter(|m| (1..=MOST_MINUTES).contains(m))?;
        Some(Piece { sound, minutes })
    }

    fn frames(&self) -> usize {
        self.minutes as usize * FRAMES_A_MINUTE
    }

    /// In bytes.
    pub fn length(&self) -> usize {
        self.frames() * FRAME
    }

    /// How much quieter that frame is, for a speaker that began at `from`.
    fn hush(&self, frame: usize, from: usize) -> u8 {
        let since = (frame - from) as f32 / IN as f32;
        let left = (self.frames() - frame) as f32 / OUT.min(self.frames() / 4) as f32;
        let part = since.min(left).clamp(0.0, 1.0);
        // Frames know their loudness in steps of a quarter of a doubling.
        let (mut loud, mut steps) = (part * part, 0);
        while loud < 0.917 && steps < u8::MAX {
            loud *= 1.189_207;
            steps += 1;
        }
        steps
    }
}

/// Makes a frame so many steps quieter, about 1.5 dB each, as it is.
fn quieter(frame: &mut [u8; FRAME], steps: u8) {
    if steps == 0 {
        return;
    }
    // After the head of 32 bits come 20 more, and then two times two channels
    // of 59 bits each, with the loudness in 8 of those.
    for part in 0..4 {
        let at = 32 + 20 + part * 59 + 21;
        let (byte, shift) = (at / 8, 8 - at % 8);
        let both = u16::from_be_bytes([frame[byte], frame[byte + 1]]);
        let loud = ((both >> shift) as u8).saturating_sub(steps);
        let both = both & !(0xff << shift) | (loud as u16) << shift;
        [frame[byte], frame[byte + 1]] = both.to_be_bytes();
    }
}

/// The recording that's here, or on its way.
struct Take {
    sound: Option<Sound>,
    bytes: Vec<u8>,
    /// It didn't come, and won't.
    lost: bool,
}

/// Where the knob keeps the one it plays.
pub static SHELF: Shelf = Shelf::new();

/// Has one recording at a time.
pub struct Shelf {
    take: Mutex<CriticalSectionRawMutex, RefCell<Take>>,
    wanted: Signal<CriticalSectionRawMutex, Sound>,
}

impl Default for Shelf {
    fn default() -> Shelf {
        Shelf::new()
    }
}

impl Shelf {
    pub const fn new() -> Shelf {
        let take = Take { sound: None, bytes: Vec::new(), lost: false };
        Shelf { take: Mutex::new(RefCell::new(take)), wanted: Signal::new() }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Take) -> T) -> T {
        self.take.lock(|take| f(&mut take.borrow_mut()))
    }

    /// Has it fetched, unless it's here already. Whoever still listens to
    /// another is out of luck.
    pub fn want(&self, sound: Sound) {
        let new = self.with(|take| {
            let new = take.sound != Some(sound) || take.lost;
            if new {
                take.bytes.clear();
                (take.sound, take.lost) = (Some(sound), false);
            }
            new
        });
        if new {
            self.wanted.signal(sound);
        }
    }

    /// Waits for that frame of it, if it still comes.
    async fn frame(&self, sound: Sound, i: usize) -> Option<[u8; FRAME]> {
        let at = i % FRAMES * FRAME;
        loop {
            let found = self.with(|take| match take.bytes.get(at..at + FRAME) {
                _ if take.sound != Some(sound) => Err(true),
                Some(frame) => frame.try_into().map_err(|_| true),
                None => Err(take.lost),
            });
            match found {
                Ok(frame) => return Some(frame),
                Err(true) => return None,
                Err(false) => Timer::after(Duration::from_millis(50)).await,
            }
        }
    }

    /// The sound itself, from this byte of the file on.
    pub fn play(&self, piece: Piece, byte: usize) -> Play<'_> {
        self.want(piece.sound);
        let from = byte / FRAME;
        Play { shelf: self, piece, from, at: from, skip: byte % FRAME }
    }
}

pub struct Play<'a> {
    shelf: &'a Shelf,
    piece: Piece,
    from: usize,
    at: usize,
    /// It could be from the middle of a frame.
    skip: usize,
}

impl Play<'_> {
    /// The next of it, at the end of `out`: from the byte it says on. None once
    /// it's over, or if there's no getting it.
    pub async fn next(&mut self, out: &mut [u8; FRAME]) -> Option<usize> {
        if self.at >= self.piece.frames() {
            return None;
        }
        *out = self.shelf.frame(self.piece.sound, self.at).await?;
        quieter(out, self.piece.hush(self.at, self.from));
        self.at += 1;
        Some(core::mem::take(&mut self.skip))
    }
}

/// Fetches what's wanted.
pub async fn run(net: &impl Net, shelf: &Shelf) -> ! {
    let mut sound = shelf.wanted.wait().await;
    loop {
        sound = match select(fetch(net, shelf, sound), shelf.wanted.wait()).await {
            Either::First(()) => shelf.wanted.wait().await,
            Either::Second(other) => other,
        };
    }
}

async fn fetch(net: &impl Net, shelf: &Shelf, sound: Sound) {
    let url = format!("{HOME}{}.mp3", sound.id());
    let here = || shelf.with(|take| take.bytes.len());
    let arrived = |status: u16, some: &[u8]| {
        if status == 206 {
            shelf.with(|take| {
                // All of it at once, or it's moved about as it grows.
                take.bytes.reserve_exact(LOOP - take.bytes.len());
                let room = LOOP - take.bytes.len();
                take.bytes.extend_from_slice(&some[..some.len().min(room)]);
            });
        }
    };
    for _ in 0..TRIES {
        // From where it broke off, if it did.
        let range = format!("bytes={}-{}", here(), LOOP - 1);
        let ask = Ask { headers: &[("Range", &range)], wait: Duration::from_secs(90), arrived: Some(&arrived), ..Ask::get(&url) };
        _ = net.fetch(&ask).await;
        if here() == LOOP {
            return;
        }
        Timer::after(Duration::from_secs(1)).await;
    }
    shelf.with(|take| take.lost = true);
}
