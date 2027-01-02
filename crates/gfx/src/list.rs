//! What to draw this frame. Apps rebuild the whole list every frame; the
//! engine compares it with the last one, so nobody ever has to say what
//! changed.

use crate::font::Font;
use crate::frost::tinted;
use crate::shape::arc::Arc;
use crate::shape::bar::Bar;
use crate::shape::bow::Bow;
use crate::shape::burn::Burn;
use crate::shape::code::{self, Code};
use crate::shape::dial::Dial;
use crate::shape::glow::{Glow, blend};
use crate::shape::mark::Mark;
use crate::shape::photo::Photo;
use crate::shape::pour::{Placed, Pour};
use crate::shape::flower::Flower;
use crate::shape::sand::Sand;
use crate::shape::ring::Ring;
use crate::shape::shade::Shade;
use crate::shape::squircle;
use crate::shape::swarm::Swarm;
use crate::shape::web::Web;
use crate::{H, Rect, W, mix, rgb, wide};

#[derive(Clone, Copy)]
pub struct Image {
    pub w: u16,
    pub h: u16,
    /// RGB565.
    pub px: &'static [u16],
    /// Drawn as a disc, and not in the shape of a cover.
    pub round: bool,
}

impl Image {
    pub const fn new(w: u16, h: u16, px: &'static [u16]) -> Image {
        Image { w, h, px, round: false }
    }

    /// The same one, as people and apps are shown.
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
    /// The shape of a cover, or a disc, in one color. In 1/16 px.
    Squircle { cx: i32, cy: i32, size: i32, round: bool },
    /// All of the screen, over one color that shows through if it isn't there
    /// entirely.
    /// All of the screen or, in 1/16 px, a disc of `r` around `at`. It fades from
    /// the color it's over, if that's all there is.
    Shade { shade: Shade, at: (i32, i32), r: Option<i32>, over: Option<u16> },
    /// `List::glow_at` has it, in 1/16 px. All of the screen, or what's in `cut`.
    Glow { slot: u8, hash: u32, cut: Option<Cut> },
    /// The same below a surface. Its color is that of the rim.
    /// There's room for one, which `List::the_pour` has.
    Pour { slot: u8, hash: u32, surface: u32, cut: Option<Cut> },
    /// As `Glow`, and there's room for one, which `List::the_sand` has.
    Sand { hash: u32, cut: Option<Cut> },
    /// Light that only shows through text, placed as `SmallText` is.
    LitText { slot: u8, hash: u32, x: i32, y: i32, zoom: i32, words: Words },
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
    Bow(Bow),
    Burn(Burn),
    /// Around `at` in 1/16 px. `List::ring_at` has its marks.
    Ring { slot: u8, hash: u32, at: (i32, i32), zoom: i32 },
    Swarm(Swarm),
    /// As `Ring`. There's room for one, which `List::the_flower` has.
    Flower { at: (i32, i32), zoom: i32, hash: u32 },
    /// All of the screen, as `Mark` otherwise. `List::the_web` has the rest:
    /// there's room for one.
    Web { at: (i32, i32), zoom: i32, hash: u32 },
    /// In 1/16 px, `dot` for each of its dots.
    Code { x: i32, y: i32, dot: i32, code: &'static Code },
    /// Blurs whatever is under it.
    Frost { rect: Rect, radius: i32 },
}

/// A disc that light stays in, its middle and its width in 1/16 px.
#[derive(Clone, Copy, PartialEq)]
pub struct Cut {
    pub cx: i32,
    pub cy: i32,
    pub size: i32,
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
/// As many as there are clocks next to each other.
pub const MAX_GLOWS: usize = 2;
/// An app's, those around two icons, and what rings over all of it.
pub const MAX_RINGS: usize = 4;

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
    flower: Flower,
    sand: Option<Sand>,
    pour: Placed,
    glows: [Glow; MAX_GLOWS],
    glow_count: usize,
    rings: [Ring; MAX_RINGS],
    ring_count: usize,
    glass: Option<Glass>,
    /// Applied to everything pushed, for fading a whole layer.
    pub alpha: u8,
    /// Added to every position, for sliding a whole layer. The sky and glass
    /// stay where they are.
    pub offset: (i32, i32),
    /// After that, for a whole layer drawn smaller.
    pub zoom: Zoom,
}

/// The whole screen, `size` of 256 as large, its middle at `x` and `y` in 1/16
/// px. Nothing shows outside of it. Glass can't be zoomed.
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
            flower: Flower::NONE,
            sand: None,
            pour: Placed::NONE,
            glows: [Glow::NONE; MAX_GLOWS],
            glow_count: 0,
            rings: [Ring::NONE; MAX_RINGS],
            ring_count: 0,
            glass: None,
            alpha: 32,
            offset: (0, 0),
            zoom: Zoom::NONE,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.text_len = 0;
        self.glow_count = 0;
        self.ring_count = 0;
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

    pub(crate) fn the_flower(&self) -> &Flower {
        &self.flower
    }

    /// Only for a list with some in it.
    pub(crate) fn the_sand(&self) -> &Sand {
        match &self.sand {
            Some(sand) => sand,
            None => unreachable!(),
        }
    }

