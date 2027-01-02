//! Text, at the size of its font and smaller.

use crate::Rect;
use crate::font::Font;
use crate::kernels::{self, Ink, Line, blend_color, blend_pixels, mix, mix_spread, spread};
use crate::shape::glow::{Light, Rows};
use crate::tile::Target;

/// One character on the screen, somewhere between its own size and nothing.
struct Glyph<'a> {
    w: i32,
    h: i32,
    bytes: &'a [u8],
}

impl Glyph<'_> {
    /// The line `v` down, in 1/65536 px of its own, and `step` from the one before.
    #[inline(always)]
    fn row(&self, row: &mut Row, v: i32, step: i32) {
        let pitch = (self.w as usize).div_ceil(2);
        let line = |at: i32| if (0..self.h).contains(&at) { &self.bytes[at as usize * pitch..][..pitch] } else { &NOTHING[..pitch] };
        // Far smaller, one line will do when it's that close. Each is a wait for
        // flash.
        let v = if step >= 3 << 15 && (v + (1 << 14)) & 0xffff < 1 << 15 { (v + (1 << 14)) & !0xffff } else { v };
        let (one, part) = (line(v >> 16), (v >> 12 & 15) as u32);
        between(row, one, if part == 0 { one } else { line((v >> 16) + 1) }, part);
        // Not every width is whole bytes, let alone four pixels at a time.
        row.0[LEAD as usize + self.w as usize..][..4].fill(0);
    }
}

/// Every character that shows in `area`: the part of that it takes, where the
/// first pixel's middle is in a `Row` and how far down the character, and how
/// far it is from there to the next one. `x` and `y` are in 1/16 px.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn glyphs(area: Rect, font: Font, x: i32, y: i32, zoom: i32, s: &str, mut each: impl FnMut(Rect, Glyph, (i32, i32), i32)) {
    if zoom < 16 {
        return;
    }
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
        let shown = Rect { x0, y0, x1, y1 }.intersect(area);
        if w == 0 || shown.is_empty() {
            continue;
        }
        // Where a pixel's middle is in the glyph, counted from its first
        // pixel's middle.
        let origin = |p: i32, at: i32| (p * 16 + 8 - at) * (step >> 4) - 32768;
        each(shown, Glyph { w, h, bytes: font.coverage(&g) }, (origin(shown.x0, gx) + (LEAD << 16), origin(shown.y0, gy)), step);
    }
}

/// Text at `zoom` of 256, for as long as something shrinks or grows. `x` and
/// `y` are in 1/16 px.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn small(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, zoom: i32, s: &str, color: u16, a: u32) {
    let ink = Ink::new(color, a);
    let alphas = core::array::from_fn(|level| ink.alpha(level as u32));
    // One row of a glyph in between two, with nothing on either side.
    let mut row = Row([0; 256 + 8]);
    glyphs(area, font, x, y, zoom, s, |area, g, (from, down), step| {
        for row_y in area.y0..area.y1 {
            g.row(&mut row, down + (row_y - area.y0) * step, step);
            let out = t.row(row_y, area.x0, area.x1);
            if g.w >= LARGE {
                shrink_large(out, &row.0, from, step, color, a, &alphas);
            } else {
                shrink(out, &row.0, from, step, spread(color), &alphas);
            }
        }
    });
}

/// The same, with light to see through the characters instead of one color.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn lit(t: &mut Target, area: Rect, font: Font, x: i32, y: i32, zoom: i32, s: &str, light: Light, a: u32) {
    let ink = Ink::new(0, a);
    let alphas: [u32; 16] = core::array::from_fn(|level| ink.alpha(level as u32));
    let mut line = Line::new();
    if zoom == 256 && (x | y) & 15 == 0 {
        let mut pen = x;
        for ch in s.chars() {
            let g = font.glyph(ch);
            let at = Rect::sized((pen + 8 >> 4) + g.x as i32, (y >> 4) + g.y as i32, g.w as i32, g.h as i32);
            pen += g.advance as i32;
            let shown = at.intersect(area);
            if shown.is_empty() {
                continue;
            }
            let (bytes, pitch) = (font.coverage(&g), (g.w as usize).div_ceil(2));
            let mut rows = Rows::new(light, shown);
            for row_y in shown.y0..shown.y1 {
                rows.line(row_y, &mut line);
                let row = &bytes[(row_y - at.y0) as usize * pitch..][..pitch];
                lit_row(t.row(row_y, shown.x0, shown.x1), &line.0[shown.x0 as usize..shown.x1 as usize], row, (shown.x0 - at.x0) as usize, a, &alphas);
            }
        }
        return;
    }
    let mut row = Row([0; 256 + 8]);
    glyphs(area, font, x, y, zoom, s, |area, g, (from, down), step| {
        let mut rows = Rows::new(light, area);
        for row_y in area.y0..area.y1 {
            g.row(&mut row, down + (row_y - area.y0) * step, step);
            rows.line(row_y, &mut line);
            let line = &line.0[area.x0 as usize..area.x1 as usize];
            let out = t.row(row_y, area.x0, area.x1);
            runs(out.len(), &row.0, from, step, |part, u, same| match same {
                Some(false) => {}
                Some(true) => blend_pixels(&mut out[part.clone()], &line[part], a),
                None => {
                    for (i, (p, light)) in out[part.clone()].iter_mut().zip(&line[part]).enumerate() {
                        let level = level(&row.0, u + i as i32 * step);
                        if level > 0 {
                            *p = mix(*p, *light, alphas[level as usize & 15]);
                        }
                    }
                }
            });
        }
    });
}

