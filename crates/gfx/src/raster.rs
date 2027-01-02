//! Draws display-list commands into one tile.
//!
//! This and what it calls all the time is in `.iram1`, the chip's fast
//! memory. From flash, a knob waits about as long for code as it draws. The two
//! tile buffers are as small as they are to leave room for it.

use crate::Rect;
use crate::effects::Effects;
use crate::kernels::blend_color;
use crate::list::{Cmd, Cut, List, MAX_GLOWS, MAX_RINGS, Shape};
use crate::shape::glow::{Light, Ramp};
use crate::shape::ring::MARKS;
use crate::shape::shade::Faded;
use crate::shape::swarm::Dots;
use crate::shape::{arc, bar, bow, burn, code, cup, dial, flower, glow, mark, photo, ring, round, sand, shade, squircle, swarm, text, web};
use crate::tile::Target;

/// What every tile needs, worked out once for each frame.
pub struct Ready {
    dots: Dots,
    faded: Faded,
    web: web::Ready,
    flower: flower::Ready,
    sand: sand::Pairs,
    ramps: [Ramp; MAX_GLOWS],
    /// How much of each light's reach 1/16 px is.
    each: [f32; MAX_GLOWS],
    /// Where the marks of each ring point.
    ways: [[(i16, i16); MARKS]; MAX_RINGS],
}

impl Ready {
    pub const fn new() -> Ready {
        Ready { dots: Dots::new(), faded: Faded::new(), web: web::Ready::new(), flower: flower::Ready::new(), sand: sand::Pairs::new(), ramps: [const { Ramp::new() }; MAX_GLOWS], each: [0.0; MAX_GLOWS], ways: [[(0, 0); MARKS]; MAX_RINGS] }
    }

    pub fn place(&mut self, list: &List) {
        for c in list.cmds() {
            match &c.shape {
                Shape::Swarm(s) => self.dots.place(s),
                Shape::Web { zoom, .. } => self.web.place(list.the_web(), *zoom),
                Shape::Flower { zoom, .. } => self.flower.place(list.the_flower(), *zoom),
                Shape::Sand { .. } => self.sand.place(&list.the_sand().shades),
                Shape::Ring { slot, .. } => self.ways[*slot as usize] = list.ring_at(*slot).directions(),
                Shape::Glow { slot, .. } | Shape::LitText { slot, .. } => {
                    let glow = list.glow_at(*slot);
                    self.ramps[*slot as usize].place(&glow.colors);
                    self.each[*slot as usize] = 1.0 / glow.r.max(1) as f32;
                }
                Shape::Shade { shade, over: Some(over), .. } if c.alpha < 32 => self.faded.place(shade.metal, *over, c.alpha as u32),
                _ => {}
            }
        }
    }
}

/// Without `fx`, glass is left out: it isn't seen through other glass.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, list: &List, cmds: &[Cmd], ready: &Ready, fx: Option<&Effects>) {
    // Whatever an opaque thing fully covers needs no drawing.
    let first = cmds.iter().rposition(|c| hides(c, t.rect)).unwrap_or(0);
    if first == 0 && !cmds.first().is_some_and(|c| hides(c, t.rect)) {
        let r = t.rect;
        for y in r.y0..r.y1 {
            blend_color(t.row(y, r.x0, r.x1), 0, 32);
        }
    }
    let (from, over) = beneath(&cmds[first..], t.rect);
    for (i, c) in cmds[first..].iter().enumerate() {
        let area = c.bounds.intersect(t.rect);
        let sides = if i < from { [Rect { x1: area.x1.min(over.x0), ..area }, Rect { x0: area.x0.max(over.x1), ..area }] } else { [area, Rect::EMPTY] };
        for area in sides {
            if !area.is_empty() {
                put(t, c, area, list, ready, fx);
            }
        }
    }
}

/// What's drawn before something opaque that goes from the top of a tile to its
/// bottom only shows next to that. It's in the middle: this is how many are
/// before it, and which box needs none of them.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn beneath(cmds: &[Cmd], tile: Rect) -> (usize, Rect) {
    for (i, c) in cmds.iter().enumerate().skip(1).rev() {
        let Some(inside) = opaque(c) else { continue };
        let inside = inside.intersect(c.bounds);
        // Light starts on a multiple of this, or it takes longer.
        let (x0, x1) = ((inside.x0 + 15) & !15, inside.x1 & !15);
        if inside.y0 <= tile.y0 && inside.y1 >= tile.y1 && x1 - x0 >= 32 {
            return (i, Rect { x0, x1, ..tile });
        }
    }
    (0, Rect::EMPTY)
}

#[inline(always)]
fn light<'a>(list: &List, ready: &'a Ready, slot: u8) -> Light<'a> {
    let glow = list.glow_at(slot);
    Light { at: (glow.x, glow.y), r: glow.r, each: ready.each[slot as usize], way: glow.way, ramp: &ready.ramps[slot as usize] }
}

