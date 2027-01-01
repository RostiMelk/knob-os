//! Four fat numerals, close together. They're blue as far down as they go, and
//! the hand of the seconds lights up what it passes.

use gfx::{Glow, H, List, W, glow};

use super::{Face, MID, hand, turned};
use crate::BLACK;
use crate::assets::{BUBBLE, BUBBLES};

/// From the top to the bottom, and then to where the hand is.
const COLORS: [(f32, u32); 5] = [(0.0, 0x0a5cff), (0.3, 0x2f86ff), (0.56, 0xa4d6ff), (0.72, 0x7fe3ff), (1.0, 0xdcfcff)];
/// Where the bottom is in those.
const DOWN: f32 = 0.56;

pub fn draw(l: &mut List, f: &Face) {
    let dim = |c: u32| if f.c.dark { glow::blend(c, 0, 0.6) } else { c };
    let colors = core::array::from_fn(|i| {
        let t = i as f32 / (glow::COLORS - 1) as f32;
        let to = COLORS.iter().position(|c| c.0 >= t).unwrap_or(COLORS.len() - 1).max(1);
        let ((a, from), (b, to)) = (COLORS[to - 1], COLORS[to]);
        dim(glow::blend(from, to, (t - a) / (b - a)))
    });
    // All four are drawn again when it moves, which nobody sees more often.
    let second = ((f.time / 100 * 100 % 60_000) as f32 / 60_000.0 * 65536.0) as u32 as u16;
    let light = Glow { x: MID, y: H / 2, r: W / 2, way: glow::Way::Hand { turn: second, down: (DOWN * 256.0) as u8 }, colors };
    (f.at)(l, MID);
    let lean = |i: usize| {
        let off = (f.hours.nudges[i * 3].off * 0.8) as i32;
        [(off, 0), (0, off), (-off, 0), (0, -off)][i]
    };
    l.lit_text(
        &light,
        BUBBLE,
        BUBBLES.iter().enumerate().map(|(i, &(text, x, y))| {
            let (dx, dy) = lean(i);
            (x + dx, y + dy, text)
        }),
        32,
    );

    let both = [(turned(f.time, 12 * 3_600_000), 92), (turned(f.time, 3_600_000), 146)];
    // No numeral comes closer to the middle.
    for (turn, long) in both {
        hand(l, turn, 24, long + 3, 20 * 16, 0, BLACK, 32);
    }
    for (turn, long) in both {
        hand(l, turn, -6, long, 13 * 16, 0, f.c.hand, 32);
    }
    hand(l, f.second, -28, 164, 42, 0, f.c.accent, 32);
    l.disc(MID * 16, MID * 16, 18 * 16, f.c.hand, 32);
    l.disc(MID * 16, MID * 16, 8 * 16, BLACK, 32);
}
