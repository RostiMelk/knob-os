//! What the radio can play: the stations it comes with, or a household's own.

use gfx::Image;

use crate::assets::{self, STATIONS, TILE};

#[derive(Clone, Copy)]
pub struct Station {
    pub name: &'static str,
    pub url: &'static str,
    pub logo: Logo,
    /// What it's known by, `0xRRGGBB`.
    pub color: u32,
}

#[derive(Clone, Copy)]
pub enum Logo {
    /// Among the pictures this comes with.
    Ours(u8),
    Theirs(Image),
}

impl Station {
    pub fn logo(&self) -> Image {
        match self.logo {
            Logo::Ours(i) => assets::station_logo(i as usize),
            Logo::Theirs(image) => image,
        }
    }
}

pub const MOST_STATIONS: usize = 24;

/// The page that installs hands over a list of its own as a line for each
/// station, `name`, `url` and `0a1b2c` with tabs between them, and blank bytes
/// up to here. After that come the pixels of their logos in the same order.
pub const LINES: usize = 8192;
pub const LOGO: usize = (TILE * TILE) as usize * 2;

fn lines(list: &[u8]) -> impl Iterator<Item = (&str, &str, u32)> {
    let text = list.get(..LINES).unwrap_or_default().split(|b| *b == 0xff).next().unwrap_or_default();
    let all = core::str::from_utf8(text).unwrap_or_default().lines();
    all.map_while(|line| {
        let mut parts = line.split('\t');
        let (name, url) = (parts.next()?, parts.next()?);
        Some((name, url, u32::from_str_radix(parts.next()?, 16).ok()?))
    })
    .take(MOST_STATIONS)
}

/// How long a list is, going by its lines. 0 if there's none.
pub fn length(list: &[u8]) -> usize {
    match lines(list).count() {
        0 => 0,
        n => LINES + n * LOGO,
    }
}

/// Reads a list into `room`. Those the radio comes with if there's none.
pub fn read(list: &'static [u8], room: &'static mut [Station; MOST_STATIONS]) -> &'static [Station] {
    // SAFETY: any two bytes are a pixel.
    let (before, pixels, _) = unsafe { list.get(LINES..).unwrap_or_default().align_to::<u16>() };
    assert!(before.is_empty(), "the list has to start at an even address");
    let logos = pixels.chunks_exact(LOGO / 2).map(|px| Image::new(TILE as u16, TILE as u16, px));
    let mut n = 0;
    for ((to, (name, url, color)), logo) in room.iter_mut().zip(lines(list)).zip(logos) {
        *to = Station { name, url, logo: Logo::Theirs(logo), color };
        n += 1;
    }
    if n == 0 { STATIONS } else { &room[..n] }
}
