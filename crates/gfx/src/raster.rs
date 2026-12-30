//! Draws display-list commands into one tile.

use crate::effects::Effects;
use crate::engine::inside;
use crate::kernels::{self, blend_color, blend_pixels, mix, mix_spread, spread, unspread};
use crate::list::{Arc, Cmd, Code, Image, List, Shape};
use crate::swarm::{self, Dots};
use crate::trig::Root;
use crate::{H, Rect, W, trig};

pub struct Target<'a> {
    pub px: &'a mut [u16],
    pub stride: usize,
    pub rect: Rect,
}

impl Target<'_> {
    /// The pixels of row `y` from `x0` to `x1`, screen coordinates.
    #[inline(always)]
    pub fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u16] {
        let at = (y - self.rect.y0) as usize * self.stride;
        &mut self.px[at + (x0 - self.rect.x0) as usize..at + (x1 - self.rect.x0) as usize]
    }
}

/// Without `fx`, glass is left out: it isn't seen through other glass.
pub fn draw(t: &mut Target, list: &List, cmds: &[Cmd], dots: &Dots, fx: Option<&Effects>) {
    // Whatever an opaque thing fully covers needs no drawing.
    let first = cmds.iter().rposition(|c| hides(c, t.rect)).unwrap_or(0);
    if first == 0 && !cmds.first().is_some_and(|c| hides(c, t.rect)) {
        let r = t.rect;
        for y in r.y0..r.y1 {
            blend_color(t.row(y, r.x0, r.x1), 0, 32);
        }
    }
    for c in &cmds[first..] {
        let area = c.bounds.intersect(t.rect);
        if area.is_empty() {
            continue;
        }
        let a = c.alpha as u32;
        match c.shape {
            Shape::Fill { color, .. } => {
                for y in area.y0..area.y1 {
                    blend_color(t.row(y, area.x0, area.x1), color, a);
                }
            }
            Shape::Round { rect, radius, color } => round(t, area, rect, radius, color, a),
            Shape::Squircle { cx, cy, size, color } => squircle(t, area, cx, cy, size, color, a),
            Shape::Scene { image } => {
                let px = image.pixels();
                for y in area.y0..area.y1 {
                    let src = &px[(y * W + area.x0) as usize..(y * W + area.x1) as usize];
                    blend_pixels(t.row(y, area.x0, area.x1), src, a);
                }
            }
            Shape::Bar { from, to, width, color } => bar(t, area, from, to, width, color, a),
            Shape::Picture { x, y, image } => picture(t, area, x, y, image, a),
            Shape::Scaled { cx, cy, size, image } => scaled(t, area, cx, cy, size, image, a),
            Shape::Text { x, y, zoom: 256, at, len, .. } => text(t, area, c, x, y, list.text(at, len), a),
            Shape::Text { x, y, zoom, at, len, .. } => small_text(t, area, c, x, y, zoom, list.text(at, len), a),
            Shape::Arc { arc, color } => stroke(t, area, &arc, color, a),
            Shape::Swarm(_) => swarm::draw(t, area, dots, c.color, a),
            Shape::Code { x, y, dot, code, color } => dense(t, area, x, y, dot, code, color, a),
            _ => {
                let Some(fx) = fx else { continue };
                match c.shape {
                    Shape::Frost { edge, hangs, radius, .. } => fx.draw_frost(t, area, edge, hangs, radius),
                    _ => fx.draw_rim(t),
                }
            }
        }
    }
}

fn hides(c: &Cmd, tile: Rect) -> bool {
    match c.shape {
        Shape::Fill { rect, .. } => c.alpha == 32 && rect.contains(tile),
        Shape::Scene { .. } => c.alpha == 32,
        Shape::Round { rect, radius, .. } => {
            c.alpha == 32
                && (Rect { x0: rect.x0 + radius, x1: rect.x1 - radius, ..rect }.contains(tile)
                    || Rect { y0: rect.y0 + radius, y1: rect.y1 - radius, ..rect }.contains(tile))
        }
        Shape::Squircle { cx, cy, size, .. } => c.alpha == 32 && inside(cx, cy, size).contains(tile),
        Shape::Frost { edge, hangs, radius, .. } => {
            if hangs { tile.y1 <= edge - radius } else { tile.y0 >= edge + radius }
        }
        _ => false,
    }
}

