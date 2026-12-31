//! Draws display-list commands into one tile.
//!
//! This and what it calls all the time is in `.iram1`, the chip's fast
//! memory. From flash, a knob waits about as long for code as it draws. The two
//! tile buffers are as small as they are to leave room for it.

use crate::Rect;
use crate::effects::Effects;
use crate::kernels::blend_color;
use crate::list::{Cmd, List, Shape};
use crate::shape::squircle::Source;
use crate::shape::shade::Faded;
use crate::shape::swarm::Dots;
use crate::shape::{arc, bar, code, dial, mark, photo, round, shade, sky, squircle, swarm, text, web};
use crate::tile::Target;

/// What every tile needs, worked out once for each frame.
pub struct Ready {
    dots: Dots,
    faded: Faded,
    web: web::Ready,
}

impl Ready {
    pub const fn new() -> Ready {
        Ready { dots: Dots::new(), faded: Faded::new(), web: web::Ready::new() }
    }

    pub fn place(&mut self, list: &List) {
        for c in list.cmds() {
            match &c.shape {
                Shape::Swarm(s) => self.dots.place(s),
                Shape::Web { zoom, .. } => self.web.place(list.the_web(), *zoom),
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
    for c in &cmds[first..] {
        let area = c.bounds.intersect(t.rect);
        if area.is_empty() {
            continue;
        }
        let a = c.alpha as u32;
        match c.shape {
            Shape::Fill { .. } => {
                for y in area.y0..area.y1 {
                    blend_color(t.row(y, area.x0, area.x1), c.color, a);
                }
            }
            Shape::Round { rect, radius } => round::draw(t, area, rect, radius, c.color, a),
            Shape::Squircle { cx, cy, size } => squircle::draw(t, area, cx, cy, size, c.color, a),
            Shape::Shine { cx, cy, size, shine } => squircle::shine(t, area, cx, cy, size, shine, a),
            Shape::Sky { sky, over, part } => sky::draw(t, area, &sky, (over, part as i32), a),
            Shape::Shade { shade, at, r, over } => shade::draw(t, area, &shade, at, r, over, a, &ready.faded),
            Shape::Mark { x, y, zoom, width, mark } => mark::draw(t, area, &mark, x, y, zoom, width, c.color, a),
            Shape::Dial { at, zoom, dial } => dial::draw(t, area, &dial, at, zoom, c.color, a),
            Shape::Bar(bar) => bar::draw(t, area, &bar, c.color, a),
            Shape::Picture { x, y, image } => squircle::picture(t, area, x, y, image, a),
            Shape::Scaled { cx, cy, size, image } => squircle::scaled(t, area, cx, cy, size, &Source::Image(image), None, a),
            Shape::SmallSky { cx, cy, size, sky } => squircle::scaled(t, area, cx, cy, size, &Source::Sky(sky), None, a),
            Shape::Photo { cx, cy, size, photo, front } => photo::draw(t, area, cx, cy, size, photo, front, a),
            Shape::Text { x, y, words } => text::draw(t, area, words.font, x, y, list.text(words), c.color, a),
            Shape::SmallText { x, y, zoom, words } => {
                text::small(t, area, words.font, x, y, zoom, list.text(words), c.color, a)
            },
            Shape::Arc { arc, at } => arc::draw(t, area, &arc, at, c.color, a),
            Shape::Swarm(_) => swarm::draw(t, area, &ready.dots, c.color, a),
            Shape::Web { at, .. } => web::draw(t, area, &ready.web, at, a),
            Shape::Code { x, y, dot, code } => code::draw(t, area, x, y, dot, code, c.color, a),
            Shape::Frost { rect, radius } => fx.into_iter().for_each(|fx| fx.draw_frost(t, area, rect, radius)),
            Shape::Rim(_) => fx.into_iter().for_each(|fx| fx.draw_rim(t)),
        }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn hides(c: &Cmd, tile: Rect) -> bool {
    let inside = match c.shape {
        Shape::Fill { .. } | Shape::Sky { .. } | Shape::Shade { r: None, .. } | Shape::Web { .. } => Rect::SCREEN,
        Shape::Photo { size: photo::WHOLE, front: false, .. } => Rect::SCREEN,
        Shape::Round { rect, radius } | Shape::Frost { rect, radius } => {
            let across = Rect { y0: rect.y0 + radius, y1: rect.y1 - radius, ..rect };
            if across.contains(tile) { across } else { Rect { x0: rect.x0 + radius, x1: rect.x1 - radius, ..rect } }
        }
        Shape::Squircle { cx, cy, size } | Shape::Shine { cx, cy, size, .. } => squircle::inside(cx, cy, size),
        _ => return false,
    };
    // Its bounds can be smaller, where a layer was cut off.
    let whole = c.alpha == 32 || matches!(c.shape, Shape::Shade { over: Some(_), .. });
    whole && inside.contains(tile) && c.bounds.contains(tile)
}
