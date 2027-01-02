//! The shape of a cover or an app, in one color or as a picture's outline. Its
//! middle and its width are in 1/16 px.

use crate::{Rect, W};
use crate::kernels::{self, Line, blend_color, blend_pixels, mix};
use crate::list::{Cut, Image};
use crate::shape::photo::{Across, Front};
use crate::tile::Target;

pub fn bounds(cx: i32, cy: i32, size: i32) -> Rect {
    let h = size / 2;
    Rect { x0: (cx - h) >> 4, y0: (cy - h) >> 4, x1: ((cx + h) >> 4) + 1, y1: ((cy + h) >> 4) + 1 }
}

/// A box that's all inside of it, as its corners are this far from square.
pub fn inside(round: bool, cx: i32, cy: i32, size: i32) -> Rect {
    let r = size * if round { 22 } else { 27 } / 64;
    Rect { x0: ((cx - r) >> 4) + 1, y0: ((cy - r) >> 4) + 1, x1: (cx + r) >> 4, y1: (cy + r) >> 4 }
}

/// How far across an outline reaches at each depth from its top, as Q14 of its
/// half width. 1024 steps, then the last one twice.
pub type Outline = [u16; 1026];

/// The one of a cover.
pub static SQUIRCLE: Outline = outline(5);
pub static DISC: Outline = outline(2);

/// |x|^n + |y|^n = 1
const fn outline(n: u32) -> Outline {
    let mut t = [0; 1026];
    let mut i = 0;
    while i < t.len() {
        let depth = if i < 1024 { i as u128 } else { 1024 };
        let left = (1u128 << 14).pow(n) - ((1024 - depth) << 4).pow(n);
        let mut w = 0u128;
        let mut bit = 1 << 14;
        while bit > 0 {
            if (w + bit).pow(n) <= left {
                w += bit;
            }
            bit >>= 1;
        }
        t[i] = w as u16;
        i += 1;
    }
    t
}

fn outlined(round: bool) -> &'static Outline {
    if round { &DISC } else { &SQUIRCLE }
}

/// One row of pixels through an outline: how far it reaches either way from
/// the middle at four heights in the row, in 1/16 px.
pub struct Reach {
    cx: i32,
    at: [i32; 4],
    least: i32,
    most: i32,
}

impl Reach {
    /// `dy` is from the middle of the outline to the middle of the row, and
    /// `half` its half width, in 1/16 px.
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    pub fn new(outline: &Outline, cx: i32, dy: i32, half: i32) -> Reach {
        let inv = (1 << 22) / half;
        let mut at = [-16; 4];
        let (mut least, mut most) = (i32::MAX, i32::MIN);
        for (w, sub) in at.iter_mut().zip([-6, -2, 2, 6]) {
            let depth = half - (dy + sub).abs();
            if depth > 0 {
                let t = (depth * inv >> 8).min(1024 << 4);
                let (a, b) = (outline[t as usize >> 4] as i32, outline[(t as usize >> 4) + 1] as i32);
                *w = (a + ((b - a) * (t & 15) >> 4)) * half >> 14;
            }
            least = least.min(*w);
            most = most.max(*w);
        }
        Reach { cx, at, least, most }
    }

    /// The pixels it touches.
    pub fn touched(&self) -> (i32, i32) {
        ((self.cx - self.most) >> 4, (self.cx + self.most + 15) >> 4)
    }

