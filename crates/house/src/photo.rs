//! The photo behind the clock.
//!
//! A phone sends it: a code on the knob leads it to `/photo`. That page cuts it
//! to size and finds what's in front, which takes more than the knob has. What
//! gets here is a byte, 1 if anything is and 2 if the clock goes at the bottom, the
//! color for the clock as red, green and blue, how much of each pixel is in front
//! if anything is, and a JPEG as large as the screen.

use alloc::boxed::Box;
use alloc::vec::Vec;

use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use shell::gfx::photo::{FRONT, Front};
use shell::gfx::{self, rgb};
use shell::{Event, Photo};

use crate::art::{Frame, photo};
use crate::link::tell;
use crate::net::Net;
use crate::pages::{Reply, Request, page};
use crate::qr;

pub const PAGE: &str = "/photo";
/// The page keeps the JPEG below 75,000 bytes.
pub const MOST: usize = 96 * 1024;

/// Keeps one photo, whatever is in it. It's too much for `Memory`.
#[allow(async_fn_in_trait)]
pub trait Album {
    fn load(&self) -> Option<Vec<u8>>;
    /// In place of the last one. It can take a second or two.
    async fn save(&self, photo: &[u8]);
}

/// Where phones leave theirs.
pub struct Studio {
    sent: Signal<CriticalSectionRawMutex, Vec<u8>>,
}

impl Default for Studio {
    fn default() -> Studio {
        Studio::new()
    }
}

impl Studio {
    pub const fn new() -> Studio {
        Studio { sent: Signal::new() }
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match ask.method {
            "GET" => Reply::Page(page(include_str!("../baked/photo.html"))),
            "POST" if ask.bytes.len() < MOST && Sent::read(ask.bytes).is_some() => {
                self.sent.signal(ask.bytes.into());
                Reply::Json("{}".into())
            }
            "POST" => Reply::Bad("That isn\u{2019}t a photo.".into()),
            _ => Reply::Unknown,
        }
    }
}

struct Sent<'a> {
    ink: u16,
    low: bool,
    front: Option<&'a [u8; FRONT]>,
    jpeg: &'a [u8],
}

impl Sent<'_> {
    fn read(bytes: &[u8]) -> Option<Sent<'_>> {
        let (&[how, r, g, b], rest) = bytes.split_first_chunk()?;
        let (front, jpeg) = match how {
            0 | 2 => (None, rest),
            1 => rest.split_first_chunk().map(|(front, jpeg)| (Some(front), jpeg))?,
            _ => return None,
        };
        let ink = rgb(u32::from_be_bytes([0, r, g, b]));
        jpeg.starts_with(&[0xff, 0xd8]).then_some(Sent { ink, low: how == 2, front, jpeg })
    }
}

/// Where one is drawn, and drawn over once another one shows.
struct Sheet {
    full: Frame,
    half: Frame,
    front: &'static mut [u8; FRONT],
}

impl Sheet {
    fn new() -> Sheet {
        let side = gfx::W as usize;
        Sheet { full: Frame::new(side), half: Frame::new(side / 2), front: Box::leak(Box::new([0; FRONT])) }
    }

    fn develop(&mut self, kept: &[u8]) -> Option<Photo> {
        let sent = Sent::read(kept)?;
        photo(sent.jpeg, [&mut self.full, &mut self.half])?;
        let front = sent.front.map(|front| {
            self.front.copy_from_slice(front);
            // SAFETY: the same memory, which stays.
            Front::new(unsafe { &*core::ptr::from_ref(self.front) })
        });
        // One for each, as they're told apart by where they are.
        let picture = Box::leak(Box::new(gfx::Photo { full: self.full.image(), half: self.half.image(), front }));
        Some(Photo { picture, ink: sent.ink, low: sent.low })
    }
}

pub async fn run(net: &impl Net, album: &impl Album, studio: &Studio) -> ! {
    // The one that shows stays as it is while the next one is drawn.
    let mut sheets = [const { None::<Sheet> }; 2];
    let mut develop = |kept: &[u8]| {
        sheets.swap(0, 1);
        sheets[0].get_or_insert_with(Sheet::new).develop(kept)
    };
    let mut lead = qr::Lead::new(PAGE);
    if let Some(photo) = album.load().and_then(|kept| develop(&kept)) {
        tell(Event::Photo(photo)).await;
    }
    loop {
        if let Some(code) = lead.new_one(net) {
            tell(Event::PhotoAt(code)).await;
        }
        if let Either::First(new) = select(studio.sent.wait(), Timer::after(Duration::from_secs(5))).await
            && let Some(photo) = develop(&new)
        {
            tell(Event::Photo(photo)).await;
            album.save(&new).await;
        }
    }
}
