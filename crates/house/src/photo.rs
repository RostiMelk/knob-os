//! The photo behind the clock.
//!
//! A phone sends it: a code on the knob leads it to `/photo`. That page cuts it
//! to size and finds what's in front, which takes more than the knob has. What
//! gets here is a byte, 1 if anything is and 2 if the clock goes at the bottom, the
//! color for the clock as red, green and blue, how much of each pixel is in front
//! if anything is, and a JPEG as large as the screen. While they still move it around, it comes with `?try`:
//! that one only shows.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use shell::gfx::photo::{FRONT, Front};
use shell::gfx::{self, rgb};
use shell::{Event, Photo};

use crate::art::{Frame, photo};
use crate::link::tell;
use crate::pages::{Reply, Request, part};

pub const PAGE: &str = "/photo";
pub const PICTURE: &str = "/photo.jpg";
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
    /// And whether it's one to keep.
    sent: Signal<CriticalSectionRawMutex, (Vec<u8>, bool)>,
    kept: Mutex<CriticalSectionRawMutex, RefCell<Option<Kept>>>,
}

/// The one they keep, for phones to see.
#[derive(Clone)]
pub struct Kept {
    jpeg: Arc<[u8]>,
    /// Another one is somewhere else.
    pub at: String,
    /// The color for the clock.
    pub ink: [u8; 3],
    pub low: bool,
}

impl Default for Studio {
    fn default() -> Studio {
        Studio::new()
    }
}

impl Studio {
    pub const fn new() -> Studio {
        Studio { sent: Signal::new(), kept: Mutex::new(RefCell::new(None)) }
    }

    pub fn kept(&self) -> Option<Kept> {
        self.kept.lock(|k| k.borrow().clone())
    }

    fn keep(&self, photo: &[u8]) {
        let Some(sent) = Sent::read(photo) else { return };
        let mark = sent.jpeg.iter().fold(0_u32, |h, b| h.wrapping_mul(31).wrapping_add(*b as u32));
        let kept = Kept { jpeg: sent.jpeg.into(), at: format!("{PICTURE}?{mark:08x}"), ink: [photo[1], photo[2], photo[3]], low: sent.low };
        self.kept.lock(|k| *k.borrow_mut() = Some(kept));
    }

    /// The photo itself, without the clock.
    pub fn picture(&self) -> Reply {
        self.kept().map_or(Reply::Unknown, |kept| Reply::Photo(kept.jpeg))
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match ask.method {
            "GET" => Reply::Page(part(include_str!("../baked/photo.html"))),
            "POST" if ask.bytes.len() < MOST && Sent::read(ask.bytes).is_some() => {
                self.sent.signal((ask.bytes.into(), ask.query != "try"));
                Reply::Json("{}".into())
            }
            "POST" => Reply::Bad("Couldn\u{2019}t open this photo.".into()),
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

/// Where one is drawn, and drawn over once others show.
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

pub async fn run(album: &impl Album, studio: &Studio) -> ! {
    // The one they keep, the one they tried last, and one to draw the next on:
    // what shows stays as it is meanwhile.
    let mut sheets = [const { None::<Sheet> }; 3];
    let mut develop = |sent: &[u8], keep: bool| {
        let photo = sheets[2].get_or_insert_with(Sheet::new).develop(sent)?;
        sheets.swap(if keep { 0 } else { 1 }, 2);
        Some(photo)
    };
    if let Some((kept, photo)) = album.load().and_then(|kept| develop(&kept, true).map(|photo| (kept, photo))) {
        studio.keep(&kept);
        tell(Event::Photo(photo)).await;
    }
    loop {
        let (new, keep) = studio.sent.wait().await;
        if let Some(photo) = develop(&new, keep) {
            tell(if keep { Event::Photo(photo) } else { Event::Trial(photo) }).await;
            if keep {
                studio.keep(&new);
                album.save(&new).await;
            }
        }
    }
}
