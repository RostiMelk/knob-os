//! Written by `crates/bake`, read straight from flash.

use gfx::{Font, Image};

macro_rules! font {
    ($name:literal) => {{
        // One copy, however often the constant is used: fonts are told apart by
        // where they are.
        static FILE: [u8; include_bytes!(concat!("../baked/", $name, ".font")).len()] =
            *include_bytes!(concat!("../baked/", $name, ".font"));
        Font::new(&FILE)
    }};
}

macro_rules! tiles {
    ($name:literal) => {
        gfx::pixels!(concat!("../baked/", $name, ".565"))
    };
}

/// Rows, and anything else you pick from a list.
pub const TEXT_18: Font = font!("text_18");
pub const TEXT_16: Font = font!("text_16");
pub const TEXT_22: Font = font!("text_22");
pub const TITLE_28: Font = font!("title_28");
pub const DIGITS_84: Font = font!("digits_84");
pub const ICONS_18: Font = font!("icons_18");
pub const ICONS_26: Font = font!("icons_26");
pub const ICONS_38: Font = font!("icons_38");
/// Only `12369`.
pub const NUMERALS: Font = font!("numerals");
/// Only `0123456789-°`.
pub const DEGREES: Font = font!("degrees");
/// What it's like outside; the last ones of the icons below.
pub const SKY_26: Font = font!("sky_26");
pub const TICKS: Font = font!("ticks");

/// Where each character of `TICKS` goes, from `0` on.
pub static TICK_AT: [(i32, i32); 60] = include!("../baked/ticks.rs");

pub fn app_icon(app: usize) -> Image {
    const SIZE: usize = TILE as usize;
    static ALL: &[u16] = tiles!("apps");
    Image::new(SIZE as u16, SIZE as u16, &ALL[app * SIZE * SIZE..][..SIZE * SIZE])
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

const fn station(name: &'static str, url: &'static str, logo: &'static [u16], color: u32) -> Station {
    Station { name, url, logo: Image::new(TILE as u16, TILE as u16, logo), color: gfx::rgb(color) }
}

pub static STATIONS: [Station; 12] = [
    station("NRK P1 Oslo", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p1_mp3_h", tiles!("nrk_p1"), 0x061528),
    station("NRK P2", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p2_aac_h", tiles!("nrk_p2"), 0x280514),
    station("NRK P3", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/p3_mp3_h", tiles!("nrk_p3"), 0x282305),
    station("NRK MP3", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/mp3_mp3_h", tiles!("nrk_mp3"), 0x052819),
    station("NRK Jazz", "http://cdn0-47115-liveicecast0.dna.contentdelivery.net/jazz_mp3_h", tiles!("nrk_jazz"), 0x150528),
    station("NRK Nyheter", "https://cdn0-47115-liveicecast0.dna.contentdelivery.net/nyheter_aac_h", tiles!("nrk_nyheter"), 0x051428),
    station("P4 Norge", "https://p4.p4groupaudio.com/P04_MM", tiles!("p4"), 0x280a0b),
    station("P5 Hits", "https://p5.p4groupaudio.com/P05_MM", tiles!("p5"), 0x280506),
    station("P9 Retro", "https://p9.p4groupaudio.com/P09_MH", tiles!("p9"), 0x062818),
    station("Radio Rock", "https://live-bauerno.sharp-stream.com/radiorock_no_mp3", tiles!("radio_rock"), 0x282828),
    station("Radio Norge", "https://live-bauerno.sharp-stream.com/radionorge_no_mp3", tiles!("radio_norge"), 0x280505),
    station("NRJ Norge", "https://live-bauerno.sharp-stream.com/kiss_no_mp3", tiles!("nrj"), 0x280505),
];

pub const LIKED_SONGS: Image = Image::new(TILE as u16, TILE as u16, tiles!("liked"));
