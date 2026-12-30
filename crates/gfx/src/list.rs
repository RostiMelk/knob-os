//! What to draw this frame. Apps rebuild the whole list every frame; the
//! engine compares it with the last one, so nobody ever has to say what
//! changed.

use crate::font::Font;
use crate::effects::tinted;
use crate::swarm::Swarm;
use crate::{H, Rect, W, trig};

#[derive(Clone, Copy)]
pub struct Image {
    pub w: u16,
    pub h: u16,
    /// Native-endian RGB565.
    pub px: &'static [u8],
}

impl Image {
    pub const fn new(w: u16, h: u16, px: &'static [u8]) -> Image {
        Image { w, h, px }
    }

    /// Pixels as `u16`. Assets are baked aligned; anything else is a bug.
    pub(crate) fn pixels(&self) -> &'static [u16] {
        let (head, px, _) = unsafe { self.px.align_to::<u16>() };
        assert!(head.is_empty());
        px
    }
}

impl PartialEq for Image {
    fn eq(&self, o: &Image) -> bool {
        core::ptr::eq(self.px, o.px) && self.w == o.w
    }
}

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

/// A stroke along a circle around the middle of the screen, or `aside` px from
/// there. Radii are 1/16 px, angles are turns (see `trig`); a sweep of 65536 closes the ring.
#[derive(Clone, Copy, PartialEq)]
pub struct Arc {
    pub outer: i32,
    pub inner: i32,
    pub start: u16,
    pub sweep: u32,
    pub aside: (i32, i32),
}

