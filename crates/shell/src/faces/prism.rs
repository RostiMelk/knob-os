//! Light bent around something dark, slowly going through its colors. Turning
//! the knob sends them along.

use gfx::{Glow, List, W, glow};

use super::{Face, MID, beside};
use crate::anim::{Step, sine};
use crate::services::Services;
use crate::{WHITE, stage};

/// What it goes through, and then from the start again.
const COLORS: [u32; 8] = [0x0a1a4d, 0x1f6bff, 0x67d6ff, 0xf4ffe9, 0xffd27a, 0xff7a45, 0xa3355f, 0x2a1450];

/// How far along the colors are, and how many times through them it goes in a
/// second.
pub struct Drift {
    at: f32,
    speed: f32,
    /// Since it last moved, in ms.
    ms: u32,
}

const CALM: f32 = 0.05;
/// As slow as it is, half of the screen's frames will do.
const EVERY: u32 = 33;

impl Drift {
    pub const fn new() -> Drift {
        Drift { at: 0.0, speed: CALM, ms: 0 }
    }

    pub fn push(&mut self, by: i32) {
        self.speed = (self.speed + by as f32 * 0.5).clamp(-1.5, 1.5);
    }

    /// Returns whether it's on its way back to how slow it usually is.
    pub fn step(&mut self, by: Step) -> bool {
        if by.calm {
            self.speed = CALM;
            return false;
        }
        self.ms += by.ms;
        let fast = (self.speed - CALM).abs() > 0.02;
        if self.ms >= EVERY || fast {
            let ms = self.ms.min(100) as f32;
            self.at += self.speed * ms / 1000.0;
            self.at -= self.at as i32 as f32;
            self.speed += (CALM - self.speed) * ms / (ms + 480.0);
            self.ms = 0;
        }
        fast
    }
}

pub fn draw(l: &mut List, s: &Services, f: &Face) {
    // Where the dark is, and how large. Past its edge the light is thin below
    // and wide above.
    const LOW: i32 = 66;
    const DARK: i32 = 98;
    const R: i32 = W / 2 + 1;
    let way = glow::Way::Between { x: 0, y: (LOW * 256 / R) as i16, r: (DARK * 256 / R) as i16 };
    let strong = if f.c.dark { 0.38 } else { 0.95 };
    let colors = core::array::from_fn(|i| {
        let out = i as f32 / (glow::COLORS - 1) as f32;
        let at = (out * 0.95 - f.hours.drift.at + 2.0) * COLORS.len() as f32;
        let (i, part) = (at as usize, at - at as i32 as f32);
        let color = glow::blend(COLORS[i % COLORS.len()], COLORS[(i + 1) % COLORS.len()], part);
        let lit = sine(((out - 0.1) / 0.9).max(0.0) * core::f32::consts::PI);
        glow::blend(0, color, lit * strong)
    });
    (f.at)(l, MID);
    l.glow(Glow { x: MID, y: MID, r: R, way, colors }, 32);

    let ink = if f.c.dark { 20 } else { 32 };
    (f.at)(l, MID + 20);
    stage::hours(l, MID + 20, (f.time / 60_000) as u16, [ink; 2], &f.hours.roll);
    let seen = l.alpha;
    beside(l, s, MID + 74, WHITE, &|l: &mut List, y: i32| {
        (f.at)(l, y);
        l.alpha = (l.alpha as u32 * ink * 3 / 128) as u8;
    });
    l.alpha = seen;
}
