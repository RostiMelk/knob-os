//! What it looks like outside, and it moves: a gradient, up to two layers of
//! clouds that drift at their own speed, something that shines, and what falls.
//!
//! The clouds are kept at half the screen's size, which is all they need. So
//! they take a quarter of the memory traffic of a picture, which is what
//! limits how much can move.

use core::mem::MaybeUninit;

use crate::kernels::{self, Line, mix};
use crate::tile::{Disc, Target};
use crate::trig::sin;
use crate::{BAYER, H, Rect, W, rgb};

/// How many places a row of clouds has before it starts over.
pub const AROUND: usize = 320;
/// How many are kept: the first ones again at the end, so that a screen's width
/// from any place is in one piece.
pub const ACROSS: usize = 528;
pub const DOWN: usize = H as usize / 2 + 1;

/// How thick they are in each place, 0..16 in the upper four bits, and how much
/// of that is in the light below. Fetching them is what takes the longest.
#[repr(C, align(16))]
pub struct Clouds(pub [[u8; ACROSS]; DOWN]);

/// How bright it is in each place.
#[repr(C, align(16))]
pub struct Glow(pub [[u8; PLACES]; DOWN]);

/// Red, green and blue, 0..=8160: 32 for each step of 8 bits.
pub type Color = [i16; 3];

pub const fn color(c: u32) -> Color {
    [((c >> 16 & 255) << 5) as i16, ((c >> 8 & 255) << 5) as i16, ((c & 255) << 5) as i16]
}

/// How many there are of each, near and far.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Falls {
    pub rain: u8,
    pub snow: u8,
    pub stars: u8,
    /// It flashes now and then.
    pub storm: bool,
}

pub struct Look {
    /// From top to bottom.
    pub ground: [Color; H as usize],
    /// The far ones first.
    pub clouds: [&'static Clouds; 2],
    /// How far each drifts, in 1/256 of a place per 16 ms.
    pub speeds: [i32; 2],
    /// Of the clouds, in their own shade and in the light.
    pub dark: Color,
    pub lit: Color,
    pub glow: &'static Glow,
    /// How many of its rows aren't dark.
    pub shining: usize,
    pub light: Color,
    pub falls: Falls,
    /// Px that rain goes sideways for every 256 down.
    pub slant: i32,
}

/// The same place, that is.
impl PartialEq for Look {
    fn eq(&self, o: &Look) -> bool {
        core::ptr::eq(self, o)
    }
}

impl Look {
    /// One color for all of it.
    pub fn shade(&self) -> u16 {
        let [r, g, b] = self.ground[H as usize / 2].map(|v| v as u16 >> 5);
        rgb((r as u32) << 16 | (g as u32) << 8 | b as u32)
    }
}

/// One moment of it.
#[derive(Clone, Copy, PartialEq)]
pub struct Sky {
    pub look: &'static Look,
    /// Milliseconds.
    pub t: u32,
}

/// Thickness, light and glow of a row, eight places of each at a time.
#[repr(C, align(16))]
struct Row<const N: usize>([i16; N]);

/// A screen's width, and what the kernels need on top.
const PLACES: usize = W as usize / 2 + 28;

struct Scratch {
    rows: [Row<{ PLACES * 3 }>; 2],
    /// As wide as the screen, in blocks of 16 px.
    wide: Row<{ 368 * 3 }>,
    line: Line,
}

impl Sky {
    /// How far a layer has come, in 1/256 of a place.
    fn drift(&self, layer: usize) -> usize {
        (self.t as u64 * self.look.speeds[layer] as u64 / 16 % (AROUND as u64 * 256)) as usize
    }

