//! A short line with round ends whose middle can be drawn up or down.

use crate::Rect;
use crate::kernels::mix;
use crate::tile::Target;

/// All in 1/16 px.
#[derive(Clone, Copy, PartialEq)]
pub struct Bow {
    /// Halfway between its ends.
    pub at: (i32, i32),
    /// From there to either end.
    pub half: i32,
    /// How far above that its middle is.
    pub rise: i32,
    pub width: i32,
}

impl Bow {
    pub fn bounds(&self) -> Rect {
        let (x, y, r) = (self.at.0, self.at.1, self.width / 2 + 16);
        let (top, bottom) = (y - self.rise.max(0) - r, y - self.rise.min(0) + r);
        Rect { x0: x - self.half - r >> 4, y0: top >> 4, x1: (x + self.half + r >> 4) + 1, y1: (bottom >> 4) + 1 }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, bow: &Bow, color: u16, a: u32) {
    let half = bow.half.max(1) as f32;
    let (rise, r) = (bow.rise as f32, bow.width as f32 * 0.5);
    let (steep, sharp) = (1.0 / half, 1.0 / r);
    let (_, stride) = t.place(area.x0, area.y0);
    for x in area.x0..area.x1 {
        let dx = (x * 16 + 8 - bow.at.0) as f32;
        let on = dx.clamp(-half, half);
        let part = on * steep;
        let middle = bow.at.1 as f32 - rise * (1.0 - part * part);
        // Past an end it's as far as that is, and above and below it's less far
        // the steeper it goes there.
        let past = (dx - on) * (dx - on);
        let slope = if past > 0.0 { 0.0 } else { 2.0 * rise * part * steep };
        // As good as 1 / (1 + slope^2) for as steep as it gets.
        let flat = 1.0 - slope * slope * (1.0 - 0.6 * slope.abs().min(1.0));
        // As `Disc` has it.
        let most = (r * r - past) * sharp + 16.0;
        let less = sharp * flat;
        let tall = (r + 24.0 + 0.5 * r * slope.abs()) as i32;
        let (y0, y1) = ((middle as i32 - tall >> 4).max(area.y0), ((middle as i32 + tall >> 4) + 1).min(area.y1));
        if y0 >= y1 || most <= 0.0 {
            continue;
        }
        let mut at = t.place(x, y0).0;
        let mut dy = (y0 * 16 + 8) as f32 - middle;
        for _ in y0..y1 {
            let cover = (most - dy * dy * less) as i32;
            if cover > 0 {
                let p = &mut t.px[at];
                *p = mix(*p, color, cover.min(32) as u32 * a >> 5);
            }
            at += stride;
            dy += 16.0;
        }
    }
}
