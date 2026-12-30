//! A sign drawn with one line, at any weight.

use crate::Rect;
use crate::kernels::{mix_spread, spread};
use crate::tile::Target;

/// How far every pixel in a box is from the middle of the line, in 1/16 px.
#[derive(Clone, Copy)]
pub struct Mark {
    pub w: u16,
    pub h: u16,
    pub far: &'static [u8],
}

impl PartialEq for Mark {
    fn eq(&self, o: &Mark) -> bool {
        core::ptr::eq(self.far, o.far)
    }
}

/// How much of a pixel is ink, 0..=32, `inside` the edge by so many 1/16 px.
#[inline(always)]
fn cover(inside: i32) -> u32 {
    (inside * 2 + 16).clamp(0, 32) as u32
}

/// A pixel that's this much further from the line than its edge has no ink, and
/// neither do those around it: as many as the rest of the way there takes. Half
/// a pixel for the edge, and one either way for reading in between.
const NEAR: i32 = 40;

/// `x` and `y` are where its box starts, in 1/16 px, `zoom` is of 256, and
/// `width` that of its line before that.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, mark: &Mark, x: i32, y: i32, zoom: i32, width: i32, color: u16, a: u32) {
    let ink = spread(color);
    let (w, h, r) = (mark.w as i32, mark.h as i32, width / 2);
    if zoom == 256 {
        let (x, y) = (x >> 4, y >> 4);
        for row in area.y0..area.y1 {
            let far = &mark.far[((row - y) * w + area.x0 - x) as usize..];
            let out = t.row(row, area.x0, area.x1);
            let mut i = 0;
            while i < out.len() {
                let inside = r - far[i] as i32;
                let cover = cover(inside);
                if cover > 0 {
                    out[i] = mix_spread(out[i], ink, cover * a >> 5);
                }
                i += 1 + (-inside - NEAR).max(0) as usize / 16;
            }
        }
        return;
    }
    // Distances can be read in between, so it's as sharp at any size.
    let step = (1 << 16) / zoom;
    let from = |p: i32, at: i32| ((p * 16 + 8 - at) * step >> 4) - 128;
    for row in area.y0..area.y1 {
        let v = from(row, y).clamp(0, (h - 1) * 256 - 1);
        let (upper, down) = (&mark.far[((v >> 8) * w) as usize..], v & 255);
        let first = from(area.x0, x);
        let out = t.row(row, area.x0, area.x1);
        let mut n = 0;
        while n < out.len() {
            let at = (first + n as i32 * step).clamp(0, (w - 1) * 256 - 1);
            let (i, right) = ((at >> 8) as usize, at & 255);
            let away = upper[i] as i32 - r - NEAR;
            if away > 0 {
                n += 1 + (away * zoom >> 12) as usize;
                continue;
            }
            let between = |i: usize| upper[i] as i32 * (256 - right) + upper[i + 1] as i32 * right;
            let far = (between(i) * (256 - down) + between(i + w as usize) * down) >> 16;
            let cover = cover((r - far) * zoom >> 8);
            if cover > 0 {
                out[n] = mix_spread(out[n], ink, cover * a >> 5);
            }
            n += 1;
        }
    }
}
