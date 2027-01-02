//! A cup of coffee from above. Every other pixel knows how likely foam is there, how
//! far out the milk has to be to reach it, and how the light falls on it. None
//! of that ever changes: what does is how light each of those is, so foam grows
//! and milk spreads without anything being drawn anew. What's between two of
//! them is halfway: reading twice as many takes a knob longer than all the rest.

use crate::list::Cut;
use crate::kernels::Line;
use crate::shape::squircle;
use crate::tile::Target;
use crate::trig::{cos, root, sin, turn};
use crate::{H, Rect, W, rgb};

/// From its low bits up: 5 for the foam, 7 for the milk and 4 for the light.
pub type Map = [[u16; ROW]; H as usize];
/// The last is there so that every pixel has one after it.
const ROW: usize = W as usize / 2 + 1;

/// How each pours its milk: in rings as a rake leaves them, and in petals.
pub type Maps = [Map; 2];
pub const RINGS: usize = 0;
pub const PETALS: usize = 1;

/// Where the milk comes from, below someone's picture, and how large the cup is
/// inside.
pub const SPOUT: (i32, i32) = (W / 2, 146);
const INSIDE: f32 = 168.0;
/// Its edge is that soft to either side.
const SOFT: f32 = 1.25;
/// How far out there are dots on it.
const MARKS: f32 = 174.0;
/// Around here it stays as black as it can, for words.
const WORDS: f32 = 262.0;

/// From where there's the least foam to where there's the most.
pub const FOAM: usize = 30;
/// So many steps of 1 px, the first this far from the spout. Nothing gets to
/// the last.
pub const MILK: usize = 112;
pub const NEAREST: i32 = 54;

/// The cup itself, and its edge with more or less of it.
const WALL: u16 = 31;
const EDGE: u16 = 30;
/// What no milk is, so that some can be darker.
const NO_MILK: f32 = 16.0;
/// The lightest that coffee gets with any light on it. The rest is the cup's.
const LIGHTEST: f32 = 224.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Cup {
    map: &'static Map,
    /// How light each kind of foam is, and then how much milk adds.
    light: [u8; FOAMS + 128],
}
const FOAMS: usize = 32;

/// From black coffee through foam to milk, and then the cup from its shady side
/// to the other.
static COLORS: [u16; 256] = {
    const COFFEE: [(i32, u32); 7] = [(0, 0x120702), (20, 0x1a0a04), (52, 0x3e1d0d), (104, 0x8a4d26), (140, 0xc6824a), (172, 0xeeca98), (212, 0xfff4e2)];
    const CUP: [(i32, u32); 4] = [(239, 0xfff4e2), (240, 0xdcc5a8), (247, 0xf3e4cf), (255, 0xfffaf2)];
    let mut colors = [0; 256];
    let mut i = 0;
    while i < 256 {
        colors[i] = if i < 240 { ramp(&COFFEE, i as i32) } else { ramp(&CUP, i as i32) };
        i += 1;
    }
    colors
};

const fn ramp(stops: &[(i32, u32)], at: i32) -> u16 {
    let mut i = 1;
    while i < stops.len() && stops[i].0 < at {
        i += 1;
    }
    if i == stops.len() {
        return rgb(stops[i - 1].1);
    }
    let ((a, from), (b, to)) = (stops[i - 1], stops[i]);
    let (mut c, mut shift) = (0, 0);
    while shift < 24 {
        let (x, y) = ((from >> shift & 255) as i32, (to >> shift & 255) as i32);
        c |= ((x + (y - x) * (at - a) / (b - a)) as u32) << shift;
        shift += 8;
    }
    rgb(c)
}

impl Cup {
    /// How light the foam is from 0 to 1, where it's the least and the most
    /// likely, and how much lighter milk makes what's so many px from the spout.
    /// Coffee is about 0.1, foam 0.45, and milk another 0.4.
    pub fn new(map: &'static Map, foam: impl Fn(f32) -> f32, milk: impl Fn(f32) -> f32) -> Cup {
        let mut light = [NO_MILK as u8; FOAMS + 128];
        let (foams, milks) = light.split_at_mut(FOAMS);
        for (i, to) in foams[..FOAM].iter_mut().enumerate() {
            *to = (foam(i as f32 / (FOAM - 1) as f32) * LIGHTEST - NO_MILK).clamp(0.0, 122.0) as u8;
        }
        for (i, to) in milks[..MILK - 1].iter_mut().enumerate() {
            *to = (milk((i as i32 + NEAREST) as f32) * LIGHTEST + NO_MILK).clamp(0.0, LIGHTEST - 122.0) as u8;
        }
        (foams[EDGE as usize], foams[WALL as usize]) = (0, 240 - NO_MILK as u8);
        for (i, to) in milks[MILK..].iter_mut().enumerate() {
            *to = 20 + i as u8 * 12;
        }
        Cup { map, light }
    }