/// How much of a pixel a disc covers, 0..=32. `r2` is the pixel's squared
/// distance from the middle and `r` the disc's radius, in 1/16 px. Near the
/// edge (r^2 - d^2) / 2r is the distance to it, so no square root is needed.
pub struct Disc {
    r2: i32,
    inv: i32,
}

impl Disc {
    #[inline(always)]
    pub fn new(r: i32) -> Disc {
        Disc { r2: r * r, inv: if r > 0 { 65536 / (2 * r) } else { 65536 } }
    }

    #[inline(always)]
    pub fn cover(&self, d2: i32) -> i32 {
        let gap = (self.r2 - d2) >> 6;
        ((gap * self.inv >> 9) + 16).clamp(0, 32)
    }
}

/// Runs `edge` on each partly covered pixel of a rounded box's row and `solid`
/// on the run between them.
#[inline(always)]
fn rounded_row(
    y: i32, area: Rect, rect: Rect, radius: i32, disc: &Disc,
    mut edge: impl FnMut(i32, u32), mut solid: impl FnMut(i32, i32),
) {
    let from_top = y - rect.y0;
    let from_bottom = rect.y1 - 1 - y;
    let depth = from_top.min(from_bottom);
    if depth >= radius {
        return solid(area.x0, area.x1);
    }
    let dy = (radius - depth) * 16 - 8;
    let dy2 = dy * dy;
    let mut inset = 0;
    while inset < radius {
        let dx = (radius - inset) * 16 - 8;
        let cover = disc.cover(dx * dx + dy2);
        if cover == 32 {
            break;
        }
        if cover > 0 {
            let (left, right) = (rect.x0 + inset, rect.x1 - 1 - inset);
            if left >= area.x0 && left < area.x1 {
                edge(left, cover as u32);
            }
            if right >= area.x0 && right < area.x1 {
                edge(right, cover as u32);
            }
        }
        inset += 1;
    }
    let (x0, x1) = (area.x0.max(rect.x0 + inset), area.x1.min(rect.x1 - inset));
    if x0 < x1 {
        solid(x0, x1);
    }
}

