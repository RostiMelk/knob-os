//! Petals around one point, which can be seen through a little where they lie
//! over each other.

use crate::kernels::{Line, blend_pixels, mix};
use crate::shape::glow::{blend, grain};
use crate::tile::Target;
use crate::{Rect, trig};

/// How many there can be.
pub const PETALS: usize = 13;
const PAINTS: usize = 3;

const STOPS: usize = 13;
/// One side of a petal on the way out, which the other mirrors: how far out of
/// its length, and how wide of the most, both of 255. It starts at nothing and
/// has no dents.
pub type Leaf = [[u8; 2]; STOPS];

/// Widest in the middle, with a broad tip.
pub static LONG: Leaf = [
    [26, 88], [56, 161], [88, 214], [122, 246], [156, 255], [191, 237], [224, 190], [234, 167], [241, 140], [247, 108], [252, 74], [254, 38],
    [255, 0],
];

/// Lengths are in 1/16 px.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Petal {
    /// Where it points: 0 is up, 65536 all the way round.
    pub turn: u16,
    pub long: u16,
    /// Half of it, where it's widest.
    pub wide: u16,
    /// Which of the flower's.
    pub paint: u8,
    /// 0..=32.
    pub alpha: u8,
}

/// The last petal lies on top. One without a length isn't there.
#[derive(Clone, Copy, PartialEq)]
pub struct Flower {
    pub leaf: &'static Leaf,
    pub petals: [Petal; PETALS],
    /// From where they start, halfway, and at the tip, as `0xRRGGBB`.
    pub paints: [[u32; 3]; PAINTS],
}

impl Petal {
    pub const NONE: Petal = Petal { turn: 0, long: 0, wide: 0, paint: 0, alpha: 0 };
}

impl Flower {
    pub const NONE: Flower = Flower { leaf: &LONG, petals: [Petal::NONE; PETALS], paints: [[0; 3]; PAINTS] };

    pub fn hash(&self) -> u32 {
        let petals = self.petals.iter().flat_map(|p| {
            [(p.turn as u32) << 16 | p.long as u32, (p.wide as u32) << 16 | (p.paint as u32) << 8 | p.alpha as u32]
        });
        crate::list::hash(petals.chain(self.paints.iter().flatten().copied()).chain([self.leaf.as_ptr().addr() as u32]))
    }

    /// Around a place in 1/16 px, `zoom` of 256 as large.
    pub fn bounds(&self, at: (i32, i32), zoom: i32) -> Rect {
        let all = self.petals.iter().filter(|p| p.long > 0 && p.alpha > 0).map(|p| {
            let (x, y) = trig::direction(p.turn);
            let (long, wide) = (p.long as i32 * zoom >> 8, p.wide as i32 * zoom >> 8);
            let (x, y) = (at.0 + (x * long >> 14), at.1 + (y * long >> 14));
            let r = wide + 16;
            Rect { x0: (x.min(at.0) - r) >> 4, y0: (y.min(at.1) - r) >> 4, x1: ((x.max(at.0) + r) >> 4) + 1, y1: ((y.max(at.1) + r) >> 4) + 1 }
        });
        all.reduce(|a, b| a.union(b)).unwrap_or(Rect::EMPTY)
    }
}

const LEVELS: usize = 32;
/// Of grain, for two pixels next to each other.
const PAIRS: [[i32; 2]; 4] = [[-9, 3], [9, -3], [-3, 9], [3, -9]];

/// The colors on the way out, the left pixel low.
type Ramp = [[u32; PAIRS.len()]; LEVELS + 1];

/// Both sides, where they start, and the tip.
const CORNERS: usize = STOPS * 2;
type Outline = [(i16, i16); CORNERS];

pub struct Ready {
    of: [[u32; 3]; PAINTS],
    px: [Ramp; PAINTS],
    /// Around its middle, in 1/16 px.
    outlines: [Outline; PETALS],
}