    /// 0..=256
    fn flash(&self) -> i32 {
        if !self.look.falls.storm {
            return 0;
        }
        const EVERY: u32 = 4600;
        let at = (self.t % EVERY) as i32 - 900 - (hash(self.t / EVERY) % 2400) as i32;
        // Twice: a short one, and one that takes a while to go.
        let since = |start: i32, long: i32| if (start..start + long).contains(&at) { 256 - (at - start) * 256 / long } else { 0 };
        since(0, 90).max(since(130, 520))
    }

}

/// From flash, unlike the rest: the loops it runs aren't, and those are most of it.
#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, sky: &Sky, (over, part): (u16, i32), a: u32) {
    let look = sky.look;
    let flash = sky.flash();
    let lifted = |c: Color, by: i32| if flash == 0 { c } else { c.map(|v| (v as i32 + ((8160 - v as i32) * by * flash >> 16)) as i16) };
    let (dark, lit) = (lifted(look.dark, 90), lifted(look.lit, 230));
    let (x0, x1) = (area.x0 as usize, area.x1 as usize);
    let places = x0 / 32 * 16..(x1 / 2 + 1).next_multiple_of(8);
    let plain = {
        let [r, g, b] = [over >> 11 << 3, (over >> 5 & 63) << 2, (over & 31) << 3];
        [r | r >> 5, g | g >> 6, b | b >> 5].map(|v| (v << 5) as i16)
    };
    let shines = (area.y0 as usize) / 2 < look.shining;
    let drift = [sky.drift(0), sky.drift(1)];
    let mut scratch = MaybeUninit::<Scratch>::uninit();
    // SAFETY: they're numbers, and all of them are written before they're read.
    // Clearing them for every tile takes half a millisecond per frame.
    let Scratch { rows, wide, line } = unsafe { &mut *scratch.as_mut_ptr() };
    let mut holds = [usize::MAX; 2];
    let mut tint = kernels::Tint::new();
    let (from, to) = (x0 / 8 * 8, x1.next_multiple_of(8));
    for y in area.y0..area.y1 {
        // Between two rows of places on every other line.
        let (v, w) = (y as usize / 2, (y as usize + 1) / 2);
        for v in [v, w] {
            if holds[v & 1] != v {
                let row = &mut rows[v & 1].0[places.start * 3..];
                if shines {
                    kernels::sky_glow(row, &look.glow.0[v][places.clone()]);
                }
                let row = &mut row[..places.len() * 3];
                for (i, clouds) in look.clouds.iter().enumerate() {
                    let clouds = &clouds.0[v][places.start + (drift[i] >> 8)..];
                    kernels::sky_clouds(row, clouds, drift[i] as i32 & 255, i == 0 && !shines);
                }
                holds[v & 1] = v;
            }
        }
        let ground = lifted(look.ground[y as usize], 60);
        let some = |v: i16| (v as i32 * part >> 5) as i16;
        let order = &BAYER[y as usize & 3];
        for c in 0..3 {
            let step = if c == 1 { 8 } else { 16 };
            let base = plain[c] + some(ground[c] - plain[c]) + step / 2;
            tint.set(c, |x| base + order[x] as i16 * step, some(dark[c] - ground[c]), some(lit[c] - dark[c]), some(look.light[c]));
        }
        let blocks = from / 16..to.div_ceil(16);
        let narrow = |v: usize| &rows[v & 1].0[blocks.start * 24..(blocks.end + 1) * 24];
        kernels::sky_widen(&mut wide.0[blocks.start * 48..blocks.end * 48], narrow(v), narrow(w), shines);
        let (wide, out) = (&wide.0[from * 3..to * 3], t.row(y, area.x0, area.x1));
        if a == 32 && (from, to) == (x0, x1) && out.as_ptr() as usize & 15 == 0 {
            kernels::sky_tint(out, wide, &tint, shines);
        } else {
            kernels::sky_tint(&mut line.0[from..to], wide, &tint, shines);
            kernels::blend_pixels(out, &line.0[x0..x1], a);
        }
    }
    let a = a * part as u32 >> 5;
    stars(t, area, sky, a);
    rain(t, area, sky, a);
    snow(t, area, sky, a);
}

/// Something else for every number, but always the same.
fn hash(n: u32) -> u32 {
    let n = (n ^ n >> 15).wrapping_mul(0x2c1b_3c6d);
    let n = (n ^ n >> 12).wrapping_mul(0x297a_2d39);
    n ^ n >> 15
}

/// A round spot, all in 1/16 px.
#[inline(never)]
fn spot(t: &mut Target, area: Rect, x: i32, y: i32, r: i32, color: u16, a: u32) {
    let (y0, y1) = (((y - r - 8) >> 4).max(area.y0), ((y + r + 8) >> 4).min(area.y1 - 1));
    let (x0, x1) = (((x - r - 8) >> 4).max(area.x0), ((x + r + 8) >> 4).min(area.x1 - 1));
    if y0 > y1 || x0 > x1 {
        return;
    }
    let disc = Disc::new(r);
    for py in y0..=y1 {
        let dy = py * 16 + 8 - y;
        for (p, px) in t.row(py, x0, x1 + 1).iter_mut().zip(x0..) {
            let dx = px * 16 + 8 - x;
            let cover = disc.cover(dx * dx + dy * dy) as u32;
            if cover > 0 {
                *p = mix(*p, color, cover * a >> 5);
            }
        }
    }
}