    pub(crate) fn hash(&self) -> u32 {
        let words = self.light.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b));
        crate::list::hash(words.chain([(&raw const *self.map).addr() as u32]))
    }
}

#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, cup: &Cup, cut: Option<Cut>, a: u32) {
    let mut line = Line::new();
    for y in area.y0..area.y1 {
        match cut {
            None if a == 32 => whole(t.row(y, area.x0, area.x1), cup, y, area.x0),
            None => {
                whole(&mut line.0[area.x0 as usize..area.x1 as usize], cup, y, area.x0);
                squircle::lay(t, area, y, &line, None, a);
            }
            Some(cut) => {
                // It's smaller for as long as it moves, when every other row will
                // do.
                if y & 1 == 0 || y == area.y0 {
                    smaller(&mut line, cup, y & !1, area, cut);
                }
                squircle::lay(t, area, y, &line, Some(cut), a);
            }
        }
    }
}

/// From an even pixel to another one.
#[inline(always)]
fn whole(out: &mut [u16], cup: &Cup, y: i32, x0: i32) {
    let pairs = out.len() / 2;
    let from = &cup.map[y as usize][x0 as usize / 2..][..pairs + 1];
    // SAFETY: there's one more than there are pairs. Any `px` is within the
    // other tables, and `Cup::new` keeps each part so low that the sum is less
    // than 256 wherever `paint` can have put them together.
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_cup(out.as_mut_ptr(), from.as_ptr(), pairs, &cup.light, &COLORS)
    };
    #[cfg(not(target_arch = "xtensa"))]
    each(out, cup, |i| from[i]);
}

/// What's in row `y` of a smaller screen, between the sides of `area`.
#[inline(always)]
fn smaller(line: &mut Line, cup: &Cup, y: i32, area: Rect, cut: Cut) {
    // A pixel of the screen is so much of the map, in 1/65536 px.
    let step = (W << 20) / cut.size.max(16) & !15;
    let of = |p: i32, middle: i32| (p * 16 + 8 - middle) * (step >> 4) + (W << 15);
    let from = &cup.map[(of(y, cut.cy) >> 16).clamp(0, H - 1) as usize];
    // Nothing is to the left or right of it but its wall.
    let (left, right) = (area.x0 & !1, area.x1 + 1 & !1);
    let past = (-of(left, cut.cx)).max(0);
    let x0 = left + ((past + step - 1) / step + 1 & !1);
    let at = of(x0, cut.cx);
    let pairs = (((W << 16) - at).max(0) / (step * 2)).min((right - x0) / 2).max(0) as usize;
    let inside = (x0.min(right) as usize, x0.min(right) as usize + pairs * 2);
    line.0[left as usize..inside.0].fill(COLORS[247]);
    line.0[inside.1..right as usize].fill(COLORS[247]);
    if pairs == 0 {
        return;
    }
    let out = &mut line.0[inside.0..inside.1];
    // SAFETY: as above, and the one after the last pair is at `W` at most, which
    // is the last there is.
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_cup_smaller(out.as_mut_ptr(), from.as_ptr(), pairs, &cup.light, &COLORS, at, step * 2)
    };
    #[cfg(not(target_arch = "xtensa"))]
    each(out, cup, |i| from[(at + step * 2 * i as i32) as usize >> 17]);
}

/// `from` has one more than there are pairs of pixels.
#[cfg(not(target_arch = "xtensa"))]
fn each(out: &mut [u16], cup: &Cup, from: impl Fn(usize) -> u16) {
    let light = |i: usize| {
        let px = from(i) as usize;
        cup.light[px & 31] as usize + cup.light[FOAMS + (px >> 5 & 127)] as usize + (px >> 12)
    };
    for (i, out) in out.chunks_exact_mut(2).enumerate() {
        (out[0], out[1]) = (COLORS[light(i)], COLORS[(light(i) + light(i + 1)) >> 1]);
    }
}

#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    fn knob_cup(out: *mut u16, from: *const u16, pairs: usize, light: &[u8; FOAMS + 128], colors: &[u16; 256]);
    /// `at` is where the first pair is, and `step` how far it is to the next.
    fn knob_cup_smaller(out: *mut u16, from: *const u16, pairs: usize, light: &[u8; FOAMS + 128], colors: &[u16; 256], at: i32, step: i32);
}

