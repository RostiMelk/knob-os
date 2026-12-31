//! What to draw this frame. Apps rebuild the whole list every frame; the
//! engine compares it with the last one, so nobody ever has to say what
//! changed.

use crate::font::Font;
use crate::frost::tinted;
use crate::rim::Rim;
use crate::shape::arc::Arc;
use crate::shape::bar::Bar;
use crate::shape::code::{self, Code};
use crate::shape::dial::Dial;
use crate::shape::mark::Mark;
use crate::shape::photo::Photo;
use crate::shape::shade::Shade;
use crate::shape::sky::Sky;
use crate::shape::squircle::{self, Shine};
use crate::shape::swarm::Swarm;
use crate::shape::web::Web;
use crate::{H, Rect, W};

#[derive(Clone, Copy)]
pub struct Image {
    pub w: u16,
    pub h: u16,
    /// RGB565.
    pub px: &'static [u16],
    /// Drawn as a disc, and not in the shape of an app icon.
    pub round: bool,
}

impl Image {
    pub const fn new(w: u16, h: u16, px: &'static [u16]) -> Image {
        Image { w, h, px, round: false }
    }

    /// The same one, as people are shown.
    pub const fn round(self) -> Image {
        Image { round: true, ..self }
    }
}

impl PartialEq for Image {
    fn eq(&self, o: &Image) -> bool {
        core::ptr::eq(self.px, o.px) && (self.w, self.round) == (o.w, o.round)
    }
}

/// To tell whether something is still the same without keeping all of it.
pub(crate) fn hash(of: impl Iterator<Item = u32>) -> u32 {
    of.fold(0x811c_9dc5, |h, v| (h ^ v).wrapping_mul(0x0100_0193))
}

/// Text somewhere in a list.
#[derive(Clone, Copy)]
pub struct Words {
    pub font: Font,
    pub hash: u32,
    at: u16,
    len: u16,
}