const WHITE: u16 = 0xffff;

#[inline(never)]
fn stars(t: &mut Target, area: Rect, sky: &Sky, a: u32) {
    let count = sky.look.falls.stars as u32;
    let drift = [sky.drift(0), sky.drift(1)];
    for i in 0..count {
        let h = hash(i + 1000);
        let (x, y) = ((h & 0xffff) as i32 * W >> 16, (h >> 16) as i32 * H >> 16);
        if y + 2 < area.y0 || y - 2 >= area.y1 || x + 2 < area.x0 || x - 2 >= area.x1 {
            continue;
        }
        let h = hash(h);
        // Few are bright, and each twinkles in its own time.
        let bright = 7 + ((h & 255) * (h & 255) >> 11) as i32;
        let twinkle = sin((sky.t * (12 + (h >> 8 & 31)) + (h >> 16)) as u16) >> 7;
        let mut left = bright * (200 + twinkle * 56 / 128) >> 8;
        for (i, clouds) in sky.look.clouds.iter().enumerate() {
            left = left * (255 - (clouds.0[y as usize / 2][x as usize / 2 + (drift[i] >> 8)] & 0xf0) as i32) >> 8;
        }
        if left > 0 {
            spot(t, area, x * 16 + 8, y * 16 + 8, 9 + bright / 3, WHITE, left as u32 * a >> 5);
        }
    }
}

#[inline(never)]
fn snow(t: &mut Target, area: Rect, sky: &Sky, a: u32) {
    for i in 0..sky.look.falls.snow as u32 {
        let h = hash(i + 2000);
        // 0 is far away, 255 right in front.
        let near = (h >> 24) as i32;
        const FALL: i32 = (H + 24) * 16;
        let down = (h & 0xffff) as i32 + (sky.t as i64 * (36 + near as i64 / 4) >> 6) as i32;
        let y = down % FALL - 12 * 16;
        if y >> 4 < area.y0 - 4 || y >> 4 > area.y1 + 4 {
            continue;
        }
        // Somewhere else each time around.
        let h = hash(h + (down / FALL) as u32);
        let sway = sin((sky.t * (6 + (h >> 16 & 7)) + (h >> 20)) as u16) * (40 + near / 2) >> 14;
        let x = ((h & 0xffff) as i32 * (W + 120) >> 12) - 60 * 16 + sway + (y * sky.look.slant >> 9);
        spot(t, area, x, y, 14 + near / 9, WHITE, (12 + near as u32 / 16) * a >> 5);
    }
}

#[inline(never)]
fn rain(t: &mut Target, area: Rect, sky: &Sky, a: u32) {
    for i in 0..sky.look.falls.rain as u32 {
        let h = hash(i + 3000);
        let near = (h >> 24) as i32;
        let long = 10 + near / 16;
        const FALL: i32 = H + 40;
        let down = (h & 0xfff) as i32 + (sky.t as i64 * (440 + near as i64 * 2) >> 10) as i32;
        let y = down % FALL - 30;
        let (y0, y1) = (y.max(area.y0), (y + long).min(area.y1));
        if y0 >= y1 {
            continue;
        }
        let h = hash(h + (down / FALL) as u32);
        let from = ((h & 0xffff) as i32 * (W + 160) >> 8) - 80 * 256;
        let most = (7 + near / 18) as u32 * a >> 5;
        for py in y0..y1 {
            let x = from + py * sky.look.slant;
            // It fades in towards its lower end.
            let light = most * (py - y + 2) as u32 * 2 / long as u32;
            let part = (x & 255) as u32;
            for (x, share) in [(x >> 8, 256 - part), ((x >> 8) + 1, part)] {
                if x >= area.x0 && x < area.x1 {
                    let p = &mut t.row(py, x, x + 1)[0];
                    *p = mix(*p, WHITE, light.min(32) * share >> 8);
                }
            }
        }
    }
}
