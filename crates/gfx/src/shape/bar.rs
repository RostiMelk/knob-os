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
    let long = trig::root((dx * dx + dy * dy) as u32);
    // Which way it goes, Q14. One without a length is a dot.
    let (ux, uy) = if long > 0 { ((dx << 14) / long, (dy << 14) / long) } else { (1 << 14, 0) };
    let cap = Disc::new(width / 2);
    let thick = Thick { ux, uy, long, dx, dy, r: width * 8 + 128, cap, ink, a };
    // Only what's near the line: across it, the distance grows by `uy` for every
    // pixel. In px.
    let steep = uy.abs() > 256;
    let (reach, per) = ((width / 2 + 16) << 14, if steep { (1 << 24) / uy } else { 0 });
    for y in area.y0..area.y1 {
        let py = y * 16 + 8 - from.1;
        let (mut x0, mut x1) = (area.x0, area.x1);
        if steep {
            let at = |far: i32| from.0 + ((far >> 12) * (per >> 2) >> 10);
            let (p, q) = (at(py * ux - reach), at(py * ux + reach));
            x0 = x0.max((p.min(q) >> 4) - 1);
            x1 = x1.min((p.max(q) >> 4) + 2);
        }
        if x0 < x1 {
            thick.row(t.row(y, x0, x1), x0 * 16 + 8 - from.0, py);
        }
    }
}

struct Thick {
    ux: i32,
    uy: i32,
    long: i32,
    dx: i32,
    dy: i32,
    /// Half its width, in 1/256 px, and half a pixel.
    r: i32,
    cap: Disc,
    ink: u32,
    a: u32,
}

impl Thick {
    /// By itself, so that it all fits in registers. `px` and `py` are from where
    /// the line starts to the middle of the first pixel.
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    fn row(&self, out: &mut [u16], px: i32, py: i32) {
        let (ux, uy) = (self.ux, self.uy);
        let (mut along, mut off) = (px * ux + py * uy, px * uy - py * ux);
        let end = (self.long + 1) << 14;
        let (r, a, color) = (self.r, self.a, self.ink as u16 | (self.ink >> 16) as u16);
        let first = out.as_ptr();
        for p in out.iter_mut() {
            let cover = if (along as u32) < end as u32 {
                // In 1/256 px, for a thin line that turns without steps.
                r - (off.abs() >> 10) >> 3
            } else {
                // SAFETY: both are in `out`.
                let px = px + unsafe { (p as *const u16).offset_from(first) } as i32 * 16;
                let (x, y) = if along < 0 { (px, py) } else { (px - self.dx, py - self.dy) };
                self.cap.cover(x * x + y * y)
            };
            if cover > 0 {
                let part = cover.min(32) as u32 * a >> 5;
                *p = if part == 32 { color } else { mix_spread(*p, self.ink, part) };
            }
            along += ux << 4;
            off += uy << 4;
        }
    }
}
