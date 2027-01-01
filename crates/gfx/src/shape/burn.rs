//! Whatever has been drawn, burning away from the right.

use crate::kernels::mix;
use crate::tile::Target;
use crate::{Rect, rgb, trig};

#[derive(Clone, Copy, PartialEq)]
pub struct Burn {
    /// How far it has come, in px from the left. The edge is ragged.
    pub edge: i32,
    /// Moves the edge up and down.
    pub wave: u16,
    /// What's left after it, which is also what it burns on.
    pub ground: u16,
}

/// How wide it's singed.
const SINGED: usize = 34;

impl Burn {
    fn edge_at(&self, y: i32) -> i32 {
        let wave = |tall: i32, fast: i32| trig::sin((y * 65536 / tall + self.wave as i32 * fast) as u16);
        self.edge + (wave(30, 2) * 7 + wave(13, -3) * 4 >> 14)
    }

    /// What it turns into at every px before the edge, and how much.
    fn ramp(&self) -> [(u16, u8); SINGED] {
        const STOPS: [(i32, u32, i32); 5] = [(0, 0x8a3208, 0), (16, 0x8a3208, 28), (26, 0x1a0a04, 32), (30, 0xff7a1e, 32), (33, 0xffd27a, 32)];
        core::array::from_fn(|i| {
            let i = i as i32;
            let n = STOPS.iter().rposition(|stop| stop.0 <= i).unwrap_or(0).min(STOPS.len() - 2);
            let (from, to) = (STOPS[n], STOPS[n + 1]);
            let part = (i - from.0) * 32 / (to.0 - from.0);
            (mix(rgb(from.1), rgb(to.1), part as u32), (from.2 + (to.2 - from.2) * part / 32) as u8)
        })
    }
}

#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, burn: &Burn) {
    let green = |p: u16| (p >> 5 & 63) as i32;
    let (ramp, dark) = (burn.ramp(), green(burn.ground));
    for y in area.y0..area.y1 {
        let edge = burn.edge_at(y);
        let from = (edge - SINGED as i32).clamp(area.x0, area.x1);
        for (x, p) in (from..).zip(t.row(y, from, area.x1)) {
            *p = match ramp.get((x - edge + SINGED as i32) as usize) {
                Some((color, part)) => {
                    // Only what stands out from the ground burns.
                    let there = ((green(*p) - dark).max(0) * 32 / (63 - dark).max(1)) as u32;
                    mix(*p, mix(burn.ground, *color, there), *part as u32)
                }
                None => burn.ground,
            };
        }
    }
}
