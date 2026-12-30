//! Written by `crates/bake`, read straight from flash.

use gfx::{Dial, DialInk, Font, Image, Mark};

use crate::stations::Station;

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
pub const NUMERALS: Font = font!("numerals");
pub const DEGREES: Font = font!("degrees");
pub const HOURS: Font = font!("hours");
/// What it's like outside; the last ones of the icons below.
pub const SKY_26: Font = font!("sky_26");
pub const TICKS: Font = font!("ticks");

/// Where each character of `TICKS` goes, from `0` on.
pub static TICK_AT: [(i32, i32); 60] = include!("../baked/ticks.rs");

macro_rules! dial {
    ($name:literal) => {{
        static INK: DialInk = Dial::read(include_bytes!(concat!("../baked/", $name, ".dial")));
        Dial(&INK)
    }};
}

pub const TRACK: Dial = dial!("track");
pub const SUNBURST: Dial = dial!("sunburst");

/// The hours around Contour from 12 on, and where on the screen each starts.
pub static CONTOUR: [(i32, i32, Mark); 12] = {
    const ALL: &[u8] = include_bytes!("../baked/contour.far");
    include!("../baked/contour.rs")
};

pub fn app_icon(app: usize) -> Image {
    static ALL: &[u16] = tiles!("apps");
    one_of(ALL, app)
}

/// Drawn by `assets/sounds/draw.py`.
pub fn sound_picture(sound: usize) -> Image {
    static ALL: &[u16] = tiles!("sounds");
    one_of(ALL, sound)
}

fn one_of(all: &'static [u16], i: usize) -> Image {
    const SIZE: usize = TILE as usize;
    Image::new(SIZE as u16, SIZE as u16, &all[i * SIZE * SIZE..][..SIZE * SIZE])
}

// How large a tile and a thumbnail are, and the icons, which are characters in
// the fonts for them.
include!("../baked/names.rs");

/// From `assets/stations`.
pub static STATIONS: &[Station] = &include!("../baked/stations.rs");

pub const LIKED_SONGS: Image = Image::new(TILE as u16, TILE as u16, tiles!("liked"));
