//! Text, at the size of its font and smaller.

use crate::Rect;
use crate::font::{Font, level};
use crate::kernels::{blend_color, spread, unspread};
use crate::tile::Target;

/// Ink for each of the 16 coverage levels, multiplied out once: how much of
/// what's there stays, and what's added.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn inks(color: u16, a: u32) -> [(u32, u32); 16] {
    let ink = spread(color);
    core::array::from_fn(|i| {
        let k = (i as u32 * a * 2 + 15) / 30;
        (32 - k, ink * k)
    })
}

/// Text at `zoom` of 256, for as long as something shrinks or grows. `x` and
/// `y` are in 1/16 px.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn small(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, zoom: i32, s: &str, color: u16, a: u32) {
    if zoom < 16 {
        return;
    }
    let inks = inks(color, a);
    // Glyph pixels per screen pixel, 16.16.
    let step = (1 << 24) / zoom;
    let mut pen = 0;
    for ch in s.chars() {
        let g = font.glyph(ch);
        let (gx, gy) = (x + ((pen + g.x as i32 * 16) * zoom >> 8), y + (g.y as i32 * 16 * zoom >> 8));
        pen += g.advance as i32;
        let (w, h) = (g.w as i32, g.h as i32);
        let span = |at: i32, size: i32| (at >> 4, ((at + (size * 16 * zoom >> 8)) >> 4) + 1);
        let ((x0, x1), (y0, y1)) = (span(gx, w), span(gy, h));
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if w == 0 || x0 >= x1 {
            continue;
        }
        let bytes = font.coverage(&g);
        let pitch = (w as usize).div_ceil(2);
        // Where a pixel's middle is in the glyph, counted from its first
        // pixel's middle.
        let origin = |p: i32, at: i32| (p * 16 + 8 - at) * (step >> 4) - 32768;
        // One row of the glyph in between two, with nothing on either side.
        let mut row = [0u8; 256 + 4];
        let from = origin(x0, gx) + (2 << 16);
        for row_y in y0.max(area.y0)..y1.min(area.y1) {
            let v = origin(row_y, gy);
            let (vi, vf) = (v >> 16, v >> 12 & 15);
            for (at, part) in [(vi, 16 - vf), (vi + 1, vf)] {
                let line = if (0..h).contains(&at) { &bytes[at as usize * pitch..][..pitch] } else { &[][..] };
                let cells = row[2..2 + 2 * pitch].as_chunks_mut::<2>().0;
                if at == vi {
                    cells.as_flattened_mut().fill(0);
                }
                for (cell, two) in cells.iter_mut().zip(line) {
                    cell[0] += (two & 15) * part as u8;
                    cell[1] += (two >> 4) * part as u8;
                }
            }
            // An odd width leaves half a byte over.
            row[2 + w as usize] = 0;
            let out = t.row(row_y, x0, x1);
            if w >= LARGE {
                shrink_large(out, &row, from, step, color, a, &inks);
            } else {
                shrink(out, &row, from, step, &inks);
            }
        }
    }
}

/// The same, with a quick way past eight pixels of nothing or of all ink.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink_large(
    out: &mut [u16], row: &[u8; 256 + 4], mut u: i32, step: i32, color: u16, a: u32, inks: &[(u32, u32); 16],
) {
    const FULL: u8 = 15 * 16;
    let mut n = 0;
    while n < out.len() {
        let i = (u >> 16) as usize;
        // Every pixel mixes two next to each other.
        let same = row.get(i..i + 9).filter(|r| (r[0] == 0 || r[0] == FULL) && r[8] == r[0] && r[1..8].iter().all(|v| *v == r[0]));
        let many = if same.is_some() { ((((i + 8) << 16) as i32 - u + step - 1) / step) as usize } else { 8 };
        let part = n..(n + many).min(out.len());
        match same {
            Some(r) if r[0] == 0 => {}
            Some(_) => blend_color(&mut out[part.clone()], color, a),
            None => shrink(&mut out[part.clone()], row, u, step, inks),
        }
        u += part.len() as i32 * step;
        n = part.end;
    }
}

/// By itself, so that it all fits in registers.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink(out: &mut [u16], row: &[u8; 256 + 4], mut u: i32, step: i32, inks: &[(u32, u32); 16]) {
    for p in out {
        // At most a pixel outside the glyph, which is empty.
        let i = (u >> 16) as usize & 255;
        let level = (row[i] as u32 * (16 - (u as u32 >> 12 & 15)) + row[i + 1] as u32 * (u as u32 >> 12 & 15) + 128) >> 8;
        if level > 0 {
            let (keep, add) = inks[level as usize & 15];
            *p = unspread((spread(*p) * keep + add) >> 5);
        }
        u += step;
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, s: &str, color: u16, a: u32) {
    let inks = inks(color, a);
    let mut pen = x * 16;
    for ch in s.chars() {
        let g = font.glyph(ch);
        let gx = ((pen + 8) >> 4) + g.x as i32;
        pen += g.advance as i32;
        if gx >= area.x1 {
            break;
        }
        let gy = y + g.y as i32;
        let (w, h) = (g.w as i32, g.h as i32);
        if gx + w <= area.x0 || w == 0 {
            continue;
        }
        let bytes = font.coverage(&g);
        let pitch = (w as usize).div_ceil(2);
        let (x0, x1) = (gx.max(area.x0), (gx + w).min(area.x1));
        for row_y in gy.max(area.y0)..(gy + h).min(area.y1) {
            let src = &bytes[(row_y - gy) as usize * pitch..][..pitch];
            let row = t.row(row_y, x0, x1);
            let mut sx = (x0 - gx) as usize;
            if w >= LARGE {
                large(row, src, sx, color, a, &inks);
                continue;
            }
            for p in row {
                let level = level(src, sx);
                sx += 1;
                if level != 0 {
                    let (keep, add) = inks[level];
                    *p = unspread((spread(*p) * keep + add) >> 5);
                }
            }
        }
    }
}

/// Characters this wide are mostly nothing or all ink.
const LARGE: i32 = 40;

/// A row of one of those from its pixel `sx` on, by the eight where they're
/// all the same.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn large(row: &mut [u16], src: &[u8], sx: usize, color: u16, a: u32, inks: &[(u32, u32); 16]) {
    let n = row.len();
    let eight = |i: usize| {
        let at = (sx + i) >> 1;
        let whole = (sx + i) & 1 == 0 && i + 8 <= n;
        whole.then(|| src[at..at + 4].iter().rev().fold(0, |all, two| all << 8 | *two as u32))
    };
    let mut i = 0;
    while i < n {
        match eight(i) {
            Some(0) => i += 8,
            Some(u32::MAX) => {
                let from = i;
                while eight(i) == Some(u32::MAX) {
                    i += 8;
                }
                blend_color(&mut row[from..i], color, a);
            }
            some => {
                let to = if some.is_some() { i + 8 } else { i + 1 };
                for p in &mut row[i..to] {
                    let level = level(src, sx + i);
                    let (keep, add) = inks[level];
                    *p = unspread((spread(*p) * keep + add) >> 5);
                    i += 1;
                }
            }
        }
    }
}
