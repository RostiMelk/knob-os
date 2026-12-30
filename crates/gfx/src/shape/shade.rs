//! Brushed metal in one light: brightest right after a line from the middle,
//! and darker all the way around to the other side of it.

use crate::kernels::mix;
use crate::tile::{Disc, Target};
use crate::{BAYER, Rect, W};

const STEPS: usize = 64;

/// Two pixels next to each other in every shade, for either pair of the dither
/// and each of its rows.
type Pairs = [[[u32; STEPS]; 2]; 4];

/// Every shade from `dark` to lit.
pub struct Metal {
    pairs: Pairs,
    pub dark: u16,
}

impl Metal {
    pub const fn new(dark: u32, lit: u32) -> Metal {
        let mut pairs = [[[0; STEPS]; 2]; 4];
        let mut i = 0;
        while i < 16 * STEPS {
            let (row, x, level) = (i / STEPS / 4, i / STEPS % 4, i % STEPS);
            let mut color = 0;
            let mut channel = 0;
            while channel < 3 {
                let (shift, bits) = ([16, 8, 0][channel], [5, 6, 5][channel]);
                let (from, to) = (dark >> shift & 255, lit >> shift & 255);
                // In 1/16 of a step the screen can show.
                let v = (from * (STEPS - 1 - level) as u32 + to * level as u32) * ((16 << bits) - 16) / (255 * (STEPS as u32 - 1));
                color = color << bits | (v + BAYER[row][x] as u32) >> 4;
                channel += 1;
            }
            pairs[row][x / 2][level] |= color << (x % 2 * 16);
            i += 1;
        }
        Metal { pairs, dark: crate::rgb(dark) }
    }
}

#[derive(Clone, Copy)]
pub struct Shade {
    /// Where the light is.
    pub turn: u16,
    pub metal: &'static Metal,
}

impl PartialEq for Shade {
    fn eq(&self, o: &Shade) -> bool {
        self.turn == o.turn && core::ptr::eq(self.metal, o.metal)
    }
}

/// The shades of what's on its way, over the color behind it.
pub struct Faded(Pairs);

impl Faded {
    pub const fn new() -> Faded {
        Faded([[[0; STEPS]; 2]; 4])
    }

    pub fn place(&mut self, metal: &Metal, over: u16, part: u32) {
        let metal = metal.pairs.as_flattened().as_flattened();
        for (to, two) in self.0.as_flattened_mut().as_flattened_mut().iter_mut().zip(metal) {
            *to = mix(over, *two as u16, part) as u32 | (mix(over, (*two >> 16) as u16, part) as u32) << 16;
        }
    }
}

/// Up to twice the screen's half, as positions are in half pixels.
const FAR: usize = 363;

/// 65536 divided by each.
static PARTS: [u32; FAR] = {
    let mut parts = [0; FAR];
    let mut i = 1;
    while i < FAR {
        parts[i] = 65536 / i as u32;
        i += 1;
    }
    parts
};

/// The angle whose tangent is each of 256, in turns.
static ANGLES: [u16; 257] = {
    let mut angles = [0; 257];
    let mut i = 0;
    while i < 257 {
        let t = i as f64 / 256.0;
        let t2 = t * t;
        let turn = t * (0.999866 + t2 * (-0.3302995 + t2 * (0.180141 + t2 * (-0.085133 + t2 * 0.0208351))));
        angles[i] = (turn * 65536.0 / core::f64::consts::TAU + 0.5) as u16;
        i += 1;
    }
    angles
};

/// The light itself starts softly, over this many turns.
const EDGE: u32 = 256;

/// It's worked out at the corners of squares this wide, and changes evenly
/// between them. Not this close to the middle, in half pixels.
const EVERY: i32 = 8;
const CLOSE: i32 = 26;
/// Corners in a row of them, in the widest tile.
const CORNERS: usize = (W / EVERY) as usize + 2;

struct Light {
    /// Where the middle is, in half pixels.
    cx: i32,
    cy: i32,
    turn: u32,
    /// How fast it gets darker towards the edge.
    fall: u32,
}