    /// Splits `x0..x1` into partly covered pixels, passed to `edge` with how
    /// much of 32, and the solid run between them, which is returned.
    pub fn split(&self, x0: i32, x1: i32, mut edge: impl FnMut(i32, u32)) -> (i32, i32) {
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

/// Row `y` of what fills the screen, or the disc it's cut to. `line` starts at
/// the left of the screen.
#[inline(always)]
pub fn lay(t: &mut Target, area: Rect, y: i32, line: &Line, cut: Option<Cut>, a: u32) {
    let out = t.row(y, area.x0, area.x1);
    let line = &line.0[area.x0 as usize..area.x1 as usize];
    let Some(Cut { cx, cy, size }) = cut else { return blend_pixels(out, line, a) };
    let reach = Reach::new(&DISC, cx, y * 16 + 8 - cy, size / 2);
    let (x0, x1) = reach.touched();
    let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
    if x0 >= x1 {
        return;
    }
    let (from, to) = reach.split(x0, x1, |x, cover| {
        let i = (x - area.x0) as usize;
        out[i] = mix(out[i], line[i], cover * a >> 5);
    });
    let inside = (from - area.x0) as usize..(to - area.x0) as usize;
    blend_pixels(&mut out[inside.clone()], &line[inside], a);
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn draw(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, round: bool, color: u16, a: u32) {
    let outline = outlined(round);
    for y in area.y0..area.y1 {
        let reach = Reach::new(outline, cx, y * 16 + 8 - cy, size / 2);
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

/// A picture at its own size, from `x` and `y` in px.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn picture(t: &mut Target, area: Rect, x: i32, y: i32, image: Image, a: u32) {
    let (w, h) = (image.w as i32, image.h as i32);
    let px = image.px;
    let outline = outlined(image.round);
    for row_y in area.y0..area.y1 {
        let src = &px[((row_y - y) * w) as usize..][..w as usize];
        let reach = Reach::new(outline, x * 16 + w * 8, (row_y - y) * 16 + 8 - h * 8, w * 8);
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

/// A row of it, from `first` on, `part` of 32 on its way to the next one.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn between(image: &Image, y: i32, part: u32, first: usize, out: &mut [u16]) {
    let ((w, h), n) = ((image.w as i32, image.h as i32), out.len());
    let line = |i: i32| &image.px[(i.min(h - 1) * w) as usize + first..][..n];
    kernels::between(out, line(y), line(y + 1), part);
}

/// Copies of the outermost pixel on either side, for the blend to run into.
/// Enough for shrinking to a sixth.
const PAD: usize = 8;

/// Spreads rows of a picture out over the screen, from `start` on.
struct Wider<'a> {
    image: &'a Image,
    w: i32,
    /// Where `start` is in the picture, and each pixel after it, 16.16.
    u0: i32,
    step: i32,
    start: i32,
    lead: usize,
    across: kernels::Across,
    row: kernels::Line,
    pairs: kernels::Pairs,
}

impl Wider<'_> {
    /// The one between the picture's `vi` and the next, on the screen's `x0..x1`.
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    fn put(&mut self, out: &mut kernels::Line, vi: i32, vf: u32, x0: i32, x1: i32) {
        let (row, w) = (&mut self.row.0, self.w);
        let at = |x: i32| self.u0 + (x - self.start) * self.step;
        // In whole vectors, as far as there are any.
        let first = (at(x0) >> 16).clamp(0, w - 1) as usize & !7;
        let last = (((at(x1 - 1) >> 16) + 2).max(1) as usize).next_multiple_of(8).min(w as usize);
        between(self.image, vi, vf, first, &mut row[first + PAD..last + PAD]);
        let (left_end, right_end) = (row[first + PAD], row[last + PAD - 1]);
        row[first + PAD - 4..first + PAD].fill(left_end);
        row[last + PAD..last + PAD + 4].fill(right_end);
        let on = |x: i32| self.lead + (x - self.start) as usize;
        let to = on(x0) / 8..on(x1).div_ceil(8);
        // `x0..x1` maps to the picture give or take one screen pixel, which
        // the padding covers.
        let of = (first + PAD) / 8 - 1..(last + PAD).div_ceil(8) + 1;
        kernels::resample(out, to, &self.row, of, &self.across, &mut self.pairs);
    }
}

/// Bilinear, for pictures caught between sizes or between pixels. All of it, or
/// what's in `front` in one that's like the screen.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn scaled(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, image: &Image, front: Option<&Front>, a: u32) {
    const MAX: usize = 360;
    let (w, h) = (image.w as i32, image.h as i32);
    if w as usize > MAX || size * 6 < w * 16 {
        return;
    }
    let outline = outlined(image.round);
    // Source pixels per screen pixel, 16.16.
    let step = (w << 20) / size;
    let half = size / 2;
    let origin = |c: i32, p: i32| (((p * 16 + 8 - (c - half)) as i64 * step as i64) >> 4) as i32 - 32768;
    let u0 = origin(cx, area.x0);
    let at = |x: i32| u0 + (x - area.x0) * step;
    // Lines `out` up with the target for the vector copy.
    let lead = area.x0 as usize & 7;
    let mut wider = Wider { image, w, u0, step, start: area.x0, lead, across: kernels::Across::new(), row: kernels::Line::new(), pairs: kernels::Pairs::new() };
    wider.across.put(u0 - lead as i32 * step + ((PAD as i32) << 16), step, (lead + area.w() as usize).div_ceil(8));
    let mut out = kernels::Line::new();
    // Larger than it is, many rows come from the same two. Those are widened
    // once, and only the blend between them is done for every row.
    let grows = size > w * 16;
    let mut wide = grows.then(|| [kernels::Line::new(), kernels::Line::new()]);
    let mut holds = [-1; 2];
    let (left, right) = (((cx - half) >> 4).max(area.x0), (((cx + half) >> 4) + 1).min(area.x1));

    for y in area.y0..area.y1 {
        let reach = Reach::new(outline, cx, y * 16 + 8 - cy, half);
        let (x0, x1) = reach.touched();
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if x0 >= x1 {
            continue;
        }
        let v = origin(cy, y).clamp(0, (h - 1) << 16);
        let (vi, vf) = (v >> 16, v as u32 >> 11 & 31);
        let mut across = None;
        if let Some(front) = front {
            // Twice as fine in it as in a picture half as wide.
            let fine = W / w;
            across = Across::new(front, (v >> 16) * fine, (at(x0) + 32768) * fine, step * fine);
            if across.is_none() {
                continue;
            }
        }
        let span = lead + (x0 - area.x0) as usize..lead + (x1 - area.x0) as usize;
        if let Some(wide) = &mut wide {
            for i in [vi, (vi + 1).min(h - 1)] {
                let slot = i as usize & 1;
                if holds[slot] != i {
                    wider.put(&mut wide[slot], i, 0, left, right);
                    holds[slot] = i;
                }
            }
            let part = if vi + 1 < h { vf } else { 0 };
            kernels::between(&mut out.0[span.clone()], &wide[vi as usize & 1].0[span.clone()], &wide[(vi as usize + 1) & 1].0[span], part);
        } else {
            wider.put(&mut out, vi, vf, x0, x1);
        }

        let dst = t.row(y, area.x0, area.x1);
        if let Some(across) = across {
            let (from, to) = ((x0 - area.x0) as usize, (x1 - area.x0) as usize);
            across.put(&mut dst[from..to], &out.0[lead + from..lead + to], a);
            continue;
        }
        let (from, to) = reach.split(x0, x1, |x, cover| {
            let i = (x - area.x0) as usize;
            dst[i] = mix(dst[i], out.0[lead + i], cover * a >> 5);
        });
        let (from, to) = ((from - area.x0) as usize, (to - area.x0) as usize);
        blend_pixels(&mut dst[from..to], &out.0[lead + from..lead + to], a);
    }
}
