//! What the icons of apps are made of, as things are right now. They're all drawn
//! as large as the screen: soft light from below, a ring if there's an amount, and
//! the thing itself in the middle.

use gfx::{Align, H, Image, List, MARKS, Ring, Tick, W, Zoom, rgb};

use super::MID;
use crate::assets::{self, DIGITS_84, ICONS_38, LIGHTS, TITLE_28};
use crate::color::Tint;
use crate::services::Services;
use crate::{BLACK, WHITE};

/// How wide the middle can be inside the ring, in px.
const ROOM: i32 = 236;

/// Draws in a font as if it were `by` so much larger, around the middle.
fn large(l: &mut List, font: gfx::Font, by: f32, text: &str, color: u16, alpha: u32) {
    l.zoomed(Zoom { size: (by * 256.0) as i32, x: W * 8, y: H * 8 }, |l| {
        l.text_at(MID, (H - font.line_height()) / 2, Align::Center, font, text, color, alpha);
    });
}

/// `strong` of 1. It's gone before there's an edge.
pub fn light(l: &mut List, color: u32, strong: f32) {
    large(l, LIGHTS, W as f32 / assets::TILE as f32, assets::GLOW, rgb(color), (strong * 32.0) as u32);
}

/// Marks all around, `part` of them lit. Clockwise from the top.
pub fn ring(l: &mut List, part: f32, lit: u16, rest: u16) {
    let tick = |i: usize| {
        let (color, alpha) = if (i as f32) < part * MARKS as f32 { (lit, 32) } else { (rest, 7) };
        Tick { out: 134, long: 148, color, alpha }
    };
    l.ring(&Ring { width: 7 * 16, ticks: core::array::from_fn(tick), ..Ring::NONE }, 32);
}

/// A number, a time or a short word, as large as fits.
pub fn says(l: &mut List, text: &str, color: u16) {
    let digits = text.chars().all(|c| matches!(c, '0'..='9' | '∶' | '%'));
    let (font, most) = if digits { (DIGITS_84, 2.0) } else { (TITLE_28, 3.0) };
    large(l, font, (ROOM as f32 / font.measure(text).max(1) as f32).min(most), text, color, 32);
}

/// A number with something above it.
pub fn says_low(l: &mut List, text: &str, color: u16) {
    l.zoomed(Zoom { size: 7 * 256 / 4, x: W * 8, y: H * 8 + 18 * 16 }, |l| {
        l.text_at(MID, (H - DIGITS_84.line_height()) / 2, Align::Center, DIGITS_84, text, color, 32);
    });
}

/// How much that many pixels of an icon are of the screen, in 1/16 px.
const fn of_icon(px: i32) -> i32 {
    const SMALL: i32 = assets::TILE * 256 / W;
    (px * 16 * 256 + SMALL - 1) / SMALL
}

/// One that comes with the knob, which fills all of it.
pub fn picture(l: &mut List, picture: Image, alpha: u32) {
    l.scaled(MID * 16, MID * 16, of_icon(assets::TILE), picture, alpha);
}

/// What stands for it while nobody knows more.
pub fn symbol(l: &mut List, icon: &str, color: u16) {
    large(l, ICONS_38, 3.0, icon, color, 32);
}

/// What plays, and how far it is.
pub fn plays(l: &mut List, picture: Option<Image>, light: u32, part: f32) {
    const SIZE: i32 = 194 * 16;
    self::light(l, light, 0.9);
    ring(l, part, WHITE, WHITE);
    match picture {
        Some(picture) => l.scaled(MID * 16, MID * 16, SIZE, picture, 32),
        None => l.squircle(MID * 16, MID * 16, SIZE, WHITE, 4),
    }
}

pub fn along(l: &mut List, s: &Services, tint: Tint) {
    plays(l, s.playback.art, tint.light, s.playback.part(s.now()).unwrap_or(0.0));
}

/// A picture of a place, which is gone before there's an edge.
pub fn place(l: &mut List, picture: Image) {
    l.scaled(MID * 16, MID * 16, W * 15, picture.round(), 32);
    large(l, LIGHTS, W as f32 / assets::TILE as f32, assets::SHADE, BLACK, 32);
}