#[inline(never)]
fn round(t: &mut Target, area: Rect, rect: Rect, radius: i32, color: u16, a: u32) {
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

/// The outline of an iOS app icon, |x|^5 + |y|^5 = 1: how far across it reaches
/// at each depth from its top, as Q14 of its half width. 1024 steps, then the
/// last one twice.
static SQUIRCLE: [u16; 1026] = {
    const fn fifth(v: u128) -> u128 {
        v * v * v * v * v
    }
    let mut t = [0; 1026];
    let mut i = 0;
    while i < t.len() {
        let depth = if i < 1024 { i as u128 } else { 1024 };
        // In Q14 to the fifth.
        let left = fifth(1 << 14) - fifth((1024 - depth) << 4);
        let mut w = 0;
        let mut bit = 1 << 14;
        while bit > 0 {
            if fifth(w + bit) <= left {
                w += bit;
            }
            bit >>= 1;
        }
        t[i] = w as u16;
        i += 1;
    }
    t
};

/// One row of pixels through a squircle: how far it reaches either way from
/// the middle at four heights in the row, in 1/16 px.
struct Reach {
    cx: i32,
    at: [i32; 4],
    least: i32,
    most: i32,
}

impl Reach {
    /// `dy` is from the middle of the squircle to the middle of the row, and
    /// `half` its half width, in 1/16 px.
    fn new(cx: i32, dy: i32, half: i32) -> Reach {
        let inv = (1 << 22) / half;
        let mut at = [-16; 4];
        let (mut least, mut most) = (i32::MAX, i32::MIN);
        for (w, sub) in at.iter_mut().zip([-6, -2, 2, 6]) {
            let depth = half - (dy + sub).abs();
            if depth > 0 {
                let t = (depth * inv >> 8).min(1024 << 4);
                let (a, b) = (SQUIRCLE[t as usize >> 4] as i32, SQUIRCLE[(t as usize >> 4) + 1] as i32);
                *w = (a + ((b - a) * (t & 15) >> 4)) * half >> 14;
            }
            least = least.min(*w);
            most = most.max(*w);
        }
        Reach { cx, at, least, most }
    }

    /// The pixels it touches.
    fn touched(&self) -> (i32, i32) {
        ((self.cx - self.most) >> 4, (self.cx + self.most + 15) >> 4)
    }

    /// Splits `x0..x1` into partly covered pixels, passed to `edge` with how
    /// much of 32, and the solid run between them, which is returned.
    fn split(&self, x0: i32, x1: i32, mut edge: impl FnMut(i32, u32)) -> (i32, i32) {
        let from = ((self.cx - self.least + 15) >> 4).clamp(x0, x1);
        let to = ((self.cx + self.least) >> 4).clamp(from, x1);
        for x in (x0..from).chain(to..x1) {
            let dx = (x * 16 + 8 - self.cx).abs();
            let cover = self.at.iter().map(|w| (w - dx + 8).clamp(0, 16)).sum::<i32>();
            if cover > 1 {
                edge(x, cover as u32 >> 1);
            }
        }
        (from, to)
    }
}

#[inline(never)]
fn squircle(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, color: u16, a: u32) {
    for y in area.y0..area.y1 {
        let reach = Reach::new(cx, y * 16 + 8 - cy, size / 2);
        let (x0, x1) = reach.touched();
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if x0 >= x1 {
            continue;
        }
        let dst = t.row(y, area.x0, area.x1);
        let (from, to) = reach.split(x0, x1, |x, cover| {
            let p = &mut dst[(x - area.x0) as usize];
            *p = mix(*p, color, cover * a >> 5);
        });
        blend_color(&mut dst[(from - area.x0) as usize..(to - area.x0) as usize], color, a);
    }
}

#[inline(never)]
fn picture(t: &mut Target, area: Rect, x: i32, y: i32, image: Image, a: u32) {
    let (w, h) = (image.w as i32, image.h as i32);
    let px = image.pixels();
    for row_y in area.y0..area.y1 {
        let src = &px[((row_y - y) * w) as usize..][..w as usize];
        let reach = Reach::new(x * 16 + w * 8, (row_y - y) * 16 + 8 - h * 8, w * 8);
        let (x0, x1) = reach.touched();
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if x0 >= x1 {
            continue;
        }
        let dst = t.row(row_y, area.x0, area.x1);
        let (from, to) = reach.split(x0, x1, |at, cover| {
            let p = &mut dst[(at - area.x0) as usize];
            *p = mix(*p, src[(at - x) as usize], cover * a >> 5);
        });
        let dst = &mut dst[(from - area.x0) as usize..(to - area.x0) as usize];
        blend_pixels(dst, &src[(from - x) as usize..(to - x) as usize], a);
    }
}

#[inline(never)]
fn bar(t: &mut Target, area: Rect, from: (i32, i32), to: (i32, i32), width: i32, color: u16, a: u32) {
    let ink = spread(color);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = trig::isqrt((dx * dx + dy * dy) as u32) as i32;
    // Which way it goes, Q14. One without a length is a dot.
    let (ux, uy) = if long > 0 { ((dx << 14) / long, (dy << 14) / long) } else { (1 << 14, 0) };
    let r = width * 8;
    let cap = Disc::new(width / 2);
    for y in area.y0..area.y1 {
        let py = y * 16 + 8 - from.1;
        // Only what's near the line: across it, the distance grows by `uy` for
        // every pixel.
        let (mut x0, mut x1) = (area.x0, area.x1);
        let reach = (width / 2 + 16) << 14;
        if uy.abs() > 256 {
            let mid = py * ux;
            let (p, q) = ((mid - reach) / uy, (mid + reach) / uy);
            x0 = x0.max((p.min(q) + from.0) >> 4);
            x1 = x1.min(((p.max(q) + from.0) >> 4) + 1);
        }
        if x0 >= x1 {
            continue;
        }
        let mut px = x0 * 16 + 8 - from.0;
        for p in t.row(y, x0, x1) {
            let along = (px * ux + py * uy) >> 14;
            let cover = if along < 0 {
                cap.cover(px * px + py * py)
            } else if along > long {
                cap.cover((px - dx) * (px - dx) + (py - dy) * (py - dy))
            } else {
                // In 1/256 px, for a thin line that turns without steps.
                let off = (px * uy - py * ux).abs() >> 10;
                ((r - off + 128) >> 3).clamp(0, 32)
            };
            if cover > 0 {
                *p = mix_spread(*p, ink, cover as u32 * a >> 5);
            }
            px += 16;
        }
    }
}

/// Dots that touch become one shape, round where it ends.
#[inline(never)]
fn dense(t: &mut Target, area: Rect, x: i32, y: i32, dot: i32, code: &Code, color: u16, a: u32) {
    let disc = Disc::new(dot * 8);
    let half = dot / 2;
    for py in area.y0..area.y1 {
        let (row, in_row) = ((py - y) / dot, (py - y) % dot);
        let dy = in_row * 2 + 1 - dot;
        let (dark, beside) = (code.row(row), code.row(row + dy.signum()));
        // A bit apart from its neighbors, so there's one before the first.
        let has = |bits: u64, i: i32| bits << 1 >> (i + 1) & 1 == 1;
        let line = t.row(py, area.x0, area.x1);
        let mut run = area.x0..area.x0;
        for i in (area.x0 - x) / dot..=(area.x1 - 1 - x) / dot {
            if !has(dark, i) {
                continue;
            }
            for (next, from, to) in [(i - 1, 0, half), (i + 1, half, dot)] {
                let left = x + i * dot;
                let (x0, x1) = ((left + from).max(area.x0), (left + to).min(area.x1));
                if x0 >= x1 {
                    continue;
                }
                if has(dark, next) || has(beside, i) {
                    if run.end != x0 {
                        blend_color(&mut line[(run.start - area.x0) as usize..(run.end - area.x0) as usize], color, a);
                        run.start = x0;
                    }
                    run.end = x1;
                    continue;
                }
                for px in x0..x1 {
                    let dx = (px - left) * 2 + 1 - dot;
                    let p = &mut line[(px - area.x0) as usize];
                    *p = mix(*p, color, disc.cover((dx * dx + dy * dy) * 64) as u32 * a >> 5);
                }
            }
        }
        blend_color(&mut line[(run.start - area.x0) as usize..(run.end - area.x0) as usize], color, a);
    }
}

/// Bilinear, for pictures caught between sizes or between pixels.
#[inline(never)]
fn scaled(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, image: Image, a: u32) {
    const MAX: usize = 360;
    /// Copies of the outermost pixel on either side, for the blend to run
    /// into. Enough for shrinking to a sixth.
    const PAD: usize = 8;
    let (w, h) = (image.w as i32, image.h as i32);
    if w as usize > MAX || size * 6 < w * 16 {
        return;
    }
    let px = image.pixels();
    // Source pixels per screen pixel, 16.16.
    let step = (w << 20) / size;
    let half = size / 2;
    let origin = |c: i32, p: i32| (((p * 16 + 8 - (c - half)) as i64 * step as i64) >> 4) as i32 - 32768;
    let u0 = origin(cx, area.x0);
    let at = |x: i32| u0 + (x - area.x0) * step;
    let line = |i: i32| &px[(i.min(h - 1) * w) as usize..][..w as usize];
    // Lines `out` up with the target for the vector copy.
    let lead = area.x0 as usize & 7;
    let mut row = kernels::Line::new();
    let row = &mut row.0;
    // One row between the picture's `vi` and the next, spread out over the
    // screen's `x0..x1`.
    let mut widen = |vi: i32, vf: u32, out: &mut kernels::Line, x0: i32, x1: i32| {
        // In whole vectors, as far as there are any.
        let first = (at(x0) >> 16).clamp(0, w - 1) as usize & !7;
        let last = (((at(x1 - 1) >> 16) + 2).max(1) as usize).next_multiple_of(8).min(w as usize);
        let inner = first + PAD..last + PAD;
        kernels::copy(&mut row[inner.clone()], &line(vi)[first..last]);
        if vf > 0 {
            blend_pixels(&mut row[inner], &line(vi + 1)[first..last], vf);
        }
        let (left_end, right_end) = (row[first + PAD], row[last + PAD - 1]);
        row[first + PAD - 4..first + PAD].fill(left_end);
        row[last + PAD..last + PAD + 4].fill(right_end);
        let from = lead + (x0 - area.x0) as usize;
        let u = at(x0) + ((PAD as i32) << 16);
        debug_assert!(u >= 0 && ((u + (x1 - 1 - x0) * step) >> 16) + 1 < row.len() as i32);
        // `x0..x1` maps to the picture give or take one screen pixel, which
        // the padding covers.
        unsafe { kernels::resample(&mut out.0[from..from + (x1 - x0) as usize], row.as_ptr(), u, step) };
    };
    let mut out = kernels::Line::new();
    // Larger than it is, many rows come from the same two. Those are widened
    // once, and only the blend between them is done for every row.
    let grows = size > w * 16;
    let mut wide = [kernels::Line::new(), kernels::Line::new()];
    let mut holds = [-1; 2];
    let (left, right) = (((cx - half) >> 4).max(area.x0), (((cx + half) >> 4) + 1).min(area.x1));

    for y in area.y0..area.y1 {
        let reach = Reach::new(cx, y * 16 + 8 - cy, half);
        let (x0, x1) = reach.touched();
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if x0 >= x1 {
            continue;
        }
        let v = origin(cy, y).clamp(0, (h - 1) << 16);
        let (vi, vf) = (v >> 16, v as u32 >> 11 & 31);
        let span = lead + (x0 - area.x0) as usize..lead + (x1 - area.x0) as usize;
        if grows {
            for i in [vi, (vi + 1).min(h - 1)] {
                let slot = i as usize & 1;
                if holds[slot] != i {
                    widen(i, 0, &mut wide[slot], left, right);
                    holds[slot] = i;
                }
            }
            kernels::copy(&mut out.0[span.clone()], &wide[vi as usize & 1].0[span.clone()]);
            if vf > 0 && vi + 1 < h {
                blend_pixels(&mut out.0[span.clone()], &wide[(vi as usize + 1) & 1].0[span], vf);
            }
        } else {
            widen(vi, vf, &mut out, x0, x1);
        }

        let dst = t.row(y, area.x0, area.x1);
        let (from, to) = reach.split(x0, x1, |x, cover| {
            let i = (x - area.x0) as usize;
            dst[i] = mix(dst[i], out.0[lead + i], cover * a >> 5);
        });
        let (from, to) = ((from - area.x0) as usize, (to - area.x0) as usize);
        blend_pixels(&mut dst[from..to], &out.0[lead + from..lead + to], a);
    }
}

/// Ink for each of the 16 coverage levels, multiplied out once: how much of
/// what's there stays, and what's added.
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
fn small_text(t: &mut Target, area: Rect, c: &Cmd, x: i32, y: i32, zoom: i32, s: &str, a: u32) {
    let Some(font) = c.font else { return };
    if zoom < 16 {
        return;
    }
    let inks = inks(c.color, a);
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
                shrink_large(out, &row, from, step, c.color, a, &inks);
            } else {
                shrink(out, &row, from, step, &inks);
            }
        }
    }
}

