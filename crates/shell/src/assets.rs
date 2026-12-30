//! Written by `crates/bake`, read straight from flash.

use gfx::{Font, Image};

/// Pictures are read as `u16`, so they need to start on an even address; the
/// vector copy is quicker still from a multiple of 16.
#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

macro_rules! baked {
    ($file:literal) => {{
        static DATA: &Aligned<[u8]> = &Aligned(*include_bytes!(concat!("../baked/", $file)));
        &DATA.0
    }};
}

/// Rows, and anything else you pick from a list.
pub const TEXT_18: Font = Font::new(baked!("text_18.font"));
pub const TEXT_16: Font = Font::new(baked!("text_16.font"));
pub const TEXT_22: Font = Font::new(baked!("text_22.font"));
pub const TITLE_28: Font = Font::new(baked!("title_28.font"));
pub const DIGITS_84: Font = Font::new(baked!("digits_84.font"));
pub const ICONS_18: Font = Font::new(baked!("icons_18.font"));
pub const ICONS_26: Font = Font::new(baked!("icons_26.font"));
pub const ICONS_38: Font = Font::new(baked!("icons_38.font"));
/// Only `12369`.
pub const NUMERALS: Font = Font::new(baked!("numerals.font"));
/// Only `0123456789-°`.
pub const DEGREES: Font = Font::new(baked!("degrees.font"));
/// What it's like outside; the last ones of the icons below.
pub const SKY_26: Font = Font::new(baked!("sky_26.font"));
pub const TICKS: Font = Font::new(baked!("ticks.font"));

/// Where each character of `TICKS` goes, from `0` on.
pub static TICK_AT: [(i32, i32); 60] = include!("../baked/ticks.rs");

pub fn app_icon(app: usize) -> Image {
    const SIZE: usize = TILE as usize;
    const BYTES: usize = SIZE * SIZE * 2;
    static ALL: &[u8] = baked!("apps.565");
    Image::new(SIZE as u16, SIZE as u16, &ALL[app * BYTES..][..BYTES])
}

// How large a tile and a thumbnail are, and the icons, which are characters in
// the fonts for them.
include!("../baked/names.rs");

pub struct Station {
    pub name: &'static str,
    pub url: &'static str,
    pub logo: Image,
    pub color: u16,
}

const fn station(name: &'static str, url: &'static str, logo: &'static [u8], color: u32) -> Station {
    Station { name, url, logo: Image::new(TILE as u16, TILE as u16, logo), color: gfx::rgb(color) }
}

pub static STATIONS: [Station; 12] = [
    station("NRK P1 Oslo", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p1_mp3_h", baked!("nrk_p1.565"), 0x061528),
    station("NRK P2", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p2_aac_h", baked!("nrk_p2.565"), 0x280514),
    station("NRK P3", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p3_mp3_h", baked!("nrk_p3.565"), 0x282305),
    station("NRK MP3", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/mp3_mp3_h", baked!("nrk_mp3.565"), 0x052819),
    station("NRK Jazz", "http://cdn0-47115-liveicecast0.dna.contentdelivery.net/jazz_mp3_h", baked!("nrk_jazz.565"), 0x150528),
    station("NRK Nyheter", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/nyheter_aac_h", baked!("nrk_nyheter.565"), 0x051428),
    station("P4 Norge", "https://p4.p4groupaudio.com/P04_MM", baked!("p4.565"), 0x280a0b),
    station("P5 Hits", "https://p5.p4groupaudio.com/P05_MM", baked!("p5.565"), 0x280506),
    station("P9 Retro", "https://p9.p4groupaudio.com/P09_MH", baked!("p9.565"), 0x062818),
    station("Radio Rock", "https://live-bauerno.sharp-stream.com/radiorock_no_mp3", baked!("radio_rock.565"), 0x282828),
    station("Radio Norge", "https://live-bauerno.sharp-stream.com/radionorge_no_mp3", baked!("radio_norge.565"), 0x280505),
    station("NRJ Norge", "https://live-bauerno.sharp-stream.com/kiss_no_mp3", baked!("nrj.565"), 0x280505),
];

pub const LIKED_SONGS: Image = Image::new(TILE as u16, TILE as u16, baked!("liked.565"));
