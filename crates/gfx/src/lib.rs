#![cfg_attr(target_arch = "xtensa", no_std, feature(asm_experimental_arch))]
//! A software renderer for one screen: 360x360, round, RGB565, driven by an
//! ESP32-S3 over quad SPI.
//!
//! The panel sets the budget. A full frame takes 12 ms to send, during which
//! the CPU gets 28 cycles per pixel, so anything cheaper than that is limited
//! by the wire and the way to go faster is to send less. Hence:
//!
//! - `list`: apps describe the whole screen every frame, in a flat array.
//! - `engine`: compares it with the previous frame, finds the pixels that can
//!   have changed, and cuts them into tiles that fit internal SRAM. Corners the
//!   round glass hides are never drawn or sent.
//! - `raster`: draws one tile while DMA sends the one before it, with a module
//!   in `shape` for each kind of thing.
//! - `effects`: gets glass ready, which is `frost`.
//! - `kernels`: inner loops, in vector assembly on the chip.

mod effects;
pub mod engine;
pub mod font;
mod frost;
mod kernels;
pub mod list;
mod raster;
mod shape;
mod tile;
pub mod trig;

pub use engine::Engine;
pub use font::Font;
pub use kernels::mix;
pub use list::{Align, Image, List, Zoom};
pub use shape::arc::Arc;
pub use shape::bow::Bow;
pub use shape::burn::Burn;
pub use shape::code::Code;
pub use shape::dial::{Dial, DialInk};
pub use shape::flower::{self, Flower, Petal};
pub use shape::glow::{self, Glow};
pub use shape::mark::Mark;
pub use shape::photo::{self, Photo};
pub use shape::pour::{Pour, Wave};
pub use shape::ring::{MARKS, Ring, Tick};
pub use shape::sand::{self, Sand};
pub use shape::shade::{Metal, Shade};
pub use shape::swarm::Swarm;
pub use shape::web::{self, Web};

pub const W: i32 = 360;
pub const H: i32 = 360;

pub const fn rgb(c: u32) -> u16 {
    ((c >> 8 & 0xf800) | (c >> 5 & 0x07e0) | (c >> 3 & 0x001f)) as u16
}

/// The other way around, as close as it gets.
pub const fn wide(c: u16) -> u32 {
    let (r, g, b) = (c as u32 >> 11, c as u32 >> 5 & 63, c as u32 & 31);
    (r * 255 / 31) << 16 | (g * 255 / 63) << 8 | b * 255 / 31
}

/// 4x4 ordered dither, 0..16, hiding the steps RGB565 shows in smooth light.
pub const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A file of little-endian RGB565, built in. The vector copy is quickest from a
/// multiple of 16.
#[macro_export]
macro_rules! pixels {
    ($file:expr) => {{
        #[repr(C, align(16))]
        struct Aligned<T>(T);
        static FILE: Aligned<[u8; include_bytes!($file).len()]> = Aligned(*include_bytes!($file));
        // SAFETY: it's aligned, and any two bytes are a pixel.
        unsafe { core::slice::from_raw_parts(FILE.0.as_ptr().cast::<u16>(), FILE.0.len() / 2) }
    }};
}

/// Half-open: `x1` and `y1` are just outside.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub const EMPTY: Rect = Rect { x0: 0, y0: 0, x1: 0, y1: 0 };
    pub const SCREEN: Rect = Rect { x0: 0, y0: 0, x1: W, y1: H };

    pub const fn sized(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x0: x, y0: y, x1: x + w, y1: y + h }
    }

    pub fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    pub fn w(&self) -> i32 {
        self.x1 - self.x0
    }

    pub fn h(&self) -> i32 {
        self.y1 - self.y0
    }

    pub fn area(&self) -> i32 {
        if self.is_empty() { 0 } else { self.w() * self.h() }
    }

    pub fn shift(&self, dx: i32, dy: i32) -> Rect {
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }

    pub fn intersect(&self, o: Rect) -> Rect {
        Rect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        }
    }

    pub fn union(&self, o: Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    pub fn contains(&self, o: Rect) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }

    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    pub fn grow(&self, by: i32) -> Rect {
        Rect { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }
}
