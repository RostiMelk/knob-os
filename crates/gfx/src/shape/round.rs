//! A box with round corners.

use crate::kernels::{blend_color, mix};
use crate::tile::{Disc, Target, rounded_row};
use crate::Rect;

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, rect: Rect, radius: i32, color: u16, a: u32) {
    let disc = Disc::new(radius * 16);
    for y in area.y0..area.y1 {
        let row = t.row(y, area.x0, area.x1);
        // Both closures touch the row, one after the other.
        let row = core::cell::RefCell::new(row);
        rounded_row(
            y, area, rect, radius, &disc,
            |x, c| {
                let p = &mut row.borrow_mut()[(x - area.x0) as usize];
                *p = mix(*p, color, c * a >> 5);
            },
            |x0, x1| {
                let r = &mut row.borrow_mut()[(x0 - area.x0) as usize..(x1 - area.x0) as usize];
                blend_color(r, color, a);
            },
        );
    }
}
