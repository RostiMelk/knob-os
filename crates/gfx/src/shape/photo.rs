//! A photo all over the screen, and once more whatever in it stands in front of
//! what was drawn on it.

use crate::kernels::{blend_pixels, mix};
use crate::list::Image;
use crate::shape::squircle::{self, Source};
use crate::tile::Target;
use crate::{Rect, W};

/// The part of the screen where something can stand behind it.
pub const BAND: Rect = Rect { x0: 0, y0: 62, x1: W, y1: 154 };
const WIDE: usize = BAND.x1 as usize / 2;
/// Two pixels to a byte, the left one first.
pub const FRONT: usize = WIDE * (BAND.y1 - BAND.y0) as usize;

/// How wide it is on all of the screen, in 1/16 px.
pub const WHOLE: i32 = W * 16;

pub struct Photo {
    pub full: Image,
    /// For drawing it at about half its size.
    pub half: Image,
    pub front: Option<Front>,
}

/// What the clock stands behind.
#[derive(Clone, Copy)]
pub struct Front {
    /// How much of each pixel in the band, 0..=15.
    cover: &'static [u8; FRONT],
    /// There's nothing of it outside of this.
    pub bounds: Rect,
}

impl Front {
    pub const fn new(cover: &'static [u8; FRONT]) -> Front {
        let (mut left, mut right, mut i) = (WIDE, 0, 0);
        while i < FRONT {
            if cover[i] > 0 {
                let x = i % WIDE;
                left = if x < left { x } else { left };
                right = if x >= right { x + 1 } else { right };
            }
            i += 1;
        }
        Front { cover, bounds: Rect { x0: left as i32 * 2, x1: right as i32 * 2, ..BAND } }
    }
}

impl PartialEq for Photo {
    fn eq(&self, o: &Photo) -> bool {
        core::ptr::eq(self, o)
    }
}

/// Somewhere in what's in front, in 16.16 of the photo's pixels.
pub struct Across<'a> {
    row: &'a [u8],
    pub at: i32,
    pub step: i32,
}

impl Across<'_> {
    /// `y` is in pixels of the photo.
    pub fn new(front: &Front, y: i32, at: i32, step: i32) -> Option<Across<'static>> {
        let row = (BAND.y0..BAND.y1).contains(&y).then(|| &front.cover[(y - BAND.y0) as usize * WIDE..][..WIDE])?;
        Some(Across { row, at, step })
    }

    /// Puts that much of `src` back over what's there.
    #[inline(never)]
    pub fn put(mut self, dst: &mut [u16], src: &[u16], a: u32) {
        for (d, s) in dst.iter_mut().zip(src) {
            let x = (self.at >> 16).clamp(0, BAND.x1 - 1) as usize;
            let level = self.row[x / 2] >> (4 - x % 2 * 4) & 15;
            if level > 0 {
                *d = mix(*d, *s, (level as u32 * a * 137 + 1024) >> 11);
            }
            self.at += self.step;
        }
    }
}

/// `size` is how wide it is, and like its middle in 1/16 px.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, photo: &Photo, front: bool, a: u32) {
    let front = match &photo.front {
        Some(some) if front => Some(some),
        None if front => return,
        _ => None,
    };
    if size != WHOLE {
        let image = if size <= W * 9 { photo.half } else { photo.full };
        return squircle::scaled(t, area, cx, cy, size, &Source::Image(image.round()), front, a);
    }
    for y in area.y0..area.y1 {
        let src = &photo.full.px[(y * W + area.x0) as usize..][..area.w() as usize];
        let dst = t.row(y, area.x0, area.x1);
        match front {
            None => blend_pixels(dst, src, a),
            Some(front) => {
                if let Some(across) = Across::new(front, y, area.x0 << 16, 1 << 16) {
                    across.put(dst, src, a);
                }
            }
        }
    }
}