#[inline(always)]
fn put(t: &mut Target, c: &Cmd, area: Rect, list: &List, ready: &Ready, fx: Option<&Effects>) {
    let a = c.alpha as u32;
    match c.shape {
        Shape::Fill { .. } => {
            for y in area.y0..area.y1 {
                blend_color(t.row(y, area.x0, area.x1), c.color, a);
            }
        }
        Shape::Round { rect, radius } => round::draw(t, area, rect, radius, c.color, a),
        Shape::Squircle { cx, cy, size, round } => squircle::draw(t, area, cx, cy, size, round, c.color, a),
        Shape::Shade { shade, at, r, over } => shade::draw(t, area, &shade, at, r, over, a, &ready.faded),
        Shape::Glow { slot, cut, .. } => {
            glow::draw(t, area, light(list, ready, slot), cut, a);
        }
        Shape::Sand { cut, .. } => sand::draw(t, area, list.the_sand(), &ready.sand, cut, a),
        Shape::Cup { cut, .. } => cup::draw(t, area, list.the_cup(), cut, a),
        Shape::LitText { slot, x, y, zoom, words, .. } => {
            text::lit(t, area, words.font, x, y, zoom, list.text(words), light(list, ready, slot), a)
        }
        Shape::Mark { x, y, zoom, width, mark } => mark::draw(t, area, &mark, x, y, zoom, width, c.color, a),
        Shape::Dial { at, zoom, dial } => dial::draw(t, area, &dial, at, zoom, c.color, a),
        Shape::Bar(bar) => bar::draw(t, area, &bar, c.color, a),
        Shape::Bow(bow) => bow::draw(t, area, &bow, c.color, a),
        Shape::Burn(burn) => burn::draw(t, area, &burn),
        Shape::Picture { x, y, image } => squircle::picture(t, area, x, y, image, a),
        Shape::Scaled { cx, cy, size, image } => squircle::scaled(t, area, cx, cy, size, &image, None, a),
        Shape::Photo { cx, cy, size, photo, front } => photo::draw(t, area, cx, cy, size, photo, front, a),
        Shape::Text { x, y, words } => text::draw(t, area, words.font, x, y, list.text(words), c.color, a),
        Shape::SmallText { x, y, zoom, words } => {
            text::small(t, area, words.font, x, y, zoom, list.text(words), c.color, a)
        },
        Shape::Arc { arc, at } => arc::draw(t, area, &arc, at, c.color, a),
        Shape::Ring { slot, at, zoom, .. } => ring::draw(t, area, list.ring_at(slot), &ready.ways[slot as usize], at, zoom, a),
        Shape::Flower { at, zoom, .. } => flower::draw(t, area, list.the_flower(), &ready.flower, at, zoom, a),
        Shape::Swarm(_) => swarm::draw(t, area, &ready.dots, c.color, a),
        Shape::Web { at, .. } => web::draw(t, area, &ready.web, at, a),
        Shape::Code { x, y, dot, code } => code::draw(t, area, x, y, dot, code, c.color, a),
        Shape::Frost { rect, radius } => fx.into_iter().for_each(|fx| fx.draw_frost(t, area, rect, radius)),
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn hides(c: &Cmd, tile: Rect) -> bool {
    if let Shape::Round { rect, radius } | Shape::Frost { rect, radius } = c.shape {
        let across = Rect { y0: rect.y0 + radius, y1: rect.y1 - radius, ..rect };
        return c.alpha == 32 && c.bounds.contains(tile) && (across.contains(tile) || Rect { x0: rect.x0 + radius, x1: rect.x1 - radius, ..rect }.contains(tile));
    }
    opaque(c).is_some_and(|inside| inside.contains(tile) && c.bounds.contains(tile))
}

/// A box in which nothing shows through, if there is one.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn opaque(c: &Cmd) -> Option<Rect> {
    let inside = match c.shape {
        Shape::Fill { .. } | Shape::Shade { r: None, .. } | Shape::Glow { cut: None, .. } | Shape::Sand { cut: None, .. } | Shape::Cup { cut: None, .. } | Shape::Web { .. } => Rect::SCREEN,
        Shape::Photo { size: photo::WHOLE, front: false, .. } => Rect::SCREEN,
        Shape::Round { rect, radius } | Shape::Frost { rect, radius } => Rect { x0: rect.x0 + radius, x1: rect.x1 - radius, ..rect },
        Shape::Squircle { cx, cy, size, round } => squircle::inside(round, cx, cy, size),
        Shape::Glow { cut: Some(Cut { cx, cy, size }), .. } | Shape::Sand { cut: Some(Cut { cx, cy, size }), .. } | Shape::Cup { cut: Some(Cut { cx, cy, size }), .. } => squircle::inside(true, cx, cy, size),
        Shape::Scaled { cx, cy, size, image } => squircle::inside(image.round, cx, cy, size),
        Shape::Picture { x, y, image } => squircle::inside(image.round, x * 16 + image.w as i32 * 8, y * 16 + image.h as i32 * 8, image.w as i32 * 16),
        _ => return None,
    };
    // Its bounds can be smaller, where a layer was cut off.
    let whole = c.alpha == 32 || matches!(c.shape, Shape::Shade { over: Some(_), .. });
    whole.then_some(inside)
}