impl Ready {
    pub const fn new() -> Ready {
        Ready { of: [[0; 3]; PAINTS], px: [[[0; _]; _]; _], outlines: [[(0, 0); _]; _] }
    }

    pub fn place(&mut self, flower: &Flower, zoom: i32) {
        for (petal, outline) in flower.petals.iter().zip(&mut self.outlines) {
            let (x, y) = trig::direction(petal.turn);
            let (long, wide) = (petal.long as i32 * zoom >> 8, petal.wide as i32 * zoom >> 8);
            outline[0] = (0, 0);
            for (i, stop) in flower.leaf.iter().enumerate() {
                let (far, off) = (stop[0] as i32 * long / 255, stop[1] as i32 * wide / 255);
                let at = |off: i32| ((x * far - y * off >> 14) as i16, (y * far + x * off >> 14) as i16);
                outline[i + 1] = at(off);
                outline[(CORNERS - 1 - i).max(STOPS)] = at(-off);
            }
        }
        if self.of == flower.paints {
            return;
        }
        self.of = flower.paints;
        for (px, [start, half, tip]) in self.px.iter_mut().zip(flower.paints) {
            for (i, pairs) in px.iter_mut().enumerate() {
                let t = i as f32 * 2.0 / LEVELS as f32;
                let color = if t < 1.0 { blend(start, half, t) } else { blend(half, tip, t - 1.0) };
                let shade = |by: i32| {
                    let part = |shift: u32| (((color >> shift & 255) as i32 + by).clamp(0, 255) as u32) << shift;
                    crate::rgb(part(16) | part(8) | part(0)) as u32
                };
                *pairs = PAIRS.map(|[left, right]| shade(left) | shade(right) << 16);
            }
        }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, flower: &Flower, ready: &Ready, at: (i32, i32), zoom: i32, a: u32) {
    let mut line = Line::new();
    for (petal, outline) in flower.petals.iter().zip(&ready.outlines) {
        let long = petal.long as i32 * zoom >> 8;
        let a = petal.alpha as u32 * a >> 5;
        if long >= 40 && a > 0 {
            one(t, area, outline, (trig::direction(petal.turn), long), &ready.px[petal.paint as usize % PAINTS], at, a, &mut line);
        }
    }
}

/// Down one side of an outline, from its top.
struct Side<'a> {
    of: &'a Outline,
    i: usize,
    /// To the next corner.
    by: usize,
    from: (i32, i32),
    end: i32,
    /// To the right for each step down, Q12.
    slant: i32,
    /// In a row of pixels it goes so far either way, half a pixel included, and
    /// this much of 8192 is covered for each step in from there.
    half: i32,
    each: i32,
}

impl Side<'_> {
    #[inline(always)]
    fn new(of: &Outline, top: usize, by: usize) -> Side<'_> {
        Side { of, i: top, by, from: (0, 0), end: i32::MIN, slant: 0, half: 8, each: 512 }
    }

    /// Where it is at `y`, which only ever grows and stays within the outline.
    #[inline(always)]
    fn at(&mut self, y: i32) -> i32 {
        while y >= self.end {
            let (x0, y0) = self.of[self.i];
            self.i += self.by;
            if self.i >= CORNERS {
                self.i -= CORNERS;
            }
            let (x1, y1) = self.of[self.i];
            self.end = y1 as i32;
            if y < self.end {
                self.from = (x0 as i32, y0 as i32);
                self.slant = ((x1 as i32 - x0 as i32) << 12) / (self.end - y0 as i32);
                self.half = 8 + (self.slant.abs() >> 9).min(1 << 10);
                self.each = 4096 / self.half;
            }
        }
        self.from.0 + ((y - self.from.1) * self.slant >> 12)
    }
}

