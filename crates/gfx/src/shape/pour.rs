//! What someone poured: light from below a surface that waves, with a rim on it.

use crate::kernels::{Line, mix};
use crate::list::Cut;
use crate::shape::glow::{Light, Rows};
use crate::shape::squircle;
use crate::tile::Target;
use crate::trig;
use crate::{H, Rect, W};

/// How thick the rim is, in 1/16 px.
const RIM: i32 = 4 * 16;

/// All in 1/16 px. It goes down from there as far as the screen does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pour {
    /// Where its surface is in the middle.
    pub y: i32,
    /// How much lower that is at the right edge of the screen, and higher at the left.
    pub tilt: i32,
    pub waves: [Wave; 2],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wave {
    pub high: i32,
    /// Where it is in the middle of the screen, as an angle.
    pub at: u16,
    /// How much further it is a px on.
    pub step: i32,
}

/// One on a screen that may be smaller.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placed {
    pub pour: Pour,
    /// The middle of that screen, and half of it.
    pub x: i32,
    pub half: i32,
}

impl Placed {
    pub const NONE: Placed = Placed { pour: Pour { y: 0, tilt: 0, waves: [Wave { high: 0, at: 0, step: 0 }; 2] }, x: 0, half: 1 };

    /// `zoom` is in 1/256.
    pub fn new(pour: Pour, x: i32, y: i32, zoom: i32) -> Placed {
        let less = |v: i32| v * zoom >> 8;
        let waves = pour.waves.map(|w| Wave { high: less(w.high), step: (w.step << 8) / zoom.max(1), ..w });
        Placed { pour: Pour { y, tilt: less(pour.tilt), waves }, x, half: less(W * 8).max(1) }
    }

    pub fn hash(&self) -> u32 {
        let Pour { y, tilt, waves } = self.pour;
        let waves = waves.into_iter().flat_map(|w| [w.high, w.at as i32, w.step]);
        crate::list::hash([self.x, self.half, y, tilt].into_iter().chain(waves).map(|v| v as u32))
    }

    /// The rows all of its surface is in.
    pub fn surface(&self) -> Rect {
        let Pour { y, tilt, waves } = self.pour;
        let high = tilt.abs() + waves.iter().map(|w| w.high.abs()).sum::<i32>() + 16;
        Rect { x0: 0, y0: (y - high) >> 4, x1: W, y1: ((y + high + RIM) >> 4) + 1 }
    }

    pub fn bounds(&self) -> Rect {
        Rect { y1: H, ..self.surface() }
    }

    fn at(&self, x: i32) -> i32 {
        let off = x * 16 + 8 - self.x;
        let wave = |w: &Wave| trig::sin(w.at.wrapping_add((off * w.step >> 4) as u16)) * w.high >> 14;
        self.pour.y + self.pour.tilt * off / self.half + self.pour.waves.iter().map(wave).sum::<i32>()
    }
}

#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, pour: &Placed, rim: u16, light: Light, cut: Option<Cut>, a: u32) {
    let surface = pour.surface();
    let area = Rect { y0: area.y0.max(surface.y0), ..area };
    if area.is_empty() {
        return;
    }
    let mut tops = [0; W as usize];
    if area.y0 < surface.y1 {
        for (x, top) in (area.x0..area.x1).zip(&mut tops) {
            *top = pour.at(x);
        }
    }
    let mut rows = Rows::new(light, area);
    let mut line = Line::new();
    for y in area.y0..area.y1 {
        rows.line(y, &mut line);
        if y >= surface.y1 {
            squircle::lay(t, area, y, &line, cut, a);
            continue;
        }
        let mid = y * 16 + 8;
        let inside = |x: i32| cut.is_none_or(|c| (x * 16 + 8 - c.cx).pow(2) + (mid - c.cy).pow(2) < (c.size / 2).pow(2));
        for ((x, out), top) in (area.x0..area.x1).zip(t.row(y, area.x0, area.x1)).zip(&tops) {
            let deep = mid - top;
            let cover = ((deep + 8) * 2).clamp(0, 32) as u32;
            if cover > 0 && inside(x) {
                let color = mix(line.0[x as usize], rim, ((RIM + 8 - deep) * 2).clamp(0, 32) as u32);
                *out = mix(*out, color, cover * a >> 5);
            }
        }
    }
}