    pub(crate) fn the_pour(&self) -> &Placed {
        &self.pour
    }

    pub(crate) fn glow_at(&self, slot: u8) -> &Glow {
        &self.glows[slot as usize]
    }

    pub(crate) fn ring_at(&self, slot: u8) -> &Ring {
        &self.rings[slot as usize]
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

    /// Behind everything else, all over the screen. A smaller screen is round.
    pub fn glow(&mut self, glow: Glow, alpha: u32) {
        self.glow_in(glow, self.cut(), alpha);
    }

    /// The same. Layers don't move it.
    pub fn sand(&mut self, sand: &Sand, alpha: u32) {
        if self.cmds().iter().any(|c| matches!(c.shape, Shape::Sand { .. })) {
            return full();
        }
        let (mut sand, cut) = (*sand, self.cut());
        let mut alpha = (alpha.min(32) * self.alpha as u32 + 16) / 32;
        if alpha > 0 && cut.is_none() && let Some(over) = self.plain() {
            sand.shades = sand.shades.map(|c| mix(over, c, alpha));
            (self.len, alpha) = (0, 32);
        }
        self.sand = Some(sand);
        let bounds = cut.map_or(Rect::SCREEN, |c| squircle::bounds(c.cx, c.cy, c.size));
        let whole = core::mem::replace(&mut self.alpha, 32);
        self.push(Shape::Sand { hash: sand.hash(), cut }, 0, alpha, bounds);
        self.alpha = whole;
    }

    /// What a smaller screen looks through.
    fn cut(&self) -> Option<Cut> {
        let Zoom { x, y, size } = self.zoom;
        (self.zoom != Zoom::NONE).then_some(Cut { cx: x, cy: y, size: W * size >> 4 })
    }

    /// The same over what has its last color already, as far as it goes.
    pub fn spot(&mut self, glow: Glow) {
        let ((x, y), r) = (self.place(glow.x * 16, glow.y * 16), glow.r * self.zoom.size >> 4);
        self.add_glow(glow, None, 32, around(x, y, r));
    }

    fn glow_in(&mut self, mut glow: Glow, cut: Option<Cut>, alpha: u32) {
        let mut alpha = (alpha.min(32) * self.alpha as u32 + 16) / 32;
        if alpha > 0 && cut.is_none() && let Some(over) = self.plain() {
            // Then it takes no blending.
            let over = wide(over);
            glow.colors = glow.colors.map(|c| blend(over, c, alpha as f32 / 32.0));
            (self.len, alpha) = (0, 32);
        }
        let bounds = cut.map_or(Rect::SCREEN, |c| squircle::bounds(c.cx, c.cy, c.size));
        self.add_glow(glow, cut, alpha, bounds);
    }

    /// `alpha` is all there is to it.
    fn add_glow(&mut self, glow: Glow, cut: Option<Cut>, alpha: u32, bounds: Rect) {
        let Some((slot, hash)) = self.take_glow(&glow) else { return };
        let before = self.len;
        let whole = core::mem::replace(&mut self.alpha, 32);
        self.push(Shape::Glow { slot, hash, cut }, 0, alpha, bounds);
        self.alpha = whole;
        self.glow_count += (self.len > before) as usize;
    }

    /// Light that stands in the screen, `glow` being all of it.
    pub fn pour(&mut self, pour: Pour, glow: &Glow, rim: u16, alpha: u32) {
        let (_, y) = self.place(W * 8, pour.y);
        let pour = Placed::new(pour, self.place(W * 8, 0).0, y, self.zoom.size);
        let bounds = pour.bounds();
        if bounds.intersect(Rect::SCREEN).is_empty() {
            return;
        }
        if self.cmds().iter().any(|c| matches!(c.shape, Shape::Pour { .. })) {
            return full();
        }
        let Some((slot, hash)) = self.take_glow(glow) else { return };
        self.pour = pour;
        let (before, cut) = (self.len, self.cut());
        self.push(Shape::Pour { slot, hash, surface: pour.hash(), cut }, rim, alpha, bounds);
        self.glow_count += (self.len > before) as usize;
    }

    /// Puts it in the next free place, which only counts once something's there
    /// that uses it: that and its hash.
    fn take_glow(&mut self, glow: &Glow) -> Option<(u8, u32)> {
        if self.glow_count == MAX_GLOWS {
            full();
            return None;
        }
        let (x, y) = self.place(glow.x * 16, glow.y * 16);
        let glow = Glow { x, y, r: glow.r * self.zoom.size >> 4, ..*glow };
        self.glows[self.glow_count] = glow;
        Some((self.glow_count as u8, glow.hash()))
    }

    /// Texts that light shows through, the same for all of them, and for each
    /// where its left end and the top of its line are.
    pub fn lit_text<'a>(&mut self, glow: &Glow, font: Font, texts: impl Iterator<Item = (i32, i32, &'a str)>, alpha: u32) {
        let (mut glow, mut alpha) = (*glow, (alpha.min(32) * self.alpha as u32 + 16) / 32);
        if alpha > 0 && let Some(over) = self.plain() {
            // Then it takes less blending.
            glow.colors = glow.colors.map(|c| blend(wide(over), c, alpha as f32 / 32.0));
            alpha = 32;
        }
        let Some((slot, hash)) = self.take_glow(&glow) else { return };
        let whole = core::mem::replace(&mut self.alpha, 32);
        let before = self.len;
        for (x, y, text) in texts {
            let Some(words) = self.keep(font, text) else { continue };
            let bounds = Rect { x0: x, y0: y, x1: x + font.measure(text), y1: y + font.line_height() }.grow(Font::LEAN);
            let bounds = self.place_rect(bounds).grow(1);
            let (x, y) = self.place(x * 16, y * 16);
            self.push(Shape::LitText { slot, hash, x, y, zoom: self.zoom.size, words }, 0, alpha, bounds);
        }
        self.alpha = whole;
        self.glow_count += (self.len > before) as usize;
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

    pub fn bow(&mut self, bow: Bow, color: u16, alpha: u32) {
        let less = |v: i32| v * self.zoom.size >> 8;
        let bow = Bow { at: self.place(bow.at.0, bow.at.1), half: less(bow.half), rise: less(bow.rise), width: less(bow.width) };
        self.push(Shape::Bow(bow), color, alpha, bow.bounds());
    }

    /// Burns what's in `rect` so far. Layers don't move it.
    pub fn burn(&mut self, rect: Rect, burn: Burn) {
        self.push(Shape::Burn(burn), 0, 32, rect);
    }

    /// Around the middle of the screen.
    pub fn ring(&mut self, ring: &Ring, alpha: u32) {
        if self.ring_count == MAX_RINGS {
            return full();
        }
        let at = self.place(W * 8, H * 8);
        let slot = self.ring_count as u8;
        let before = self.len;
        self.push(Shape::Ring { slot, hash: ring.hash(), at, zoom: self.zoom.size }, 0, alpha, Rect::SCREEN);
        if self.len > before {
            self.rings[self.ring_count] = *ring;
            self.ring_count += 1;
        }
    }

    /// Around a place in 1/16 px.
    pub fn flower(&mut self, x: i32, y: i32, flower: &Flower, alpha: u32) {
        if self.cmds().iter().any(|c| matches!(c.shape, Shape::Flower { .. })) {
            return full();
        }
        let (at, zoom) = (self.place(x, y), self.zoom.size);
        self.flower = *flower;
        self.push(Shape::Flower { at, zoom, hash: flower.hash() }, 0, alpha, flower.bounds(at, zoom));
    }

    /// Around the middle of the screen, and all over it.
    pub fn web(&mut self, web: Web, alpha: u32) {
        let at = self.place(W * 8, H * 8);
        let shape = Shape::Web { at, zoom: self.zoom.size, hash: web.hash() };
        self.web = web;
        self.push(shape, 0, alpha, self.zoom.rect(Rect::SCREEN));
    }

    /// The shape of a cover, all in 1/16 px.
    pub fn squircle(&mut self, cx: i32, cy: i32, size: i32, color: u16, alpha: u32) {
        self.outlined(cx, cy, size, false, color, alpha);
    }

    /// All in 1/16 px.
    pub fn disc(&mut self, cx: i32, cy: i32, size: i32, color: u16, alpha: u32) {
        self.outlined(cx, cy, size, true, color, alpha);
    }

    fn outlined(&mut self, cx: i32, cy: i32, size: i32, round: bool, color: u16, alpha: u32) {
        let (cx, cy) = self.place(cx, cy);
        let size = size * self.zoom.size >> 8;
        self.push(Shape::Squircle { cx, cy, size, round }, color, alpha, squircle::bounds(cx, cy, size));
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

    fn keep(&mut self, font: Font, text: &str) -> Option<Words> {
        let at = self.text_len;
        let Some(place) = self.text.get_mut(at..at + text.len()) else {
            full();
            return None;
        };
        place.copy_from_slice(text.as_bytes());
        self.text_len += text.len();
        Some(Words { font, hash: hash(text.bytes().map(u32::from)), at: at as u16, len: text.len() as u16 })
    }

    /// `y` is the top of the line. Returns the width drawn.
    pub fn text_at(
        &mut self, x: i32, y: i32, align: Align, font: Font, text: &str, color: u16, alpha: u32,
    ) -> i32 {
        let width = font.measure(text);
        if text.is_empty() {
            return width;
        }
        let Some(words) = self.keep(font, text) else { return width };
        let x = x + self.offset.0 - match align {
            Align::Left => 0,
            Align::Center => width / 2,
            Align::Right => width,
        };
        let y = y + self.offset.1;
        let bounds =
            Rect { x0: x - Font::LEAN, y0: y - Font::LEAN, x1: x + width + Font::LEAN, y1: y + font.line_height() };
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
            Some(Cmd { shape: Shape::Shade { shade, .. }, .. }) => shade.metal.dark,
            Some(Cmd { shape: Shape::Glow { slot, .. }, .. }) => rgb(self.glow_at(*slot).colors[16]),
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