/// The light in the glass rim: where along the bezel it is bright and how far
/// in it reaches. `t` animates it, `energy` (0..=256) is how alive it is.
#[derive(Clone, Copy, PartialEq)]
pub struct Rim {
    pub t: u32,
    pub energy: u16,
    pub palette: u8,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    Fill { rect: Rect, color: u16 },
    Round { rect: Rect, radius: i32, color: u16 },
    /// The shape of an app icon, in one color. Same units as `Scaled`.
    Squircle { cx: i32, cy: i32, size: i32, color: u16 },
    /// All of the screen, 1:1.
    Scene { image: Image },
    /// Drawn 1:1, cut to a squircle.
    Picture { x: i32, y: i32, image: Image },
    /// Drawn `size` px wide around a center given in 1/16 px.
    Scaled { cx: i32, cy: i32, size: i32, image: Image },
    /// `zoom` is in 1/256. If that isn't its own size, `x` and `y` are 1/16 px.
    Text { x: i32, y: i32, zoom: i32, font_id: usize, hash: u32, at: u16, len: u16 },
    Arc { arc: Arc, color: u16 },
    /// A straight line with round ends, everything in 1/16 px.
    Bar { from: (i32, i32), to: (i32, i32), width: i32, color: u16 },
    Swarm(Swarm),
    /// `dot` px for each of its dots.
    Code { x: i32, y: i32, dot: i32, code: &'static Code, color: u16 },
    Rim(Rim),
    /// Frosted glass from `edge` down, or from the top down to it if it `hangs`,
    /// blurring whatever is under it. `light` of 32 comes through.
    Frost { edge: i32, hangs: bool, radius: i32, light: i32 },
}

#[derive(Clone, Copy)]
pub struct Cmd {
    pub shape: Shape,
    pub color: u16,
    /// 0..=32.
    pub alpha: u8,
    pub bounds: Rect,
    pub font: Option<Font>,
}

impl PartialEq for Cmd {
    fn eq(&self, o: &Cmd) -> bool {
        if self.alpha != o.alpha || self.color != o.color || self.bounds != o.bounds {
            return false;
        }
        match (self.shape, o.shape) {
            // Where the characters are stored doesn't matter, what they say does.
            (
                Shape::Text { x, y, zoom, font_id, hash, len, .. },
                Shape::Text { x: x2, y: y2, zoom: z2, font_id: f2, hash: h2, len: l2, .. },
            ) => (x, y, zoom, font_id, hash, len) == (x2, y2, z2, f2, h2, l2),
            (a, b) => a == b,
        }
    }
}

pub const MAX_CMDS: usize = 160;
const MAX_TEXT: usize = 1024;

const EMPTY: Cmd = Cmd {
    shape: Shape::Fill { rect: Rect::EMPTY, color: 0 },
    color: 0,
    alpha: 0,
    bounds: Rect::EMPTY,
    font: None,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct List {
    cmds: [Cmd; MAX_CMDS],
    len: usize,
    text: [u8; MAX_TEXT],
    text_len: usize,
    /// Applied to everything pushed, for fading a whole layer.
    pub alpha: u8,
    /// Added to every position, for sliding a whole layer.
    pub offset: (i32, i32),
    /// After that, for a whole layer drawn smaller.
    pub zoom: Zoom,
}

/// The whole screen, `size` of 256 as large, its middle at `x` and `y` in 1/16
/// px. Nothing shows outside of it. The rim is left out, and glass can't be zoomed.
#[derive(Clone, Copy, PartialEq)]
pub struct Zoom {
    pub size: i32,
    pub x: i32,
    pub y: i32,
}

impl Zoom {
    pub const NONE: Zoom = Zoom { size: 256, x: W * 8, y: H * 8 };

    /// Where a place on the screen goes, all in 1/16 px.
    fn place(&self, x: i32, y: i32) -> (i32, i32) {
        (self.x + ((x - W * 8) * self.size >> 8), self.y + ((y - H * 8) * self.size >> 8))
    }

    fn rect(&self, r: Rect) -> Rect {
        let ((x0, y0), (x1, y1)) = (self.place(r.x0 * 16, r.y0 * 16), self.place(r.x1 * 16, r.y1 * 16));
        Rect { x0: (x0 + 8) >> 4, y0: (y0 + 8) >> 4, x1: (x1 + 8) >> 4, y1: (y1 + 8) >> 4 }
    }
}

impl List {
    pub const fn new() -> List {
        List {
            cmds: [EMPTY; MAX_CMDS],
            len: 0,
            text: [0; MAX_TEXT],
            text_len: 0,
            alpha: 32,
            offset: (0, 0),
            zoom: Zoom::NONE,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.text_len = 0;
        self.alpha = 32;
        self.offset = (0, 0);
        self.zoom = Zoom::NONE;
    }

    pub fn cmds(&self) -> &[Cmd] {
        &self.cmds[..self.len]
    }

    pub(crate) fn text(&self, at: u16, len: u16) -> &str {
        let bytes = &self.text[at as usize..(at + len) as usize];
        // Copied from a `&str` in `text_at`, whole characters only.
        unsafe { core::str::from_utf8_unchecked(bytes) }
    }

    fn push(&mut self, shape: Shape, color: u16, alpha: u32, bounds: Rect, font: Option<Font>) {
        let alpha = (alpha.min(32) * self.alpha as u32 + 16) / 32;
        let bounds = bounds.intersect(self.zoom.rect(Rect::SCREEN)).intersect(Rect::SCREEN);
        // Frost waiting below the screen stays: it's a hint to get ready.
        let waits = matches!(shape, Shape::Frost { .. });
        if alpha == 0 || bounds.is_empty() && !waits || self.len == MAX_CMDS {
            return;
        }
        self.cmds[self.len] = Cmd { shape, color, alpha: alpha as u8, bounds, font };
        self.len += 1;
    }

    pub fn fill(&mut self, rect: Rect, color: u16, alpha: u32) {
        let rect = self.zoom.rect(rect.shift(self.offset.0, self.offset.1));
        self.push(Shape::Fill { rect, color }, color, alpha, rect, None);
    }

    pub fn round(&mut self, rect: Rect, radius: i32, color: u16, alpha: u32) {
        let rect = self.zoom.rect(rect.shift(self.offset.0, self.offset.1));
        let radius = (radius * self.zoom.size >> 8).min((rect.x1 - rect.x0).min(rect.y1 - rect.y0) / 2);
        self.push(Shape::Round { rect, radius, color }, color, alpha, rect, None);
    }

    /// `cx`, `cy` and `size` in 1/16 px, so a gliding picture moves smoothly.
    pub fn scaled(&mut self, cx: i32, cy: i32, size: i32, image: Image, alpha: u32) {
        let (cx, cy) = self.zoom.place(cx + self.offset.0 * 16, cy + self.offset.1 * 16);
        let size = size * self.zoom.size >> 8;
        let full = image.w as i32 * 16;
        if size == full && (cx - full / 2) & 15 == 0 && (cy - full / 2) & 15 == 0 {
            let (x, y) = ((cx - full / 2) >> 4, (cy - full / 2) >> 4);
            let bounds = Rect::sized(x, y, image.w as i32, image.h as i32);
            return self.push(Shape::Picture { x, y, image }, 0, alpha, bounds, None);
        }
        self.push(Shape::Scaled { cx, cy, size, image }, 0, alpha, square(cx, cy, size), None);
    }

    /// A picture as large as the screen.
    pub fn scene(&mut self, image: Image, alpha: u32) {
        assert!((image.w as i32, image.h as i32) == (W, H));
        if self.zoom == Zoom::NONE {
            self.push(Shape::Scene { image }, 0, alpha, Rect::SCREEN, None);
        } else {
            self.scaled(W * 8, H * 8, W * 16, image, alpha);
        }
    }

    /// `from` and `to` are the middles of its round ends, in 1/16 px like the
    /// `width`.
    pub fn bar(&mut self, from: (i32, i32), to: (i32, i32), width: i32, color: u16, alpha: u32) {
        let place = |(x, y): (i32, i32)| self.zoom.place(x + self.offset.0 * 16, y + self.offset.1 * 16);
        let (from, to, width) = (place(from), place(to), width * self.zoom.size >> 8);
        self.push(Shape::Bar { from, to, width, color }, color, alpha, bar_bounds(from, to, width), None);
    }

    /// The shape of an app icon, all in 1/16 px.
    pub fn squircle(&mut self, cx: i32, cy: i32, size: i32, color: u16, alpha: u32) {
        self.push(Shape::Squircle { cx, cy, size, color }, color, alpha, square(cx, cy, size), None);
    }

    pub fn swarm(&mut self, swarm: Swarm, color: u16, alpha: u32) {
        let reach = swarm.r + 3;
        let bounds = Rect::sized(swarm.x - reach, swarm.y - reach, reach * 2, reach * 2);
        self.push(Shape::Swarm(swarm), color, alpha, bounds, None);
    }

    /// The dark dots, without the three squares in the corners. Cameras want
    /// light around it, four dots wide.
    pub fn code(&mut self, x: i32, y: i32, dot: i32, code: &'static Code, color: u16, alpha: u32) {
        let side = code.side as i32 * dot;
        self.push(Shape::Code { x, y, dot, code, color }, color, alpha, Rect::sized(x, y, side, side), None);
    }

    /// `y` is the top of the line. Returns the width drawn.
    pub fn text_at(
        &mut self, x: i32, y: i32, align: Align, font: Font, text: &str, color: u16, alpha: u32,
    ) -> i32 {
        let width = font.measure(text);
        let at = self.text_len;
        if text.is_empty() || at + text.len() > MAX_TEXT {
            return width;
        }
        self.text[at..at + text.len()].copy_from_slice(text.as_bytes());
        self.text_len += text.len();
        let x = x + self.offset.0 - match align {
            Align::Left => 0,
            Align::Center => width / 2,
            Align::Right => width,
        };
        let y = y + self.offset.1;
        let hash = text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        // Side bearings can lean a glyph a little past its box.
        let mut bounds = Rect { x0: x - 3, y0: y, x1: x + width + 3, y1: y + font.line_height() };
        let zoom = self.zoom.size;
        let (x, y) = if self.zoom == Zoom::NONE {
            (x, y)
        } else {
            bounds = self.zoom.rect(bounds).grow(1);
            self.zoom.place(x * 16, y * 16)
        };
        // Moved but not smaller still means 1/16 px.
        let zoom = if self.zoom == Zoom::NONE { 256 } else { zoom.min(255) };
        let shape =
            Shape::Text { x, y, zoom, font_id: font.id(), hash, at: at as u16, len: text.len() as u16 };
        self.push(shape, color, alpha, bounds, Some(font));
        width
    }

    pub fn arc(&mut self, mut arc: Arc, color: u16, alpha: u32) {
        if arc.sweep > 0 {
            arc.aside = (arc.aside.0 + self.offset.0, arc.aside.1 + self.offset.1);
            if self.zoom != Zoom::NONE {
                let (x, y) = self.zoom.place((W / 2 + arc.aside.0) * 16, (H / 2 + arc.aside.1) * 16);
                arc.aside = (((x + 8) >> 4) - W / 2, ((y + 8) >> 4) - H / 2);
                arc.outer = arc.outer * self.zoom.size >> 8;
                arc.inner = arc.inner * self.zoom.size >> 8;
            }
            self.push(Shape::Arc { arc, color }, color, alpha, arc_bounds(&arc, arc.start, arc.sweep), None);
        }
    }

    pub fn rim(&mut self, rim: Rim, alpha: u32) {
        // It's light in the glass itself, not in what moves behind it.
        if self.zoom == Zoom::NONE {
            self.push(Shape::Rim(rim), 0, alpha, Rect::SCREEN, None);
        }
    }

    /// There's one piece of frosted glass at a time, the last one asked for.
    /// It takes a few frames to prepare; see `glass`.
    pub fn frost(&mut self, top: i32, radius: i32, light: i32) {
        self.glazed(Shape::Frost { edge: top, hangs: false, radius, light }, top, H);
    }

    /// The same, from the top of the screen down to `bottom`.
    pub fn frost_above(&mut self, bottom: i32, radius: i32, light: i32) {
        self.glazed(Shape::Frost { edge: bottom, hangs: true, radius, light }, 0, bottom);
    }

    fn glazed(&mut self, shape: Shape, y0: i32, y1: i32) {
        // What was on the one before still needs something under it: the color
        // that glass would have over the plain ground.
        let ground = match self.cmds[..self.len].first() {
            Some(Cmd { shape: Shape::Fill { rect, color }, .. }) if rect.contains(Rect::SCREEN) => *color,
            _ => 0,
        };
        for c in &mut self.cmds[..self.len] {
            let Shape::Frost { edge, hangs, radius, light } = c.shape else { continue };
            if c.bounds.is_empty() {
                *c = EMPTY;
                continue;
            }
            // Its other end is off the screen, corners and all.
            let (y0, y1) = if hangs { (-radius, edge) } else { (edge, H + radius) };
            let color = tinted(ground, light);
            c.shape = Shape::Round { rect: Rect { x0: 0, y0, x1: W, y1 }, radius, color };
            c.color = color;
        }
        self.push(shape, 0, 32, Rect { x0: 0, y0, x1: W, y1 }, None);
    }
}

impl List {
    /// Prepares frosted glass over what's been drawn so far, without showing
    /// it. Until something `waits` for it, that's only done while nothing moves.
    /// Glass that's in use is ready already, and stays.
    pub fn glass(&mut self, light: i32, waits: bool) {
        if !self.cmds().iter().any(|c| matches!(c.shape, Shape::Frost { .. })) {
            self.frost(H, waits as i32, light);
        }
    }
}

impl Default for List {
    fn default() -> Self {
        List::new()
    }
}

fn square(cx: i32, cy: i32, size: i32) -> Rect {
    let h = size / 2;
    Rect { x0: (cx - h) >> 4, y0: (cy - h) >> 4, x1: ((cx + h) >> 4) + 1, y1: ((cy + h) >> 4) + 1 }
}

pub(crate) fn bar_bounds(from: (i32, i32), to: (i32, i32), width: i32) -> Rect {
    let r = width / 2 + 8;
    Rect {
        x0: (from.0.min(to.0) - r) >> 4,
        y0: (from.1.min(to.1) - r) >> 4,
        x1: ((from.0.max(to.0) + r) >> 4) + 1,
        y1: ((from.1.max(to.1) + r) >> 4) + 1,
    }
}

/// The box around part of an arc, round ends included.
pub(crate) fn arc_bounds(arc: &Arc, start: u16, sweep: u32) -> Rect {
    centered_bounds(arc, start, sweep).shift(arc.aside.0, arc.aside.1).intersect(Rect::SCREEN)
}

fn centered_bounds(arc: &Arc, start: u16, sweep: u32) -> Rect {
    if sweep >= 65536 {
        let r = (arc.outer >> 4) + 2;
        return Rect { x0: W / 2 - r, y0: H / 2 - r, x1: W / 2 + r, y1: H / 2 + r };
    }
    let mid = (arc.outer + arc.inner) / 2;
    let pad = ((arc.outer - arc.inner) >> 5) + 2;
    let mut b = Rect { x0: W, y0: H, x1: 0, y1: 0 };
    let mut add = |turn: u16| {
        let (dx, dy) = trig::direction(turn);
        let (x, y) = (W / 2 + (dx * mid >> 18), H / 2 + (dy * mid >> 18));
        b = b.union(Rect { x0: x - pad, y0: y - pad, x1: x + pad + 1, y1: y + pad + 1 });
    };
    add(start);
    add(start.wrapping_add(sweep as u16));
    // The box also reaches every compass point the arc passes.
    let mut quarter = (start as u32 / 16384 + 1) * 16384;
    while quarter < start as u32 + sweep {
        add(quarter as u16);
        quarter += 16384;
    }
    b
}