impl PartialEq for Words {
    fn eq(&self, o: &Words) -> bool {
        // Where the characters are doesn't matter, what they say does.
        (self.font, self.hash, self.len) == (o.font, o.hash, o.len)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    Fill { rect: Rect },
    Round { rect: Rect, radius: i32 },
    /// The shape of an app icon, in one color. In 1/16 px.
    Squircle { cx: i32, cy: i32, size: i32 },
    Shine { cx: i32, cy: i32, size: i32, shine: Shine },
    /// All of the screen, over one color that shows through if it isn't there
    /// entirely.
    Sky { sky: Sky, over: u16, part: u8 },
    SmallSky { cx: i32, cy: i32, size: i32, sky: Sky },
    /// All of the screen or, in 1/16 px, a disc of `r` around `at`. It fades from
    /// the color it's over, if that's all there is.
    Shade { shade: Shade, at: (i32, i32), r: Option<i32>, over: Option<u16> },
    /// All in 1/16 px, but `zoom` in 1/256. The width is before that.
    Mark { x: i32, y: i32, zoom: i32, width: i32, mark: Mark },
    Dial { at: (i32, i32), zoom: i32, dial: Dial },
    /// Drawn 1:1, cut to a squircle.
    Picture { x: i32, y: i32, image: Image },
    /// As wide as `size`, all in 1/16 px. If `front`, just that part of it.
    Photo { cx: i32, cy: i32, size: i32, photo: &'static Photo, front: bool },
    /// The same at any size, in 1/16 px.
    Scaled { cx: i32, cy: i32, size: i32, image: Image },
    Text { x: i32, y: i32, words: Words },
    /// `x` and `y` in 1/16 px, `zoom` in 1/256.
    SmallText { x: i32, y: i32, zoom: i32, words: Words },
    /// `at` is where its circle's middle is.
    Arc { arc: Arc, at: (i32, i32) },
    Bar(Bar),
    Swarm(Swarm),
    /// All of the screen, as `Mark` otherwise. `List::the_web` has the rest:
    /// there's room for one.
    Web { at: (i32, i32), zoom: i32, hash: u32 },
    /// In 1/16 px, `dot` for each of its dots.
    Code { x: i32, y: i32, dot: i32, code: &'static Code },
    Rim(Rim),
    /// Blurs whatever is under it.
    Frost { rect: Rect, radius: i32 },
}

#[derive(Clone, Copy, PartialEq)]
pub struct Cmd {
    pub shape: Shape,
    /// Of shapes that have just one.
    pub color: u16,
    /// 0..=32.
    pub alpha: u8,
    pub bounds: Rect,
}

pub const MAX_CMDS: usize = 160;
const MAX_TEXT: usize = 1024;

const EMPTY: Cmd = Cmd {
    shape: Shape::Fill { rect: Rect::EMPTY },
    color: 0,
    alpha: 0,
    bounds: Rect::EMPTY,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Frosted glass that's in the list, or will be soon.
#[derive(Clone, Copy)]
pub struct Glass {
    /// It goes over the commands before this one.
    pub at: usize,
    /// Something can't go on until it's ready.
    pub waits: bool,
}

pub struct List {
    cmds: [Cmd; MAX_CMDS],
    len: usize,
    text: [u8; MAX_TEXT],
    text_len: usize,
    web: Web,
    glass: Option<Glass>,
    /// Applied to everything pushed, for fading a whole layer.
    pub alpha: u8,
    /// Added to every position, for sliding a whole layer. The sky, the rim and
    /// glass stay where they are.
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
            web: Web::NONE,
            glass: None,
            alpha: 32,
            offset: (0, 0),
            zoom: Zoom::NONE,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.text_len = 0;
        self.glass = None;
        self.alpha = 32;
        self.offset = (0, 0);
        self.zoom = Zoom::NONE;
    }

    /// Draws a layer smaller, within the size this one has.
    pub fn zoomed(&mut self, zoom: Zoom, draw: impl FnOnce(&mut List)) {
        let (outer, offset) = (self.zoom, self.offset);
        let (x, y) = self.place(zoom.x, zoom.y);
        self.zoom = Zoom { size: outer.size * zoom.size >> 8, x, y };
        self.offset = (0, 0);
        draw(self);
        (self.zoom, self.offset) = (outer, offset);
    }

    pub fn cmds(&self) -> &[Cmd] {
        &self.cmds[..self.len]
    }

    pub(crate) fn glass(&self) -> Option<Glass> {
        self.glass
    }

    pub fn text(&self, words: Words) -> &str {
        let bytes = &self.text[words.at as usize..][..words.len as usize];
        // Copied from a `&str` in `text_at`, whole characters only.
        unsafe { core::str::from_utf8_unchecked(bytes) }
    }

    pub(crate) fn the_web(&self) -> &Web {
        &self.web
    }

    /// Where a layer's place comes on the screen, all in 1/16 px.
    fn place(&self, x: i32, y: i32) -> (i32, i32) {
        self.zoom.place(x + self.offset.0 * 16, y + self.offset.1 * 16)
    }

    fn place_rect(&self, r: Rect) -> Rect {
        self.zoom.rect(r.shift(self.offset.0, self.offset.1))
    }

    fn push(&mut self, shape: Shape, color: u16, alpha: u32, bounds: Rect) {
        let alpha = (alpha.min(32) * self.alpha as u32 + 16) / 32;
        let bounds = bounds.intersect(self.zoom.rect(Rect::SCREEN)).intersect(Rect::SCREEN);
        if alpha == 0 || bounds.is_empty() {
            return;
        }
        if self.len == MAX_CMDS {
            return full();
        }
        self.cmds[self.len] = Cmd { shape, color, alpha: alpha as u8, bounds };
        self.len += 1;
    }

    pub fn fill(&mut self, rect: Rect, color: u16, alpha: u32) {
        let rect = self.place_rect(rect);
        self.push(Shape::Fill { rect }, color, alpha, rect);
    }

    pub fn round(&mut self, rect: Rect, radius: i32, color: u16, alpha: u32) {
        let rect = self.place_rect(rect);
        let radius = (radius * self.zoom.size >> 8).min((rect.x1 - rect.x0).min(rect.y1 - rect.y0) / 2);
        self.push(Shape::Round { rect, radius }, color, alpha, rect);
    }

    /// `cx`, `cy` and `size` in 1/16 px, so a gliding picture moves smoothly.
    pub fn scaled(&mut self, cx: i32, cy: i32, size: i32, image: Image, alpha: u32) {
        let (cx, cy) = self.place(cx, cy);
        self.put(cx, cy, size * self.zoom.size >> 8, image, alpha);
    }

    fn put(&mut self, cx: i32, cy: i32, size: i32, image: Image, alpha: u32) {
        let full = image.w as i32 * 16;
        if size == full && (cx - full / 2) & 15 == 0 && (cy - full / 2) & 15 == 0 {
            let (x, y) = ((cx - full / 2) >> 4, (cy - full / 2) >> 4);
            let bounds = Rect::sized(x, y, image.w as i32, image.h as i32);
            return self.push(Shape::Picture { x, y, image }, 0, alpha, bounds);
        }
        self.push(Shape::Scaled { cx, cy, size, image }, 0, alpha, squircle::bounds(cx, cy, size));
    }

    /// All over the screen, wherever a layer goes. What's in its front comes
    /// back over what was drawn since if it's asked for again.
    pub fn photo(&mut self, photo: &'static Photo, front: bool, alpha: u32) {
        let Zoom { x: cx, y: cy, size } = self.zoom;
        let size = W * size >> 4;
        let bounds = match photo.front {
            _ if !front => squircle::bounds(cx, cy, size),
            Some(front) => self.zoom.rect(front.bounds).grow(1),
            None => return,
        };
        self.push(Shape::Photo { cx, cy, size, photo, front }, 0, alpha, bounds);
    }

    pub fn sky(&mut self, sky: Sky, alpha: u32) {
        if self.zoom == Zoom::NONE {
            // Then it takes no blending.
            let Some(over) = self.plain() else {
                return self.push(Shape::Sky { sky, over: 0, part: 32 }, 0, alpha, Rect::SCREEN);
            };
            let part = ((alpha.min(32) * self.alpha as u32 + 16) / 32) as u8;
            if part > 0 {
                self.len = 0;
                let alpha = core::mem::replace(&mut self.alpha, 32);
                self.push(Shape::Sky { sky, over, part }, 0, 32, Rect::SCREEN);
                self.alpha = alpha;
            }
            return;
        }
        let Zoom { x: cx, y: cy, size } = self.zoom;
        let size = W * size >> 4;
        self.push(Shape::SmallSky { cx, cy, size, sky }, 0, alpha, squircle::bounds(cx, cy, size));
    }

    /// The color that's all there is so far, if so.
    fn plain(&self) -> Option<u16> {
        match self.cmds() {
            [c] if c.shape == (Shape::Fill { rect: Rect::SCREEN }) && c.alpha == 32 => Some(c.color),
            _ => None,
        }
    }

    /// Behind everything else, all over the screen.
    pub fn shade(&mut self, shade: Shade, alpha: u32) {
        if self.zoom == Zoom::NONE {
            let over = self.plain();
            if over.is_some() && alpha * self.alpha as u32 >= 32 {
                self.len = 0;
            }
            return self.push(Shape::Shade { shade, at: (W * 8, H * 8), r: None, over }, 0, alpha, Rect::SCREEN);
        }
        let Zoom { x, y, size } = self.zoom;
        let r = W * 8 * size >> 8;
        self.push(Shape::Shade { shade, at: (x, y), r: Some(r), over: None }, 0, alpha, around(x, y, r));
    }

    /// `x` and `y` are where its box starts, and `width` that of its line in
    /// 1/16 px.
    pub fn mark(&mut self, x: i32, y: i32, mark: Mark, width: i32, color: u16, alpha: u32) {
        let bounds = self.place_rect(Rect::sized(x, y, mark.w as i32, mark.h as i32));
        let (x, y) = self.place(x * 16, y * 16);
        self.push(Shape::Mark { x, y, zoom: self.zoom.size, width, mark }, color, alpha, bounds);
    }

    /// Around the middle of the screen. Layers don't move it.
    pub fn dial(&mut self, dial: Dial, color: u16, alpha: u32) {
        let Zoom { x, y, size } = self.zoom;
        self.push(Shape::Dial { at: (x, y), zoom: size, dial }, color, alpha, around(x, y, W * 8 * size >> 8));
    }

    /// `from` and `to` are the middles of its round ends, in 1/16 px like the
    /// `width`.
    pub fn bar(&mut self, from: (i32, i32), to: (i32, i32), width: i32, color: u16, alpha: u32) {
        let bar = Bar { from: self.place(from.0, from.1), to: self.place(to.0, to.1), width: width * self.zoom.size >> 8 };
        self.push(Shape::Bar(bar), color, alpha, bar.bounds());
    }

    /// Around the middle of the screen, and all over it.
    pub fn web(&mut self, web: Web, alpha: u32) {
        let at = self.place(W * 8, H * 8);
        let shape = Shape::Web { at, zoom: self.zoom.size, hash: web.hash() };
        self.web = web;
        self.push(shape, 0, alpha, self.zoom.rect(Rect::SCREEN));
    }

    /// The shape of an app icon, all in 1/16 px.
    pub fn squircle(&mut self, cx: i32, cy: i32, size: i32, color: u16, alpha: u32) {
        let (cx, cy) = self.place(cx, cy);
        let size = size * self.zoom.size >> 8;
        self.push(Shape::Squircle { cx, cy, size }, color, alpha, squircle::bounds(cx, cy, size));
    }

    /// As `squircle`, but lit.
    pub fn shine(&mut self, cx: i32, cy: i32, size: i32, shine: Shine, alpha: u32) {
        let (cx, cy) = self.place(cx, cy);
        let size = size * self.zoom.size >> 8;
        self.push(Shape::Shine { cx, cy, size, shine }, 0, alpha, squircle::bounds(cx, cy, size));
    }

    pub fn swarm(&mut self, swarm: Swarm, color: u16, alpha: u32) {
        let (x, y) = self.place(swarm.x * 16, swarm.y * 16);
        let swarm = Swarm { x: x >> 4, y: y >> 4, r: swarm.r * self.zoom.size >> 8, t: swarm.t };
        self.push(Shape::Swarm(swarm), color, alpha, swarm.bounds());
    }

    /// The dark dots, without the three squares in the corners. Cameras want
    /// light around it, four dots wide.
    pub fn code(&mut self, x: i32, y: i32, dot: i32, code: &'static Code, color: u16, alpha: u32) {
        let (x, y) = self.place(x * 16, y * 16);
        let dot = dot * self.zoom.size >> 4;
        if dot > 0 {
            self.push(Shape::Code { x, y, dot, code }, color, alpha, code::bounds(x, y, dot, code));
        }
    }

    /// `y` is the top of the line. Returns the width drawn.
    pub fn text_at(
        &mut self, x: i32, y: i32, align: Align, font: Font, text: &str, color: u16, alpha: u32,
    ) -> i32 {
        let width = font.measure(text);
        if text.is_empty() {
            return width;
        }
        let at = self.text_len;
        if at + text.len() > MAX_TEXT {
            full();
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
        let hash = hash(text.bytes().map(u32::from));
        let bounds =
            Rect { x0: x - Font::LEAN, y0: y - Font::LEAN, x1: x + width + Font::LEAN, y1: y + font.line_height() };
        let words = Words { font, hash, at: at as u16, len: text.len() as u16 };
        if self.zoom == Zoom::NONE {
            self.push(Shape::Text { x, y, words }, color, alpha, bounds);
        } else {
            let (x, y) = self.zoom.place(x * 16, y * 16);
            self.push(Shape::SmallText { x, y, zoom: self.zoom.size, words }, color, alpha, self.zoom.rect(bounds).grow(1));
        }
        width
    }

    pub fn arc(&mut self, arc: Arc, color: u16, alpha: u32) {
        if arc.sweep == 0 {
            return;
        }
        let (x, y) = self.place(W * 8, H * 8);
        let at = ((x + 8) >> 4, (y + 8) >> 4);
        let zoomed = |r: i32| r * self.zoom.size >> 8;
        let arc = Arc { outer: zoomed(arc.outer), inner: zoomed(arc.inner), ..arc };
        self.push(Shape::Arc { arc, at }, color, alpha, arc.bounds(at));
    }

    pub fn rim(&mut self, rim: Rim, alpha: u32) {
        // It's light in the glass itself, not in what moves behind it.
        if self.zoom == Zoom::NONE {
            self.push(Shape::Rim(rim), 0, alpha, Rect::SCREEN);
        }
    }

    /// Frosted glass over what's been drawn so far. There's one piece at a time,
    /// the last one asked for. It takes a few frames to prepare; see
    /// `prepare_glass`.
    pub fn frost(&mut self, rect: Rect, radius: i32) {
        if rect.intersect(Rect::SCREEN).is_empty() {
            return self.prepare_glass(true);
        }
        // What was on the one before still needs something under it: the color
        // that glass would have over the plain ground.
        let ground = match self.cmds().first() {
            Some(c) if c.shape == (Shape::Fill { rect: Rect::SCREEN }) => c.color,
            Some(Cmd { shape: Shape::Sky { sky, .. }, .. }) => sky.look.shade(),
            Some(Cmd { shape: Shape::Shade { shade, .. }, .. }) => shade.metal.dark,
            _ => 0,
        };
        for c in &mut self.cmds[..self.len] {
            if let Shape::Frost { rect, radius } = c.shape {
                c.shape = Shape::Round { rect, radius };
                c.color = tinted(ground);
            }
        }
        self.glass = Some(Glass { at: self.len, waits: true });
        self.push(Shape::Frost { rect, radius }, 0, 32, rect);
    }

    /// Prepares frosted glass over what's been drawn so far, without showing
    /// it. Until something `waits` for it, that's only done while nothing moves.
    /// Glass that's in use is ready already, and stays.
    pub fn prepare_glass(&mut self, waits: bool) {
        if self.glass.is_none() {
            self.glass = Some(Glass { at: self.len, waits });
        }
    }
}

/// The box around a circle, all in 1/16 px.
fn around(x: i32, y: i32, r: i32) -> Rect {
    Rect { x0: (x - r) >> 4, y0: (y - r) >> 4, x1: (x + r + 15) >> 4, y1: (y + r + 15) >> 4 }
}

/// On a real screen, something missing is better than nothing at all.
fn full() {
    assert!(cfg!(any(target_arch = "xtensa", target_arch = "wasm32")), "there's more to draw than fits in a list");
}

impl Default for List {
    fn default() -> Self {
        List::new()
    }
}