// `a8` is from the map, `a9` how light that is, and `a12` the same of the one
// before it.
#[cfg(target_arch = "xtensa")]
core::arch::global_asm!(
    r#"
    .macro light
    extui a9, a8, 0, 5
    extui a10, a8, 5, 7
    add.n a9, a5, a9
    add.n a10, a5, a10
    l8ui a9, a9, 0
    l8ui a10, a10, 32
    extui a11, a8, 12, 4
    add.n a9, a9, a11
    add.n a9, a9, a10
    .endm

    .macro pair
    addx2 a13, a12, a6
    light
    l16ui a13, a13, 0
    add.n a12, a12, a9
    srli a12, a12, 1
    addx2 a12, a12, a6
    l16ui a14, a12, 0
    s16i a13, a2, 0
    mov.n a12, a9
    s16i a14, a2, 2
    addi.n a2, a2, 4
    .endm

    .section .text.knob_cup, "ax"
    .align 4
    .global knob_cup
    .type knob_cup, @function
knob_cup:
    entry a1, 16
    l16ui a8, a3, 0
    light
    mov.n a12, a9
    loopnez a4, 1f
    l16ui a8, a3, 2
    pair
    addi.n a3, a3, 2
1:  retw.n
    .size knob_cup, . - knob_cup

    .align 4
    .global knob_cup_smaller
    .type knob_cup_smaller, @function
knob_cup_smaller:
    entry a1, 16
    l32i.n a15, a1, 16
    extui a8, a7, 17, 9
    addx2 a8, a8, a3
    l16ui a8, a8, 0
    light
    mov.n a12, a9
    loopnez a4, 1f
    add.n a7, a7, a15
    extui a8, a7, 17, 9
    addx2 a8, a8, a3
    l16ui a8, a8, 0
    pair
1:  retw.n
    .size knob_cup_smaller, . - knob_cup_smaller
"#
);

/// From 0 to 1, different for every place but always the same there.
fn chance(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    let h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    (h >> 12 & 0xffff) as f32 / 65535.0
}

/// Soft bumps about 1 apart.
fn bumps(x: f32, y: f32) -> f32 {
    let (i, j) = (floor(x), floor(y));
    let soft = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (soft(x - i as f32), soft(y - j as f32));
    let at = |i: i32, j: i32| chance(i, j);
    let across = |j: i32| at(i, j) + (at(i + 1, j) - at(i, j)) * u;
    across(j) + (across(j + 1) - across(j)) * v
}

/// Such bumps with smaller ones on them.
fn clouds(x: f32, y: f32) -> f32 {
    bumps(x, y) * 0.5 + bumps(x * 2.1 + 7.0, y * 2.1) * 0.27 + bumps(x * 4.3, y * 4.3 + 3.0) * 0.15 + bumps(x * 8.7, y * 8.7) * 0.08
}

fn floor(v: f32) -> i32 {
    v as i32 - (v < v as i32 as f32) as i32
}

