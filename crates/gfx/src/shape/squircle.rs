//! The shape of an app icon, in one color or as a picture's outline. Its middle
//! and its width are in 1/16 px.

use crate::{BAYER, H, Rect, W, rgb};
use crate::kernels::{self, blend_color, blend_pixels, mix};
use crate::list::Image;
use crate::shape::photo::{Across, Front};
use crate::shape::sky::{self, Sky};
use crate::tile::Target;

pub fn bounds(cx: i32, cy: i32, size: i32) -> Rect {
    let h = size / 2;
    Rect { x0: (cx - h) >> 4, y0: (cy - h) >> 4, x1: ((cx + h) >> 4) + 1, y1: ((cy + h) >> 4) + 1 }
}

/// A box that's all inside a squircle, whose corners are this far from square.
pub fn inside(cx: i32, cy: i32, size: i32) -> Rect {
    let r = size * 27 / 64;
    Rect { x0: ((cx - r) >> 4) + 1, y0: ((cy - r) >> 4) + 1, x1: (cx + r) >> 4, y1: (cy + r) >> 4 }
}

/// How far across an outline reaches at each depth from its top, as Q14 of its
/// half width. 1024 steps, then the last one twice.
type Outline = [u16; 1026];

/// The one of an iOS app icon.
static SQUIRCLE: Outline = outline(5);
static DISC: Outline = outline(2);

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

fn outline_of(image: &Image) -> &'static Outline {
    if image.round { &DISC } else { &SQUIRCLE }
}

