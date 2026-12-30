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
    // Glyph pixels per screen pixel, 16.16. A multiple of 16, for `origin` to
    // come out the same wherever a tile starts.
    let step = (1 << 20) / zoom << 4;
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
        let mut row = Row([0; 256 + 8]);
        let from = origin(x0, gx) + (LEAD << 16);
        for row_y in y0.max(area.y0)..y1.min(area.y1) {
            let v = origin(row_y, gy);
            let (vi, vf) = (v >> 16, v >> 12 & 15);
            let line = |at: i32| if (0..h).contains(&at) { &bytes[at as usize * pitch..][..pitch] } else { &NOTHING[..pitch] };
            between(&mut row, line(vi), line(vi + 1), vf as u32);
            // Not every width is whole bytes, let alone four pixels at a time.
            row.0[LEAD as usize + w as usize..][..4].fill(0);
            let row = &row.0;
            let out = t.row(row_y, x0, x1);
            if w >= LARGE {
                shrink_large(out, row, from, step, color, a, &alphas);
            } else {
                shrink(out, row, from, step, spread(color), &alphas);
            }
        }
    }
}

/// Where a character starts in a row.
const LEAD: i32 = 4;
static NOTHING: [u8; 128] = [0; 128];

/// Four at a time are one word.
#[repr(align(4))]
struct Row([u8; 256 + 8]);

/// Every pixel in 1/16 of its level, `part` of 16 on the way from one line to
/// the next.
#[inline(always)]
fn between(row: &mut Row, line: &[u8], next: &[u8], part: u32) {
    // From half a byte each to a whole one.
    let mix = |[a, b]: [u8; 2], [c, d]: [u8; 2]| {
        let spread = |a: u8, b: u8| {
            let v = a as u32 | (b as u32) << 16;
            (v | v << 4) & 0x0f0f_0f0f
        };
        (spread(a, b) * (16 - part) + spread(c, d) * part).to_le_bytes()
    };
    let ((twos, odd), (below, odd_below)) = (line.as_chunks(), next.as_chunks());
    let four = row.0[LEAD as usize..].as_chunks_mut().0;
    for ((four, a), b) in four.iter_mut().zip(twos).zip(below) {
        *four = mix(*a, *b);
    }
    if let ([a], [b]) = (odd, odd_below) {
        four[twos.len()] = mix([*a, 0], [*b, 0]);
    }
}

/// Characters this wide are mostly nothing or all ink.
const LARGE: i32 = 40;

/// The same, with a quick way past eight pixels of nothing or of all ink.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink_large(
    out: &mut [u16], row: &[u8; 256 + 8], mut u: i32, step: i32, color: u16, a: u32, alphas: &[u32; 16],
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
fn shrink(out: &mut [u16], row: &[u8; 256 + 8], mut u: i32, step: i32, ink: u32, alphas: &[u32; 16]) {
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
