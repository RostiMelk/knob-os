//! What an app's icon shows as things are right now, as large as the screen.
//! `assets/app-icons/draw.py` has the rest of it.

use gfx::{Align, H, List, MARKS, Ring, Tick, W, Zoom, rgb};

use super::MID;
use crate::BLACK;
use crate::assets::DIGITS_84;
use crate::text::Str;

/// As on the sign of a tram.
pub const YELLOW: u16 = rgb(0xffd25a);

/// The first `some` of the minutes around a dial, from the one after the top.
pub fn minutes(l: &mut List, some: usize, color: u16) {
    let tick = |i| {
        let long = if i % 5 == 0 { 242 } else { 152 };
        Tick { out: 213, long, color, alpha: if (1..=some).contains(&i) { 32 } else { 0 } }
    };
    l.ring(&Ring { width: 7 * 16, ticks: core::array::from_fn::<_, MARKS, _>(tick), ..Ring::NONE }, 32);
}

/// Around `y`, `by` so much larger than the font.
pub fn number(l: &mut List, number: u32, y: i32, by: f32, color: u16) {
    let mut text = Str::<8>::new();
    text.number(number);
    let size = (by * 256.0) as i32;
    // So that `y` comes out where it is without that.
    l.zoomed(Zoom { size, x: W * 8, y: y * 16 + ((H / 2 - y) * size >> 4) }, |l| {
        l.text_at(MID, y - DIGITS_84.line_height() / 2, Align::Center, DIGITS_84, text.as_str(), color, 32);
    });
}

/// So far `apart`.
pub fn eyes(l: &mut List, y: i32, apart: i32, open: bool, color: u16) {
    for x in [MID - apart / 2, MID + apart / 2] {
        let (wide, x, y) = (if open { 22 } else { 8 }, x * 16, y * 16);
        let (from, to) = if open { ((x, y - 68), (x, y + 68)) } else { ((x - 200, y + 64), (x + 200, y + 64)) };
        l.bar(from, to, wide * 16, color, 32);
    }
}

/// Over the lamp, when it gives no light.
pub fn dark(l: &mut List) {
    const GLASS: u16 = rgb(0x6b5a34);
    l.disc(MID * 16, MID * 16, W * 16, BLACK, 24);
    l.disc(MID * 16, 235 * 16, 142 * 16, GLASS, 32);
    l.bar((MID * 16, 165 * 16), (MID * 16, 204 * 16), 63 * 16, GLASS, 32);
    l.round(gfx::Rect::sized(MID - 33, 108, 66, 32), 0, rgb(0x241000), 32);
}
