//! A stroke along a circle, with round ends.

use crate::kernels::{blend_color, mix_spread, spread};
use crate::tile::{Disc, Target};
use crate::trig::{self, Root};
use crate::{H, Rect, W};

/// Around the middle of the screen. Radii are 1/16 px, angles are turns (see
/// `trig`); a sweep of 65536 closes the ring.
#[derive(Clone, Copy, PartialEq)]
pub struct Arc {
    pub outer: i32,
    pub inner: i32,
    pub start: u16,
    pub sweep: u32,
}

impl Arc {
    /// `at` is where its circle's middle is, in px. Round ends included.
    pub fn bounds(&self, at: (i32, i32)) -> Rect {
        self.around(self.start, self.sweep).shift(at.0 - W / 2, at.1 - H / 2).intersect(Rect::SCREEN)
    }

    /// Several boxes, so the empty middle isn't sent.
    pub fn pieces(&self, at: (i32, i32), mut each: impl FnMut(Rect)) {
        const PIECE: u32 = 5461;
        let mut done = 0;
        while done < self.sweep {
            let sweep = PIECE.min(self.sweep - done);
            each(Arc { start: self.start.wrapping_add(done as u16), sweep, ..*self }.bounds(at));
            done += sweep;
        }
    }

    fn around(&self, start: u16, sweep: u32) -> Rect {
        if sweep >= 65536 {
            let r = (self.outer >> 4) + 2;
            return Rect { x0: W / 2 - r, y0: H / 2 - r, x1: W / 2 + r, y1: H / 2 + r };
        }
        let mid = (self.outer + self.inner) / 2;
        let pad = ((self.outer - self.inner) >> 5) + 2;
        let mut b = Rect { x0: W, y0: H, x1: 0, y1: 0 };
        let mut add = |turn: u16| {
            let (dx, dy) = trig::direction(turn);
            let (x, y) = (W / 2 + (dx * mid >> 18), H / 2 + (dy * mid >> 18));
            b = b.union(Rect { x0: x - pad, y0: y - pad, x1: x + pad + 1, y1: y + pad + 1 });
        };
        add(start);
        add(start.wrapping_add(sweep as u16));
        // The box also reaches every compass point the arc passes.
        let mut quarter = (start as u32 / 16384 + 1) * 16384;
        while quarter < start as u32 + sweep {
            add(quarter as u16);
            quarter += 16384;
        }
        b
    }
}

#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, arc: &Arc, at: (i32, i32), color: u16, a: u32) {
    let (outer, inner) = (Disc::new(arc.outer), Disc::new(arc.inner));
    let cap_r = (arc.outer - arc.inner) / 2;
    let cap = Disc::new(cap_r);
    let mid = arc.inner + cap_r;
    let whole = arc.sweep >= 65536;
    let (sx, sy) = trig::direction(arc.start);
    let (ex, ey) = trig::direction(arc.start.wrapping_add(arc.sweep as u16));
    let at_mid = |v: i32| v * mid >> 14;
    let ends = [(at_mid(sx), at_mid(sy)), (at_mid(ex), at_mid(ey))];
    // Q9 keeps the cross products in 32 bits.
    let (sx, sy, ex, ey) = (sx >> 5, sy >> 5, ex >> 5, ey >> 5);
    let reach = (arc.outer >> 4) + 1;
    let hole = (arc.inner >> 4) - 1;
    let (mid_x, mid_y) = at;
    let ink = spread(color);

    // Squared distances to the edges at a row, in pixels: the outermost and
    // innermost it can touch, and where it's all ring with no edge.
    let far2 = |dist: i32| reach * reach - dist * dist;
    let near2 = |dist: i32| if dist < hole { hole * hole - dist * dist } else { 0 };
    let (full_in, full_out) = ((arc.inner >> 4) + 2, (arc.outer >> 4) - 1);
    let full2 = |r: i32, dist: i32| r * r - dist * dist;
    let first = (area.y0 * 16 + 8 - mid_y * 16).abs() >> 4;
    let mut far_root = Root::new(far2(first));
    let mut near_root = Root::new(near2(first + 1));
    let mut in_root = Root::new(full2(full_in, first));
    let mut out_root = Root::new(full2(full_out, first + 1));

    for y in area.y0..area.y1 {
        let dy = y * 16 + 8 - mid_y * 16;
        let dist = dy.abs() >> 4;
        if dist > reach {
            continue;
        }
        let far = far_root.of(far2(dist)) + 1;
        let near = near_root.of(near2(dist + 1));
        let dy2 = dy * dy;
        let solid = (in_root.of(full2(full_in, dist)) + 1, out_root.of(full2(full_out, dist + 1)));

        for right in [false, true] {
            let half = |(near, far): (i32, i32)| {
                let (x0, x1) = if right { (mid_x + near, mid_x + far) } else { (mid_x - far, mid_x - near) };
                (x0.max(area.x0), x1.min(area.x1))
            };
            let (x0, x1) = half((near, far));
            if x0 >= x1 {
                continue;
            }
            let across = |x: i32| x * 16 + 8 - mid_x * 16;
            let after_start = |dx: i32| sx * dy - sy * dx >= 0;
            let before_end = |dx: i32| dx * ey - dy * ex >= 0;
            let narrow = arc.sweep <= 32768;
            // Each side of the wedge is a straight line, so what holds at both
            // ends of a run holds all along it.
            let all = |side: &dyn Fn(i32) -> bool| side(across(x0)) && side(across(x1 - 1));
            let in_wedge = whole
                || if narrow {
                    all(&after_start) && all(&before_end)
                } else {
                    all(&after_start) || all(&before_end)
                };
            let mut edge = |x0: i32, x1: i32| {
                let mut dx = across(x0);
                if in_wedge {
                    for p in t.row(y, x0, x1) {
                        let d2 = dx * dx + dy2;
                        let cover = outer.cover(d2) - inner.cover(d2);
                        if cover > 0 {
                            *p = mix_spread(*p, ink, cover as u32 * a >> 5);
                        }
                        dx += 16;
                    }
                    return;
                }
                for p in t.row(y, x0, x1) {
                    let d2 = dx * dx + dy2;
                    let mut cover = outer.cover(d2) - inner.cover(d2);
                    if cover > 0 {
                        let inside = if narrow {
                            after_start(dx) && before_end(dx)
                        } else {
                            after_start(dx) || before_end(dx)
                        };
                        if !inside {
                            let near = |(cx, cy): (i32, i32)| {
                                let (ox, oy) = (dx - cx, dy - cy);
                                if ox.abs().max(oy.abs()) > cap_r + 16 { 0 } else { cap.cover(ox * ox + oy * oy) }
                            };
                            cover = near(ends[0]).max(near(ends[1]));
                        }
                    }
                    if cover > 0 {
                        *p = mix_spread(*p, ink, cover as u32 * a >> 5);
                    }
                    dx += 16;
                }
            };
            let (s0, s1) = if solid.1 - solid.0 >= 8 { half(solid) } else { (0, 0) };
            if in_wedge && s1 - s0 >= 8 {
                edge(x0, s0);
                edge(s1, x1);
                blend_color(t.row(y, s0, s1), color, a);
            } else {
                edge(x0, x1);
            }
        }
    }
}
