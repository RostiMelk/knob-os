//! A QR code.

use crate::Rect;
use crate::kernels::mix;
use crate::tile::{Disc, Target};

/// A QR code, a bit per dot. Row by row, left to right from the lowest bit.
/// Never moves once it's made.
pub struct Code {
    pub side: u8,
    pub rows: [u64; 41],
}

impl Code {
    /// Without the squares in the corners: those are for whoever shows it to
    /// draw. Nothing above or below.
    pub(crate) fn row(&self, y: i32) -> u64 {
        const SQUARE: u64 = 0x7f;
        let side = self.side as i32;
        let far = SQUARE << (side - 7);
        match y {
            0..7 => self.rows[y as usize] & !(SQUARE | far),
            _ if y >= side - 7 && y < side => self.rows[y as usize] & !SQUARE,
            _ if y >= 7 && y < side => self.rows[y as usize],
            _ => 0,
        }
    }
}

impl PartialEq for Code {
    fn eq(&self, o: &Code) -> bool {
        core::ptr::eq(self, o)
    }
}

/// In 1/16 px, `dot` for each of its dots.
pub fn bounds(x: i32, y: i32, dot: i32, code: &Code) -> Rect {
    let side = code.side as i32 * dot;
    Rect { x0: x >> 4, y0: y >> 4, x1: (x + side + 15) >> 4, y1: (y + side + 15) >> 4 }
}

/// The dark dots, each standing on its own.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, x: i32, y: i32, dot: i32, code: &Code, color: u16, a: u32) {
    // Of its place it fills seven eighths.
    let disc = Disc::new(dot * 7 / 16);
    let first = ((area.x0 * 16 - x) / dot).max(0);
    let last = ((area.x1 * 16 - 1 - x) / dot).min(code.side as i32 - 1);
    for py in area.y0..area.y1 {
        let down = py * 16 + 8 - y;
        if down < 0 {
            continue;
        }
        let (row, dy) = (code.row(down / dot), down % dot - dot / 2);
        let line = t.row(py, area.x0, area.x1);
        for i in first..=last {
            if row >> i & 1 == 0 {
                continue;
            }
            let left = x + i * dot;
            for px in (left >> 4).max(area.x0)..((left + dot + 15) >> 4).min(area.x1) {
                let dx = px * 16 + 8 - left - dot / 2;
                let p = &mut line[(px - area.x0) as usize];
                *p = mix(*p, color, disc.cover(dx * dx + dy * dy) as u32 * a >> 5);
            }
        }
    }
}