impl Light {
    /// How long ago the light was at this pixel, in turns, and how much there is:
    /// which shade, in 1/65536.
    #[inline(always)]
    fn at(&self, x: i32, y: i32) -> (u32, i32) {
        let (dx, dy) = (x * 2 + 1 - self.cx, y * 2 + 1 - self.cy);
        let (u, v) = (dx.unsigned_abs(), dy.unsigned_abs());
        let steep = v >= u;
        let (less, more) = if steep { (u, v) } else { (v, u) };
        let angle = ANGLES[((less * PARTS[(more as usize).min(FAR - 1)] >> 8) as usize).min(256)] as u32;
        // From whichever axis it's nearest to.
        let (axis, back) = match (steep, dx < 0, dy < 0) {
            (true, left, true) => (0, left),
            (true, left, false) => (2 << 14, !left),
            (false, false, up) => (1 << 14, up),
            (false, true, up) => (3 << 14, !up),
        };
        let turn = if back { 0u32.wrapping_sub(angle) } else { angle };
        let after = turn.wrapping_add(axis).wrapping_sub(self.turn) & 0xffff;
        let left = 65535 - after;
        let light = (left * left >> 16) * (65535 - ((u * u + v * v) * self.fall >> 10)) >> 16;
        (after, (if after < EDGE { light * after / EDGE } else { light } * (STEPS as u32 - 5)) as i32)
    }
}

impl Light {
    /// Whether it changes unevenly in a square, whose middle is that far from
    /// the disc's: it starts there, or it's too close.
    fn jumps(&self, upper: &[(u32, i32)], lower: &[(u32, i32)], dx: i32, dy: i32) -> bool {
        let when = upper.iter().chain(lower).map(|corner| corner.0);
        let (first, last) = when.fold((u32::MAX, 0), |(a, b), t| (a.min(t), b.max(t)));
        dx.abs().max(dy.abs()) < CLOSE || last - first > 1 << 14 || first < EDGE
    }
}

#[inline(always)]
fn step(level: i32) -> usize {
    (level >> 16) as usize & (STEPS - 1)
}

/// A row of the `plain` squares, and the levels at their corners for the next.
/// By itself, so that it all fits in registers.
///
/// # Safety
/// There have to be eight pixels at `out` for the first of them and so on.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
unsafe fn stretch(mut out: *mut u32, [even, odd]: &[[u32; STEPS]; 2], plain: &[bool], levels: &mut [i32], down: &[i32]) {
    let mut level = levels[0];
    let (now, next) = levels.split_at_mut(plain.len());
    let last = next[0];
    next[0] += down[plain.len()];
    for i in 0..plain.len() {
        let next = if i + 1 < now.len() { now[i + 1] } else { last };
        if plain[i] {
            let (a, b) = (step(level), step(level + ((next - level) >> 1)));
            unsafe {
                out.write(even[a]);
                out.add(1).write(odd[a]);
                out.add(2).write(even[b]);
                out.add(3).write(odd[b]);
            }
        }
        now[i] = level + down[i];
        level = next;
        out = out.wrapping_add(4);
    }
}

/// A square to go through pixel by pixel: whether to look at the light for each
/// of them.
#[derive(Clone, Copy)]
struct Special {
    i: u8,
    exact: bool,
}

impl Special {
    const NONE: Special = Special { i: 0, exact: false };
}