/// From 0 at `a` to 1 at `b`.
pub fn ease(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn long(x: f32, y: f32) -> f32 {
    root(((x * x + y * y) * 4096.0) as u32) as f32 / 64.0
}

/// What changes so little that every other row will do.
#[derive(Clone, Copy)]
struct Soft {
    foam: f32,
    /// How high it stands there.
    high: f32,
    /// What bends the milk.
    bend: f32,
    /// How much of the words' place that is.
    words: f32,
}

impl Soft {
    fn at(x: i32, y: i32) -> Soft {
        let (x, y) = ((x - W / 2) as f32, (y - H / 2) as f32);
        let r = long(x, y);
        // Someone stirred it: further out is further round.
        let more = r * 0.021 + clouds(x * 0.02 + 3.0, y * 0.02) * 1.5;
        let more = (more * (65536.0 / core::f32::consts::TAU)) as i32 as u16;
        let (s, c) = (sin(more) as f32 / 16384.0, cos(more) as f32 / 16384.0);
        let foam = clouds((x * c - y * s) * 0.021 + 4.0, (x * s + y * c) * 0.021 + 9.0) + (r - 118.0) / 420.0;
        let (wide, high) = (x / 118.0, (y + (H / 2) as f32 - WORDS) / 38.0);
        let far = (wide * wide + high * high) * (wide * wide + high * high);
        Soft {
            foam,
            high: ease(0.44, 0.78, foam) * 0.5 + clouds(x * 0.11 + 20.0, y * 0.11 + 20.0) * 0.5,
            bend: clouds(x * 0.03 + 50.0, y * 0.03 + 50.0) - 0.45,
            words: 1.0 / (1.0 + far + far * far * 0.5),
        }
    }

    fn between(self, to: Soft) -> Soft {
        let half = |a: f32, b: f32| (a + b) * 0.5;
        Soft { foam: half(self.foam, to.foam), high: half(self.high, to.high), bend: half(self.bend, to.bend), words: half(self.words, to.words) }
    }
}

/// Two rows of both, of which `y` is the first. All of them take a while.
#[inline(never)]
pub fn paint(maps: &mut Maps, y: i32) {
    // One more, for the light comes from the upper left.
    let soft = |y: i32| -> [Soft; ROW + 1] { core::array::from_fn(|i| Soft::at(i as i32 * 2, y)) };
    let (above, below) = (soft(y), soft(y + 2));
    for i in 0..ROW {
        let (top, bottom) = (above[i], below[i]);
        let slope = above[i + 1].high + bottom.high - 2.0 * top.high;
        for (y, soft) in [(y, top), (y + 1, top.between(bottom))] {
            let px = pixel(i as i32 * 2, y, &soft, slope);
            for (map, px) in maps.iter_mut().zip(px) {
                map[y as usize][i] = px;
            }
        }
    }
}

/// The same place in both.
fn pixel(x: i32, y: i32, soft: &Soft, slope: f32) -> [u16; 2] {
    let (dx, dy) = ((x - W / 2) as f32 + 0.5, (y - H / 2) as f32 + 0.5);
    let past = long(dx, dy) - INSIDE;
    let [grain, other] = [chance(x + 400, y), chance(x, y + 400)];
    let down = y as f32 / H as f32;
    if past > SOFT {
        // Dots all the way round, as the hours of a clock.
        let hour = (turn(dx * (1.0 / 32.0), dy * (1.0 / 32.0)) as i32 * 12 + 32768) >> 16;
        let way = (hour * 65536 / 12) as u16;
        let (x, y) = (sin(way) as f32 * (MARKS / 16384.0), cos(way) as f32 * (-MARKS / 16384.0));
        let inside = if hour % 3 == 0 { 3.5 } else { 2.0 } - long(dx - x, dy - y);
        if inside > -0.5 {
            return [EDGE | (MILK as u16 + 4 + (((0.5 - inside).max(0.0) * 7.0) as u16)) << 5; 2];
        }
        let light = (down * 15.0 + grain) as u16;
        return [WALL | (MILK as u16 - 1) << 5 | light.min(15) << 12; 2];
    }
    if past > -SOFT {
        // Halfway from the last of these to the cup is hardly lighter than it.
        return [EDGE | (MILK as u16 + ((past / SOFT + 1.0) * 4.99) as u16) << 5; 2];
    }
    // It's in the shade of the cup, which is wider at the top.
    let shade = ease(0.0, 1.0, 1.0 + past / (13.0 - 9.0 * down));
    let foam = soft.foam - soft.words * 0.62 - shade * 0.55;
    let foam = (((foam - 0.1) / 0.9 * (FOAM - 1) as f32 + grain) as i32).clamp(0, FOAM as i32 - 1) as u16;
    let light = (7.5 - slope * 13.0 + (other - 0.5) * 5.0).clamp(0.0, 15.0) as u16;

    let (dx, dy) = ((x - SPOUT.0) as f32 + 0.5, (y - SPOUT.1) as f32 + 0.5);
    let far = long(dx, dy);
    let way = turn(dx * (1.0 / 32.0), dy * (1.0 / 32.0));
    let muted = (soft.words + soft.bend * 0.9 - 0.42) * 14.0 + other > 1.0 || past > -2.5;
    let rings = far + sin((way as u32 * 5).wrapping_add((far * 200.0) as u32) as u16) as f32 * (2.6 / 16384.0) + soft.bend * 3.0;
    // Seven petals, one of them up, with a fold between each and the next.
    let petal = sin((way as u32 * 7 / 2).wrapping_add(16384) as u16).unsigned_abs();
    let petals = far - root(petal << 14) as f32 * (16.0 / 16384.0) + soft.bend * 6.0;
    [rings, petals].map(|far| {
        let step = (far - NEAREST as f32 + grain * 0.45) as i32;
        let step = if muted { MILK as i32 - 1 } else { step.clamp(0, MILK as i32 - 1) };
        foam | (step as u16) << 5 | light << 12
    })
}
