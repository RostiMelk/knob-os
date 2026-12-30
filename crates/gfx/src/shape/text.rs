//! Text, at the size of its font and smaller.

use crate::Rect;
use crate::font::Font;
use crate::kernels::{self, Ink, blend_color, mix_spread, spread};
use crate::tile::Target;

/// Text at `zoom` of 256, for as long as something shrinks or grows. `x` and
/// `y` are in 1/16 px.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn small(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, zoom: i32, s: &str, color: u16, a: u32) {
    if zoom < 16 {
        return;
    }
    let ink = Ink::new(color, a);
    let alphas = core::array::from_fn(|level| ink.alpha(level as u32));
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
                shrink_large(out, &row, from, step, color, a, &alphas);
            } else {
                shrink(out, &row, from, step, spread(color), &alphas);
            }
        }
    }
}

/// Characters this wide are mostly nothing or all ink.
const LARGE: i32 = 40;

/// The same, with a quick way past eight pixels of nothing or of all ink.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink_large(
    out: &mut [u16], row: &[u8; 256 + 4], mut u: i32, step: i32, color: u16, a: u32, alphas: &[u32; 16],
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
            None => shrink(&mut out[part.clone()], row, u, step, spread(color), alphas),
        }
        u += part.len() as i32 * step;
        n = part.end;
    }
}

/// By itself, so that it all fits in registers.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink(out: &mut [u16], row: &[u8; 256 + 4], mut u: i32, step: i32, ink: u32, alphas: &[u32; 16]) {
    for p in out {
        // At most a pixel outside the glyph, which is empty.
        let i = (u >> 16) as usize & 255;
        let level = (row[i] as u32 * (16 - (u as u32 >> 12 & 15)) + row[i + 1] as u32 * (u as u32 >> 12 & 15) + 128) >> 8;
        if level > 0 {
            *p = mix_spread(*p, ink, alphas[level as usize & 15]);
        }
        u += step;
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, s: &str, color: u16, a: u32) {
    let mut ink = Ink::new(color, a);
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
        let (x0, x1) = (gx.max(area.x0), (gx + w).min(area.x1));
        let (y0, y1) = (gy.max(area.y0), (gy + h).min(area.y1));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let pitch = (w as usize).div_ceil(2);
        let coverage = &font.coverage(&g)[(y0 - gy) as usize * pitch..];
        let (at, stride) = t.place(x0, y0);
        kernels::ink(t.px, at, stride, coverage, (x0 - gx) as usize, pitch, (x1 - x0) as usize, (y1 - y0) as usize, &mut ink);
    }
}
