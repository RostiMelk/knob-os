//! A straight line with round ends.

use crate::kernels::{mix_spread, spread};
use crate::tile::{Disc, Target};
use crate::{Rect, trig};

/// In 1/16 px. It ends in half circles around `from` and `to`.
#[derive(Clone, Copy, PartialEq)]
pub struct Bar {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub width: i32,
}

impl Bar {
    pub fn bounds(&self) -> Rect {
        let Bar { from, to, width } = *self;
        let r = width / 2 + 8;
        Rect {
            x0: (from.0.min(to.0) - r) >> 4,
            y0: (from.1.min(to.1) - r) >> 4,
            x1: ((from.0.max(to.0) + r) >> 4) + 1,
            y1: ((from.1.max(to.1) + r) >> 4) + 1,
        }
    }

    /// The box around a slanted line is mostly not the line, so this is several.
    pub fn pieces(&self, mut each: impl FnMut(Rect)) {
        const PIECE: i32 = 36 * 16;
        let (from, to) = (self.from, self.to);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let n = dx.abs().max(dy.abs()) / PIECE + 1;
        let at = |i: i32| (from.0 + dx * i / n, from.1 + dy * i / n);
        for i in 0..n {
            each(Bar { from: at(i), to: at(i + 1), width: self.width }.bounds());
        }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, bar: &Bar, color: u16, a: u32) {
    let Bar { from, to, width } = *bar;
    let ink = spread(color);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = trig::isqrt((dx * dx + dy * dy) as u32) as i32;
    // Which way it goes, Q14. One without a length is a dot.
    let (ux, uy) = if long > 0 { ((dx << 14) / long, (dy << 14) / long) } else { (1 << 14, 0) };
    let r = width * 8;
    let cap = Disc::new(width / 2);
    for y in area.y0..area.y1 {
        let py = y * 16 + 8 - from.1;
        // Only what's near the line: across it, the distance grows by `uy` for
        // every pixel.
        let (mut x0, mut x1) = (area.x0, area.x1);
        let reach = (width / 2 + 16) << 14;
        if uy.abs() > 256 {
            let mid = py * ux;
            let (p, q) = ((mid - reach) / uy, (mid + reach) / uy);
            x0 = x0.max((p.min(q) + from.0) >> 4);
            x1 = x1.min(((p.max(q) + from.0) >> 4) + 1);
        }
        if x0 >= x1 {
            continue;
        }
        let mut px = x0 * 16 + 8 - from.0;
        for p in t.row(y, x0, x1) {
            let along = (px * ux + py * uy) >> 14;
            let cover = if along < 0 {
                cap.cover(px * px + py * py)
            } else if along > long {
                cap.cover((px - dx) * (px - dx) + (py - dy) * (py - dy))
            } else {
                // In 1/256 px, for a thin line that turns without steps.
                let off = (px * uy - py * ux).abs() >> 10;
                ((r - off + 128) >> 3).clamp(0, 32)
            };
            if cover > 0 {
                *p = mix_spread(*p, ink, cover as u32 * a >> 5);
            }
            px += 16;
        }
    }
}
