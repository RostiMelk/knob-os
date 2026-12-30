//! A piece of the screen that's being drawn, and what round things in it need.

use crate::Rect;

pub struct Target<'a> {
    pub px: &'a mut [u16],
    pub rect: Rect,
    stride: usize,
}

impl Target<'_> {
    pub fn new(px: &mut [u16], rect: Rect) -> Target<'_> {
        Target { px, rect, stride: rect.w() as usize }
    }

    /// Where that pixel is in `px`, and how far it is to the one below it.
    #[inline(always)]
    pub fn place(&self, x: i32, y: i32) -> (usize, usize) {
        ((y - self.rect.y0) as usize * self.stride + (x - self.rect.x0) as usize, self.stride)
    }

    /// The pixels of row `y` from `x0` to `x1`, screen coordinates.
    #[inline(always)]
    pub fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u16] {
        let at = (y - self.rect.y0) as usize * self.stride;
        &mut self.px[at + (x0 - self.rect.x0) as usize..at + (x1 - self.rect.x0) as usize]
    }
}

/// How much of a pixel a disc covers, 0..=32. `r2` is the pixel's squared
/// distance from the middle and `r` the disc's radius, in 1/16 px. Near the
/// edge (r^2 - d^2) / 2r is the distance to it, so no square root is needed.
pub struct Disc {
    r2: i32,
    inv: i32,
}

impl Disc {
    #[inline(always)]
    pub fn new(r: i32) -> Disc {
        Disc { r2: r * r, inv: if r > 0 { 65536 / (2 * r) } else { 65536 } }
    }

    #[inline(always)]
    pub fn cover(&self, d2: i32) -> i32 {
        let gap = (self.r2 - d2) >> 6;
        ((gap * self.inv >> 9) + 16).clamp(0, 32)
    }
}

/// Runs `edge` on each partly covered pixel of a rounded box's row and `solid`
/// on the run between them.
#[inline(always)]
pub fn rounded_row(
    y: i32, area: Rect, rect: Rect, radius: i32, disc: &Disc,
    mut edge: impl FnMut(i32, u32), mut solid: impl FnMut(i32, i32),
) {
    let from_top = y - rect.y0;
    let from_bottom = rect.y1 - 1 - y;
    let depth = from_top.min(from_bottom);
    if depth >= radius {
        return solid(area.x0, area.x1);
    }
    let dy = (radius - depth) * 16 - 8;
    let dy2 = dy * dy;
    let mut inset = 0;
    while inset < radius {
        let dx = (radius - inset) * 16 - 8;
        let cover = disc.cover(dx * dx + dy2);
        if cover == 32 {
            break;
        }
        if cover > 0 {
            let (left, right) = (rect.x0 + inset, rect.x1 - 1 - inset);
            if left >= area.x0 && left < area.x1 {
                edge(left, cover as u32);
            }
            if right >= area.x0 && right < area.x1 {
                edge(right, cover as u32);
            }
        }
        inset += 1;
    }
    let (x0, x1) = (area.x0.max(rect.x0 + inset), area.x1.min(rect.x1 - inset));
    if x0 < x1 {
        solid(x0, x1);
    }
}