/// How many bytes from the start are this one.
#[inline(always)]
fn same(row: &[u8], of: u8) -> usize {
    let all = of as u32 * 0x0101_0101;
    let (ptr, n) = (row.as_ptr(), row.len());
    let mut i = 1;
    // SAFETY: none of them is past the end, and words start where they can.
    unsafe {
        while i < n && ptr.add(i).addr() & 3 != 0 && *ptr.add(i) == of {
            i += 1;
        }
        if i < n && ptr.add(i).addr() & 3 == 0 {
            while i + 4 <= n && *ptr.add(i).cast::<u32>() == all {
                i += 4;
            }
        }
        while i < n && *ptr.add(i) == of {
            i += 1;
        }
    }
    i.min(n)
}

/// A row of a character in its own size, from pixel `skip` of it on. Most of it
/// is nothing or all ink.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn lit_row(out: &mut [u16], line: &[u16], row: &[u8], skip: usize, a: u32, alphas: &[u32; 16]) {
    let (end, mut x) = (out.len() + skip, skip);
    assert!(line.len() == out.len() && end <= row.len() * 2);
    let (px, light) = (out.as_mut_ptr(), line.as_ptr());
    // SAFETY: the callers' `x` is from `skip` up to `end`, and both are that long.
    let blend = |x: usize, level: u8| unsafe {
        if level > 0 {
            let p = px.add(x - skip);
            *p = mix(*p, *light.add(x - skip), alphas[level as usize & 15]);
        }
    };
    if x & 1 == 1 && x < end {
        blend(x, row[x / 2] >> 4);
        x += 1;
    }
    while x < end {
        // SAFETY: a row has two pixels in each byte, and `end` is in it.
        let two = unsafe { *row.get_unchecked(x / 2) };
        if two != 0 && two != 0xff {
            blend(x, two & 15);
            if x + 1 < end {
                blend(x + 1, two >> 4);
            }
            x += 2;
            continue;
        }
        let many = same(&row[x / 2..], two) * 2;
        if two > 0 {
            let part = x - skip..(x + many).min(end) - skip;
            // SAFETY: as above. `out` isn't used while this is.
            blend_pixels(unsafe { core::slice::from_raw_parts_mut(px.add(part.start), part.len()) }, &line[part], a);
        }
        x += many;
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
        // There's nothing in most of it.
        if (a | b | c | d) == 0 {
            return [0; 4];
        }
        let spread = |a: u8, b: u8| {
            let v = a as u32 | (b as u32) << 16;
            (v | v << 4) & 0x0f0f_0f0f
        };
        // And it's ink on both in most of the rest.
        if (a, b) == (c, d) {
            return (spread(a, b) << 4).to_le_bytes();
        }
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

/// Finds a quick way past eight pixels of nothing or of all ink. Each part of
/// the `n` from `u` on comes with where it starts, and whether it's all ink, or
/// nothing at all.
#[inline(always)]
fn runs(n: usize, row: &[u8; 256 + 8], mut u: i32, step: i32, mut each: impl FnMut(core::ops::Range<usize>, i32, Option<bool>)) {
    const FULL: u8 = 15 * 16;
    let mut at = 0;
    while at < n {
        let i = (u >> 16) as usize;
        // Every pixel mixes two next to each other.
        let same = row.get(i..i + 9).filter(|r| (r[0] == 0 || r[0] == FULL) && r[8] == r[0] && r[1..8].iter().all(|v| *v == r[0]));
        let many = if same.is_some() { ((((i + 8) << 16) as i32 - u + step - 1) / step) as usize } else { 8 };
        let part = at..(at + many).min(n);
        at = part.end;
        let wide = part.len() as i32;
        each(part, u, same.map(|r| r[0] != 0));
        u += wide * step;
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink_large(out: &mut [u16], row: &[u8; 256 + 8], u: i32, step: i32, color: u16, a: u32, alphas: &[u32; 16]) {
    runs(out.len(), row, u, step, |part, u, same| match same {
        Some(false) => {}
        Some(true) => blend_color(&mut out[part], color, a),
        None => shrink(&mut out[part], row, u, step, spread(color), alphas),
    });
}

/// How much of 16 a pixel at `u` has. At most it's one outside the glyph, which is
/// empty.
#[inline(always)]
fn level(row: &[u8; 256 + 8], u: i32) -> u32 {
    let (i, part) = ((u >> 16) as usize & 255, u >> 12 & 15);
    let (from, to) = (row[i] as i32, row[i + 1] as i32);
    (from * 16 + (to - from) * part + 128) as u32 >> 8
}

/// By itself, so that it all fits in registers.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shrink(out: &mut [u16], row: &[u8; 256 + 8], mut u: i32, step: i32, ink: u32, alphas: &[u32; 16]) {
    for p in out {
        let level = level(row, u);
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