/// A disc of `r` around `at`, in 1/16 px, or all of the screen. `part` of it
/// shows, of 32, over what's there or over one color.
#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, shade: &Shade, at: (i32, i32), r: Option<i32>, over: Option<u16>, part: u32, faded: &Faded) {
    // Two pixels at a time is quicker, and tiles start on whole eights.
    let area = Rect { x0: area.x0 & !1, x1: (area.x1 + 1) & !1, ..area }.intersect(t.rect);
    let (cx, cy) = (at.0 >> 3, at.1 >> 3);
    let half = r.map_or(FAR as i32 - 3, |r| (r >> 3).clamp(1, FAR as i32 - 3));
    let disc = r.map(Disc::new);
    // A third darker at the edge.
    let light = Light { cx, cy, turn: shade.turn as u32, fall: 155 * 129_600 / (half * half) as u32 };
    let (pairs, part, over) = match over {
        Some(_) if part < 32 => (&faded.0, 32, None),
        over => (&shade.metal.pairs, part, over),
    };
    // Counted from the screen's own corner, wherever the tile starts.
    let left = area.x0 & -EVERY;
    let columns = ((area.x1 - left + EVERY - 1) / EVERY) as usize;
    let corners = |all: &mut [(u32, i32); CORNERS], y: i32| {
        for (i, corner) in all[..=columns].iter_mut().enumerate() {
            *corner = light.at(left + i as i32 * EVERY, y);
        }
    };
    let aligned = {
        let (at, stride) = t.place(left.max(area.x0), area.y0);
        t.px[at..].as_ptr().addr() & 3 == 0 && stride & 1 == 0 && (area.x0 - left) & 1 == 0
    };
    let mut top = area.y0 & -EVERY;
    let mut both = [[(0, 0); CORNERS]; 2];
    let [mut above, mut below] = both.each_mut();
    corners(above, top);
    while top < area.y1 {
        corners(below, top + EVERY);
        let rows = top.max(area.y0)..(top + EVERY).min(area.y1);
        let mut down = [0; CORNERS];
        let mut levels = [0; CORNERS];
        for i in 0..=columns {
            down[i] = (below[i].1 - above[i].1) / EVERY;
            levels[i] = above[i].1 + down[i] * (rows.start - top);
        }
        // The squares that take a closer look, and the rest.
        let (mut special, mut count) = ([Special::NONE; CORNERS], 0);
        let mut plain = [false; CORNERS];
        for (i, plain) in plain[..columns].iter_mut().enumerate() {
            let from = left + i as i32 * EVERY;
            let (dx, dy) = (from * 2 + EVERY - cx, top * 2 + EVERY - cy);
            let square = |a: i32, b: i32| a * a + b * b;
            let near = square((dx.abs() - EVERY).max(0), (dy.abs() - EVERY).max(0));
            if disc.is_some() && near > (half + 2) * (half + 2) {
                continue;
            }
            let inside = disc.is_none() || square(dx.abs() + EVERY, dy.abs() + EVERY) < (half - 2) * (half - 2);
            let exact = light.jumps(&above[i..i + 2], &below[i..i + 2], dx, dy);
            *plain = aligned && part == 32 && inside && !exact && from >= area.x0 && from + EVERY <= area.x1;
            if !*plain {
                special[count] = Special { i: i as u8, exact };
                count += 1;
            }
        }
        for y in rows {
            let row = &pairs[y as usize & 3];
            let dy = y * 2 + 1 - cy;
            // Where the disc's edge may be, on either side.
            let edge = |r: i32| {
                let across = (r * r - dy * dy).max(0).isqrt();
                ((cx - across) >> 1, (cx + across + 1) >> 1)
            };
            let (outer, inner) = if disc.is_some() { (edge(half + 2), edge(half - 2)) } else { ((0, W), (0, W)) };
            for &Special { i, exact } in &special[..count] {
                let i = i as usize;
                let from = left + i as i32 * EVERY;
                let halves = [levels[i], levels[i] + ((levels[i + 1] - levels[i]) >> 1)];
                let (x0, x1) = (from.max(area.x0).max(outer.0), (from + EVERY).min(area.x1).min(outer.1));
                if x0 >= x1 {
                    continue;
                }
                for (x, p) in (x0..).zip(t.row(y, x0, x1)) {
                    let level = if exact { light.at(x, y).1 } else { halves[(x - from) as usize >> 2 & 1] };
                    let color = (row[x as usize >> 1 & 1][step(level)] >> ((x & 1) * 16)) as u16;
                    if part == 32 && x > inner.0 && x < inner.1 {
                        *p = color;
                        continue;
                    }
                    let dx = x * 2 + 1 - cx;
                    let cover = disc.as_ref().map_or(32, |disc| disc.cover((dx * dx + dy * dy) << 6)) as u32;
                    *p = mix(over.unwrap_or(*p), color, cover * part >> 5);
                }
            }
            let cut = (area.x0 - left) as usize;
            let (at, _) = t.place(area.x0, y);
            // SAFETY: the plain ones are inside the tile, all of them, and on whole
            // words if it's `aligned`.
            unsafe {
                let out = t.px.as_mut_ptr().add(at).wrapping_sub(cut).cast::<u32>();
                stretch(out, row, &plain[..columns], &mut levels[..=columns], &down[..=columns]);
            }
        }
        core::mem::swap(&mut above, &mut below);
        top += EVERY;
    }
}
