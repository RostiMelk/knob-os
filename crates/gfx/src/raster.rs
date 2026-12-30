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
use crate::shape::swarm::Dots;
use crate::shape::{arc, bar, code, round, sky, squircle, swarm, text};
use crate::tile::Target;

/// Without `fx`, glass is left out: it isn't seen through other glass.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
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
            Shape::Fill { .. } => {
                for y in area.y0..area.y1 {
                    blend_color(t.row(y, area.x0, area.x1), c.color, a);
                }
            }
            Shape::Round { rect, radius } => round::draw(t, area, rect, radius, c.color, a),
            Shape::Squircle { cx, cy, size } => squircle::draw(t, area, cx, cy, size, c.color, a),
            Shape::Shine { cx, cy, size, shine } => squircle::shine(t, area, cx, cy, size, shine, a),
            Shape::Sky { sky, over, part } => sky::draw(t, area, &sky, (over, part as i32), a),
            Shape::Bar(bar) => bar::draw(t, area, &bar, c.color, a),
            Shape::Picture { x, y, image } => squircle::picture(t, area, x, y, image, a),
            Shape::Scaled { cx, cy, size, image } => squircle::scaled(t, area, cx, cy, size, &Source::Image(image), a),
            Shape::SmallSky { cx, cy, size, sky } => squircle::scaled(t, area, cx, cy, size, &Source::Sky(sky), a),
            Shape::Text { x, y, words } => text::draw(t, area, words.font, x, y, list.text(words), c.color, a),
            Shape::SmallText { x, y, zoom, words } => {
                text::small(t, area, words.font, x, y, zoom, list.text(words), c.color, a)
            },
            Shape::Arc { arc, at } => arc::draw(t, area, &arc, at, c.color, a),
            Shape::Swarm(_) => swarm::draw(t, area, dots, c.color, a),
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
        Shape::Fill { .. } | Shape::Sky { .. } => Rect::SCREEN,
        Shape::Round { rect, radius } | Shape::Frost { rect, radius } => {
            let across = Rect { y0: rect.y0 + radius, y1: rect.y1 - radius, ..rect };
            if across.contains(tile) { across } else { Rect { x0: rect.x0 + radius, x1: rect.x1 - radius, ..rect } }
        }
        Shape::Squircle { cx, cy, size } | Shape::Shine { cx, cy, size, .. } => squircle::inside(cx, cy, size),
        _ => return false,
    };
    // Its bounds can be smaller, where a layer was cut off.
    c.alpha == 32 && inside.contains(tile) && c.bounds.contains(tile)
}
