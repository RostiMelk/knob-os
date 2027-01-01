//! A flower for every hour. One of its petals opens every ten minutes, and it
//! folds when the hour is over.

use gfx::flower::{Flower, Leaf, PETALS, Petal};
use gfx::{Glow, List, W, glow, mix, wide};

use super::{Face, MID, hand, turned};
use crate::{BLACK, WHITE};

/// How many petals it has.
pub const ALL: usize = 6;

/// Narrow where it starts, and widest two thirds out.
static LEAF: Leaf = [
    [33, 75], [66, 145], [100, 202], [133, 241], [166, 255], [186, 249], [204, 233], [219, 208], [232, 175], [242, 137], [249, 94], [254, 48],
    [255, 0],
];

/// Behind it at the top and at the bottom, and where a petal has yet to open.
pub const COLORS: [[u32; 3]; 5] = [
    [0xff9fc2, 0xff4f8c, 0xe0266a], [0xffc34a, 0xff8a14, 0xdd5c00], [0x8fe07a, 0x34b25a, 0x12823c], [0x62d0ff, 0x1f8ff2, 0x0762c4],
    [0xc3a0ff, 0x8a58f4, 0x5f2fd0],
];

/// Whether petal `i` is open. The last one waits for the last minute, for there
/// to be a whole flower before it folds.
pub fn opens(i: usize, time: u32) -> bool {
    let since = [10, 20, 30, 40, 50, 59][i];
    time / 60_000 % 60 >= since
}

pub fn draw(l: &mut List, f: &Face) {
    let (top, bottom, deep) = (wide(f.c.hand), wide(f.c.accent), wide(f.c.ink));
    (f.at)(l, MID);
    // From so far up that it's almost the same all along a row.
    const UP: i32 = 240;
    const FAR: i32 = UP + W;
    let down = |i: usize| (i as i32 * FAR / (glow::COLORS as i32 - 1) - UP) as f32 / W as f32;
    l.glow(Glow { x: MID, y: -UP, r: FAR, colors: core::array::from_fn(|i| glow::blend(top, bottom, down(i))), ..Glow::NONE }, 32);

    let petal = if f.c.dark { mix(BLACK, WHITE, 19) } else { WHITE };
    let mut petals = [Petal::NONE; PETALS];
    for i in 0..ALL {
        let turn = ((i * 2 + 1) * 65536 / (ALL * 2)) as u16;
        let one = |turn: u16, size: f32, paint: u8| Petal { turn, long: (160.0 * 16.0 * size) as u16, wide: (52.0 * 16.0 * size) as u16, paint, alpha: 32 };
        petals[i] = one(turn, 1.0, 0);
        let size = f.hours.petals[i].at.max(0.0);
        if size > 0.02 {
            let sway = f.hours.sway.at * if i % 2 == 0 { 1.0 } else { 1.3 };
            petals[ALL + i] = one(turn.wrapping_add((sway * 1600.0) as i32 as u16), size, 1);
        }
    }
    let start = glow::blend(top, wide(petal), 0.3);
    let paints = [[deep; 3], [start, glow::blend(start, wide(petal), 0.9), wide(petal)], [0; 3]];
    l.flower(MID * 16, MID * 16, &Flower { leaf: &LEAF, petals, paints }, 32);

    for (every, long, width) in [(12 * 3_600_000, 84, 17), (3_600_000, 134, 13)] {
        // On a petal that's open it has the color of one that isn't.
        let over = (f.time % every) as u64 * ALL as u64 / every as u64;
        let color = if f.hours.petals[over as usize % ALL].at > 0.5 { f.c.ink } else { petal };
        hand(l, turned(f.time, every), -width / 2, long, width * 16, 0, color, 32);
    }
    let sun = |color: u32| if f.c.dark { mix(BLACK, gfx::rgb(color), 19) } else { gfx::rgb(color) };
    l.disc(MID * 16, MID * 16, 38 * 16, sun(0xffcf2e), 32);
    l.disc(MID * 16, MID * 16 - 24, 27 * 16, sun(0xffdf63), 32);
}