/// One row of pixels through an outline: how far it reaches either way from
/// the middle at four heights in the row, in 1/16 px.
struct Reach {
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
    fn new(outline: &Outline, cx: i32, dy: i32, half: i32) -> Reach {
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
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, color: u16, a: u32) {
    for y in area.y0..area.y1 {
        let reach = Reach::new(&SQUIRCLE, cx, y * 16 + 8 - cy, size / 2);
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

/// Light behind frosted glass, strongest a little above the middle. Both are
/// `0xRRGGBB`, so it can fade in finer steps than the screen has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shine {
    pub core: u32,
    pub edge: u32,
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn shine(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, shine: Shine, a: u32) {
    // From the edge to the core, by how near it is, and some more of both.
    const STEPS: i32 = 64;
    const MORE: i32 = STEPS / 2;
    let mut colors = [0; (STEPS + 2 * MORE) as usize];
    let part = |shift: u32| ((shine.core >> shift & 255) as i32, (shine.edge >> shift & 255) as i32);
    let parts = [part(16), part(8), part(0)];
    for (i, color) in (-MORE..).zip(&mut colors) {
        let near = i.clamp(0, STEPS);
        let [r, g, b] = parts.map(|(core, edge)| (edge + ((core - edge) * near * near >> 12)) as u32);
        *color = rgb(r << 16 | g << 8 | b);
    }
    // Dithered as far as from one color the screen has to the next.
    let far = parts.iter().map(|(core, edge)| (core - edge).abs()).max().unwrap_or(0);
    let apart = (STEPS * 8 / far.max(1)).clamp(1, 2 * MORE);
    let reach = size * 11 / 16 >> 4;
    let inv = (STEPS << 16) / (reach * reach).max(1);
    let (mx, my) = (cx >> 4, (cy - size / 9) >> 4);
    let mut row = kernels::Line::new();
    let row = &mut row.0;
    for y in area.y0..area.y1 {
        let outline = Reach::new(&SQUIRCLE, cx, y * 16 + 8 - cy, size / 2);
        let (x0, x1) = outline.touched();
        let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
        if x0 >= x1 {
            continue;
        }
        let dots = BAYER[y as usize & 3].map(|d| ((d as i32 * 2 - 15) * apart << 11) + (MORE << 16));
        // Four at a time from the same column always, whatever part is drawn.
        let lead = x0 & !3;
        let (dx, dy) = (lead - mx, y - my);
        let mut near = (STEPS << 16) - (dx * dx + dy * dy) * inv;
        // How much less near the next four are changes evenly.
        let mut step = (8 * dx + 16) * inv;
        let row = &mut row[..((x1 - lead) as usize).next_multiple_of(4)];
        for four in row.as_chunks_mut().0 {
            let at = near.max(0);
            let color = |dot: i32| colors[(at + dot >> 16) as usize & (colors.len() - 1)];
            *four = [color(dots[0]), color(dots[1]), color(dots[2]), color(dots[3])];
            near -= step;
            step += 32 * inv;
        }
        let dst = t.row(y, area.x0, area.x1);
        let (from, to) = outline.split(x0, x1, |x, cover| {
            let p = &mut dst[(x - area.x0) as usize];
            *p = mix(*p, row[(x - lead) as usize], cover * a >> 5);
        });
        let dst = &mut dst[(from - area.x0) as usize..(to - area.x0) as usize];
        blend_pixels(dst, &row[(from - lead) as usize..(to - lead) as usize], a);
    }
}

/// A picture at its own size, from `x` and `y` in px.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn picture(t: &mut Target, area: Rect, x: i32, y: i32, image: Image, a: u32) {
    let (w, h) = (image.w as i32, image.h as i32);
    let px = image.px;
    let outline = outline_of(&image);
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

/// What `scaled` can draw.
pub enum Source {
    Image(Image),
    Sky(Sky),
}

impl Source {
    fn sides(&self) -> (i32, i32) {
        match self {
            Source::Image(image) => (image.w as i32, image.h as i32),
            Source::Sky(_) => (W, H),
        }
    }

    /// A row of it, from `first` on, `part` of 32 on its way to the next one.
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    fn row(&self, y: i32, part: u32, first: usize, out: &mut [u16]) {
        match self {
            Source::Image(image) => {
                let ((w, h), n) = (self.sides(), out.len());
                let line = |i: i32| &image.px[(i.min(h - 1) * w) as usize + first..][..n];
                kernels::copy(out, line(y));
                if part > 0 {
                    blend_pixels(out, line(y + 1), part);
                }
            }
            Source::Sky(sky) => {
                // Soft enough for the nearest row to do.
                let y = (y + (part > 15) as i32).min(H - 1);
                let area = Rect::sized(first as i32, y, out.len() as i32, 1);
                sky::draw(&mut Target::new(out, area), area, sky, (0, 32), 32);
            }
        }
    }
}

/// Copies of the outermost pixel on either side, for the blend to run into.
/// Enough for shrinking to a sixth.
const PAD: usize = 8;

/// Spreads rows of a picture out over the screen, from `start` on.
struct Wider<'a> {
    image: &'a Source,
    w: i32,
    /// Where `start` is in the picture, and each pixel after it, 16.16.
    u0: i32,
    step: i32,
    start: i32,
    lead: usize,
    row: kernels::Line,
}

impl Wider<'_> {
    /// The one between the picture's `vi` and the next, on the screen's `x0..x1`.
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    fn put(&mut self, out: &mut kernels::Line, vi: i32, vf: u32, x0: i32, x1: i32) {
        let (row, w, step) = (&mut self.row.0, self.w, self.step);
        let at = |x: i32| self.u0 + (x - self.start) * step;
        // In whole vectors, as far as there are any.
        let first = (at(x0) >> 16).clamp(0, w - 1) as usize & !7;
        let last = (((at(x1 - 1) >> 16) + 2).max(1) as usize).next_multiple_of(8).min(w as usize);
        self.image.row(vi, vf, first, &mut row[first + PAD..last + PAD]);
        let (left_end, right_end) = (row[first + PAD], row[last + PAD - 1]);
        row[first + PAD - 4..first + PAD].fill(left_end);
        row[last + PAD..last + PAD + 4].fill(right_end);
        let from = self.lead + (x0 - self.start) as usize;
        let u = at(x0) + ((PAD as i32) << 16);
        debug_assert!(u >= 0 && ((u + (x1 - 1 - x0) * step) >> 16) + 1 < row.len() as i32);
        // `x0..x1` maps to the picture give or take one screen pixel, which
        // the padding covers.
        unsafe { kernels::resample(&mut out.0[from..from + (x1 - x0) as usize], row.as_ptr(), u, step) };
    }
}

/// Bilinear, for pictures caught between sizes or between pixels. All of it, or
/// what's in `front` in one that's like the screen.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
#[allow(clippy::too_many_arguments)]
pub fn scaled(t: &mut Target, area: Rect, cx: i32, cy: i32, size: i32, image: &Source, front: Option<&Front>, a: u32) {
    const MAX: usize = 360;
    let (w, h) = image.sides();
    if w as usize > MAX || size * 6 < w * 16 {
        return;
    }
    let outline = match image {
        Source::Image(image) => outline_of(image),
        Source::Sky(_) => &SQUIRCLE,
    };
    // Source pixels per screen pixel, 16.16.
    let step = (w << 20) / size;
    let half = size / 2;
    let origin = |c: i32, p: i32| (((p * 16 + 8 - (c - half)) as i64 * step as i64) >> 4) as i32 - 32768;
    let u0 = origin(cx, area.x0);
    let at = |x: i32| u0 + (x - area.x0) * step;
    // Lines `out` up with the target for the vector copy.
    let lead = area.x0 as usize & 7;
    let mut wider = Wider { image, w, u0, step, start: area.x0, lead, row: kernels::Line::new() };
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
            kernels::copy(&mut out.0[span.clone()], &wide[vi as usize & 1].0[span.clone()]);
            if vf > 0 && vi + 1 < h {
                blend_pixels(&mut out.0[span.clone()], &wide[(vi as usize + 1) & 1].0[span], vf);
            }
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
