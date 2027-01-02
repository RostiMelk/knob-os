//! Written by `crates/bake`, read straight from flash.

use alloc::vec;
use core::sync::atomic::{AtomicPtr, Ordering};

use gfx::{Dial, DialInk, Font, H, Image, Mark, cup, sand};

use crate::app::Module;
use crate::sounds::Sound;
use crate::stations::{Logo, Station};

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
/// What lights icons, and what makes pictures end in the dark.
pub const LIGHTS: Font = font!("lights");
pub const NUMERALS: Font = font!("numerals");
pub const DEGREES: Font = font!("degrees");
pub const HOURS: Font = font!("hours");
/// Fat ones, each to go to a place on the screen. The 1 is a 12.
pub const BUBBLE: Font = font!("bubble");
pub static BUBBLES: [(&str, i32, i32); 4] = include!("../baked/bubble.rs");
/// What it's like outside; the last ones of the icons below.
pub const SKY_26: Font = font!("sky_26");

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

const SIZE: usize = (TILE * TILE) as usize;
const APPS: usize = Module::ALL.len();
const SOUNDS: usize = Sound::ALL.len();
/// How many pixels all pictures have that this comes with.
pub const PICTURES: usize = SMALLER + BADGES * SMALL_SIZE;
/// Where the sand starts.
const SAND: usize = (APPS + SOUNDS + 3) * SIZE;
const LOGOS: usize = SAND + sand::BYTES / 2;
const SMALLER: usize = LOGOS + OURS.len() * SIZE;
const SMALL_SIZE: usize = (BADGE * BADGE) as usize;

/// Those pixels, for a knob to unpack: they take four times the room in its
/// flash. They're little-endian, and `zlib` packed them.
#[cfg(feature = "packed")]
pub static PACKED: &[u8] = include_bytes!("../baked/pictures.z");

#[cfg(feature = "packed")]
static UNPACKED: AtomicPtr<[u16; PICTURES]> = AtomicPtr::new(core::ptr::null_mut());

/// Say where they are before anything is drawn.
#[cfg(feature = "packed")]
pub fn unpacked(pictures: &'static mut [u16; PICTURES]) {
    UNPACKED.store(pictures, Ordering::Release);
}

#[cfg(feature = "packed")]
fn pictures() -> &'static [u16] {
    // SAFETY: it's nothing, or what `unpacked` was given for good.
    unsafe { UNPACKED.load(Ordering::Acquire).as_ref() }.expect("nobody unpacked the pictures")
}

#[cfg(not(feature = "packed"))]
fn pictures() -> &'static [u16] {
    tiles!("pictures")
}

fn tile(from: usize) -> Image {
    Image::new(TILE as u16, TILE as u16, &pictures()[from..][..SIZE])
}

fn picture(i: usize) -> Image {
    tile(i * SIZE)
}

pub fn app_icon(app: usize) -> Image {
    picture(app).round()
}

/// Drawn by `assets/faces/sand.py`.
pub fn sand() -> &'static [u8; sand::BYTES] {
    let px = &pictures()[SAND..][..sand::BYTES / 2];
    // SAFETY: it's as long, and every pixel is two bytes.
    unsafe { &*px.as_ptr().cast() }
}

static CUPS: AtomicPtr<cup::Maps> = AtomicPtr::new(core::ptr::null_mut());

/// Once someone painted them.
pub fn cups() -> Option<&'static cup::Maps> {
    // SAFETY: it's nothing, or what `cups_at` was given for good.
    unsafe { CUPS.load(Ordering::Acquire).as_ref() }
}

pub fn cups_at(maps: &'static mut cup::Maps) {
    CUPS.store(maps, Ordering::Release);
}

/// Half a megabyte, so only for those who have a use for it. Each step takes a
/// few ms on a knob, where there's other work to do in between.
pub fn paint_cups() -> impl Iterator<Item = ()> {
    let mut maps = cups().is_none().then(|| {
        let room = vec![0u16; size_of::<cup::Maps>() / 2].leak();
        // SAFETY: it's as large, and made of the same.
        unsafe { &mut *room.as_mut_ptr().cast::<cup::Maps>() }
    });
    let rows = if maps.is_some() { H } else { 0 };
    (0..rows).step_by(2).map(move |y| {
        if let Some(maps) = &mut maps {
            cup::paint(maps, y);
        }
        if y + 2 == H && let Some(maps) = maps.take() {
            cups_at(maps);
        }
    })
}

/// Drawn by `assets/sounds/draw.py`.
pub fn sound_picture(sound: usize) -> Image {
    picture(APPS + sound)
}

pub fn liked_songs() -> Image {
    picture(APPS + SOUNDS)
}

pub fn bulb(on: bool) -> Image {
    picture(APPS + SOUNDS + 1 + on as usize).round()
}

pub fn badge(i: usize) -> Image {
    Image::new(BADGE as u16, BADGE as u16, &pictures()[SMALLER + i * SMALL_SIZE..][..SMALL_SIZE]).round()
}

pub fn station_logo(i: usize) -> Image {
    tile(LOGOS + i * SIZE)
}

// How large a tile and a thumbnail are, and the icons, which are characters in
// the fonts for them.
include!("../baked/names.rs");

/// From `assets/stations`.
pub static STATIONS: &[Station] = OURS;
const OURS: &[Station] = &include!("../baked/stations.rs");
