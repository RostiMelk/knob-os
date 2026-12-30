//! A few hundred dots that turn as a ball, for when there's nothing to do but
//! wait.

use crate::Rect;
use crate::kernels::mix;
use crate::tile::{Disc, Target};
use crate::trig::{cos, isqrt, sin};

#[derive(Clone, Copy, PartialEq)]
pub struct Swarm {
    /// The middle and how far it reaches, in px.
    pub x: i32,
    pub y: i32,
    pub r: i32,
    /// Milliseconds, for turning it.
    pub t: u32,
}

impl Swarm {
    pub fn bounds(&self) -> Rect {
        let reach = self.r + 3;
        Rect::sized(self.x - reach, self.y - reach, reach * 2, reach * 2)
    }
}

const COUNT: usize = 380;

/// How wide the ball is at each dot's height, Q14.
static WIDTHS: [i16; COUNT] = {
    let mut t = [0; COUNT];
    let mut i = 0;
    while i < COUNT {
        let z = height(i as i32);
        t[i] = isqrt(((1 << 28) - z * z) as u32) as i16;
        i += 1;
    }
    t
};

/// Q14, 1 at the top.
const fn height(i: i32) -> i32 {
    (1 << 14) - ((2 * i + 1) << 14) / COUNT as i32
}

/// In 1/16 px on the screen. `r` is its radius, `light` of 32.
#[derive(Clone, Copy)]
struct Dot {
    x: i16,
    y: i16,
    r: u8,
    light: u8,
}

/// Where they are this frame, worked out once for all its tiles.
pub struct Dots([Dot; COUNT]);

impl Dots {
    pub const fn new() -> Dots {
        Dots([Dot { x: 0, y: 0, r: 0, light: 0 }; COUNT])
    }

    pub fn place(&mut self, s: &Swarm) {
        // Leaning a little, like a globe.
        const LEAN: u16 = 4200;
        let (lean_y, lean_x) = (sin(LEAN), cos(LEAN));
        for (i, dot) in self.0.iter_mut().enumerate() {
            // The golden angle, which spreads them evenly.
            let turn = (i as u32).wrapping_mul(40_503).wrapping_add(s.t.wrapping_mul(9)) as u16;
            let w = WIDTHS[i] as i32;
            let near = w * cos(turn) >> 14;
            let x = (w * sin(turn) >> 14) * s.r >> 10;
            let y = -height(i as i32) * s.r >> 10;
            *dot = Dot {
                x: (s.x * 16 + ((x * lean_x - y * lean_y) >> 14)) as i16,
                y: (s.y * 16 + ((x * lean_y + y * lean_x) >> 14)) as i16,
                r: (19 + (near * 9 >> 14)) as u8,
                light: (17 + (near * 15 >> 14)) as u8,
            };
        }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, dots: &Dots, color: u16, alpha: u32) {
    for d in &dots.0 {
        let (x, y, r) = (d.x as i32, d.y as i32, d.r as i32);
        let (y0, y1) = (((y - r) >> 4).max(area.y0), ((y + r) >> 4).min(area.y1 - 1));
        let (x0, x1) = (((x - r) >> 4).max(area.x0), ((x + r) >> 4).min(area.x1 - 1));
        if y0 > y1 || x0 > x1 {
            continue;
        }
        let disc = Disc::new(r);
        for py in y0..=y1 {
            let dy = py * 16 + 8 - y;
            for (p, px) in t.row(py, x0, x1 + 1).iter_mut().zip(x0..) {
                let dx = px * 16 + 8 - x;
                let cover = disc.cover(dx * dx + dy * dy) as u32;
                if cover > 0 {
                    *p = mix(*p, color, cover * d.light as u32 * alpha >> 10);
                }
            }
        }
    }
}