/// What's `far` out there and every `step` after, two pixels each.
///
/// # Safety
/// There has to be room for `count` of those at `out`, and that much noise.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
unsafe fn colors(mut out: *mut u32, count: usize, noise: &[u16], mut far: i32, step: i32, px: &Ramp) {
    let (mut noise, px) = (noise.as_ptr(), px.as_ptr().cast::<u32>());
    for _ in 0..count {
        // SAFETY: those are as many, and levels are `0..=LEVELS`.
        unsafe {
            // 65 times 0..8. It picks one of the pairs, and also blurs each
            // level into the next.
            let grain = *noise as i32;
            let level = ((far + (grain << 7)) >> 16).clamp(0, LEVELS as i32);
            *out = *px.add(level as usize * PAIRS.len()).add(grain as usize & 3);
            (out, noise) = (out.add(1), noise.add(1));
        }
        far += step;
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
fn one(
    t: &mut Target, area: Rect, outline: &Outline, (way, long): ((i32, i32), i32), px: &Ramp, at: (i32, i32), a: u32, line: &mut Line,
) {
    let (mut top, mut high, mut low) = (0, i32::MAX, i32::MIN);
    for (i, corner) in outline.iter().enumerate() {
        let y = corner.1 as i32;
        if y < high {
            (top, high) = (i, y);
        }
        low = low.max(y);
    }
    let y0 = area.y0.max(at.1 + high >> 4);
    let y1 = area.y1.min((at.1 + low + 15) >> 4);
    let (mut one, mut other) = (Side::new(outline, top, 1), Side::new(outline, top, CORNERS - 1));
    // How far out it is, 65536 for each level, from Q14 of 1/16 px.
    let inv = ((LEVELS as i32) << 19) / long;
    let step = ((way.0 * 16 >> 6) * inv >> 11) * 2;
    for y in y0..y1 {
        let middle = y * 16 + 8 - at.1;
        // The first and the last row aren't all there.
        let tall = (low - middle).min(8) + (middle - high).min(8);
        let a = if tall < 16 { a * tall.max(0) as u32 >> 4 } else { a };
        let middle_in = middle.clamp(high, low - 1);
        let (mut left, mut right) = (one.at(middle_in), other.at(middle_in));
        let (mut left_side, mut right_side) = (&one, &other);
        if left > right {
            (left, right) = (right, left);
            (left_side, right_side) = (right_side, left_side);
        }
        let (left, right) = (left + at.0, right + at.0);
        let (from, to) = (left - left_side.half, right + right_side.half);
        let x0 = (from + 7 >> 4).max(area.x0);
        let x1 = (to + 8 >> 4).min(area.x1);
        if x0 >= x1 {
            continue;
        }
        // Two pixels at a time, and always the same two.
        let start = x0 & !1;
        // From where the petal starts, to come out the same in every tile.
        let first = (from + 7 >> 4) & !1;
        let out = (first * 16 + 8 - at.0) * way.0 + middle * way.1;
        let far = ((out >> 6) * (inv >> 2) >> 9) + (start - first) / 2 * step;
        let noise = &grain(y)[start as usize / 2..];
        let pairs = (x1 - start + 1) as usize / 2;
        // SAFETY: the line is wider than the screen, and the noise as wide.
        unsafe { colors(line.0.as_mut_ptr().cast(), pairs, &noise[..pairs], far, step, px) };

        // All there from one of these to the other.
        let first = (left + left_side.half + 7 >> 4).clamp(x0, x1);
        let last = (right - right_side.half + 8 >> 4).clamp(first, x1);
        let row = t.row(y, x0, x1);
        let line = &line.0[(x0 - start) as usize..][..row.len()];
        let mut edge = |from: i32, to: i32| {
            for x in from..to {
                let (i, middle) = ((x - x0) as usize, x * 16 + 8);
                let sides = ((middle - left + left_side.half) * left_side.each).clamp(0, 8192)
                    + ((right + right_side.half - middle) * right_side.each).clamp(0, 8192);
                row[i] = mix(row[i], line[i], a * (sides - 8192).max(0) as u32 >> 13);
            }
        };
        edge(x0, first);
        edge(last, x1);
        let inside = (first - x0) as usize..(last - x0) as usize;
        blend_pixels(&mut row[inside.clone()], &line[inside], a);
    }
}