/// The same, with a quick way past eight pixels of nothing or of all ink.
#[inline(never)]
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
fn text(t: &mut Target, area: Rect, c: &Cmd, x: i32, y: i32, s: &str, a: u32) {
    let Some(font) = c.font else { return };
    let inks = inks(c.color, a);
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
                large(row, src, sx, c.color, a, &inks);
                continue;
            }
            for p in row {
                let level = (src[sx >> 1] >> ((sx & 1) * 4) & 15) as usize;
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
                    let level = src[(sx + i) >> 1] >> (((sx + i) & 1) * 4) & 15;
                    let (keep, add) = inks[level as usize];
                    *p = unspread((spread(*p) * keep + add) >> 5);
                    i += 1;
                }
            }
        }
    }
}

#[inline(never)]
fn stroke(t: &mut Target, area: Rect, arc: &Arc, color: u16, a: u32) {
    let (outer, inner) = (Disc::new(arc.outer), Disc::new(arc.inner));
    let cap_r = (arc.outer - arc.inner) / 2;
    let cap = Disc::new(cap_r);
    let mid = arc.inner + cap_r;
    let whole = arc.sweep >= 65536;
    let (sx, sy) = trig::direction(arc.start);
    let (ex, ey) = trig::direction(arc.start.wrapping_add(arc.sweep as u16));
    let at_mid = |v: i32| v * mid >> 14;
    let ends = [(at_mid(sx), at_mid(sy)), (at_mid(ex), at_mid(ey))];
    // Q9 keeps the cross products in 32 bits.
    let (sx, sy, ex, ey) = (sx >> 5, sy >> 5, ex >> 5, ey >> 5);
    let reach = (arc.outer >> 4) + 1;
    let hole = (arc.inner >> 4) - 1;
    let (mid_x, mid_y) = (W / 2 + arc.aside.0, H / 2 + arc.aside.1);
    let ink = spread(color);

    // Squared distances to the edges at a row, in pixels: the outermost and
    // innermost it can touch, and where it's all ring with no edge.
    let far2 = |dist: i32| reach * reach - dist * dist;
    let near2 = |dist: i32| if dist < hole { hole * hole - dist * dist } else { 0 };
    let (full_in, full_out) = ((arc.inner >> 4) + 2, (arc.outer >> 4) - 1);
    let full2 = |r: i32, dist: i32| r * r - dist * dist;
    let first = (area.y0 * 16 + 8 - mid_y * 16).abs() >> 4;
    let mut far_root = Root::new(far2(first));
    let mut near_root = Root::new(near2(first + 1));
    let mut in_root = Root::new(full2(full_in, first));
    let mut out_root = Root::new(full2(full_out, first + 1));

    for y in area.y0..area.y1 {
        let dy = y * 16 + 8 - mid_y * 16;
        let dist = dy.abs() >> 4;
        if dist > reach {
            continue;
        }
        let far = far_root.of(far2(dist)) + 1;
        let near = near_root.of(near2(dist + 1));
        let dy2 = dy * dy;
        let solid = (in_root.of(full2(full_in, dist)) + 1, out_root.of(full2(full_out, dist + 1)));

        for right in [false, true] {
            let half = |(near, far): (i32, i32)| {
                let (x0, x1) = if right { (mid_x + near, mid_x + far) } else { (mid_x - far, mid_x - near) };
                (x0.max(area.x0), x1.min(area.x1))
            };
            let (x0, x1) = half((near, far));
            if x0 >= x1 {
                continue;
            }
            let across = |x: i32| x * 16 + 8 - mid_x * 16;
            let after_start = |dx: i32| sx * dy - sy * dx >= 0;
            let before_end = |dx: i32| dx * ey - dy * ex >= 0;
            let narrow = arc.sweep <= 32768;
            // Each side of the wedge is a straight line, so what holds at both
            // ends of a run holds all along it.
            let all = |side: &dyn Fn(i32) -> bool| side(across(x0)) && side(across(x1 - 1));
            let in_wedge = whole
                || if narrow {
                    all(&after_start) && all(&before_end)
                } else {
                    all(&after_start) || all(&before_end)
                };
            let mut edge = |x0: i32, x1: i32| {
                let mut dx = across(x0);
                if in_wedge {
                    for p in t.row(y, x0, x1) {
                        let d2 = dx * dx + dy2;
                        let cover = outer.cover(d2) - inner.cover(d2);
                        if cover > 0 {
                            *p = mix_spread(*p, ink, cover as u32 * a >> 5);
                        }
                        dx += 16;
                    }
                    return;
                }
                for p in t.row(y, x0, x1) {
                    let d2 = dx * dx + dy2;
                    let mut cover = outer.cover(d2) - inner.cover(d2);
                    if cover > 0 {
                        let inside = if narrow {
                            after_start(dx) && before_end(dx)
                        } else {
                            after_start(dx) || before_end(dx)
                        };
                        if !inside {
                            let near = |(cx, cy): (i32, i32)| {
                                let (ox, oy) = (dx - cx, dy - cy);
                                if ox.abs().max(oy.abs()) > cap_r + 16 { 0 } else { cap.cover(ox * ox + oy * oy) }
                            };
                            cover = near(ends[0]).max(near(ends[1]));
                        }
                    }
                    if cover > 0 {
                        *p = mix_spread(*p, ink, cover as u32 * a >> 5);
                    }
                    dx += 16;
                }
            };
            let (s0, s1) = if solid.1 - solid.0 >= 8 { half(solid) } else { (0, 0) };
            if in_wedge && s1 - s0 >= 8 {
                edge(x0, s0);
                edge(s1, x1);
                blend_color(t.row(y, s0, s1), color, a);
            } else {
                edge(x0, x1);
            }
        }
    }
}
