//! What an app's icon shows as things are right now, as large as the screen.
//! `assets/app-icons/draw.py` has the rest of it.

use gfx::{Align, Arc, H, List, MARKS, Rect, Ring, Tick, W, Zoom, trig};

use super::MID;
use crate::WHITE;
use crate::anim::fade;
use crate::assets::{DIGITS_84, TITLE_28};
use crate::text::Str;

/// How far from the middle the ring is.
const R: f32 = 149.0;
/// And from the edge, for a `Tick`.
const OUT: u16 = (((W / 2) as f32 - R) * 8.0) as u16;
/// A dial, as in `draw.py`.
const WIDE: i32 = 29;
/// Each mark of it, in degrees.
const STEP: f32 = 360.0 / MARKS as f32;
/// Where a dial that's open at the bottom starts, and how far it goes.
const START: f32 = -135.0;
const ALL: f32 = 270.0;

/// So far from the middle, in 1/16 px. Angles are degrees from the top.
fn at(angle: f32, r: f32) -> (i32, i32) {
    let (x, y) = trig::direction((angle * 65536.0 / 360.0) as i32 as u16);
    let far = |v: i32| MID * 16 + (v as f32 * r / 1024.0) as i32;
    (far(x), far(y))
}

fn dot(l: &mut List, (x, y): (i32, i32), wide: f32, color: u16) {
    l.disc(x, y, (wide * 16.0) as i32, color, 32);
}

/// A line from `near` the middle to `far` from it.
pub fn hand(l: &mut List, angle: f32, near: f32, far: f32, wide: f32, color: u16) {
    l.bar(at(angle, near), at(angle, far), (wide * 16.0) as i32, color, 32);
}

/// A disc in the middle, `down` from there.
pub fn disc(l: &mut List, down: i32, wide: f32, color: u16) {
    dot(l, (MID * 16, (MID + down) * 16), wide, color);
}

/// Along an open dial to `share` of it, from one color to another, with a mark
/// at the end.
pub fn dial(l: &mut List, share: f32, from: u16, to: u16, mark: u16) {
    let end = share.clamp(0.0, 1.0) * ALL;
    let start = (START * 65536.0 / 360.0) as i32 as u16;
    if l.alpha < 32 {
        // The pieces of a ring show through each other while it comes and goes.
        let half = WIDE * 8;
        let (outer, inner) = (R as i32 * 16 + half, R as i32 * 16 - half);
        l.arc(Arc { outer, inner, start, sweep: (end * 65536.0 / 360.0) as u32 }, fade(from, to, 0.5), 32);
    } else {
        let mut ring = Ring { turn: start, width: WIDE * 16, joined: true, ..Ring::NONE };
        for (i, tick) in ring.ticks.iter_mut().enumerate() {
            let far = i as f32 * STEP;
            // What's left of a step is under the mark.
            let alpha = if far + STEP <= end { 32 } else { 0 };
            *tick = Tick { out: OUT, long: 0, color: fade(from, to, (far / end.max(1.0)).min(1.0)), alpha };
        }
        l.ring(&ring, 32);
    }
    dot(l, at(START + end, R), 41.0, WHITE);
    dot(l, at(START + end, R), 17.0, mark);
}

/// The first `some` of the sixty dots around it.
pub fn dots(l: &mut List, some: usize, color: u16) {
    let tick = |i| Tick { out: OUT, long: 0, color, alpha: if i < some { 32 } else { 0 } };
    l.ring(&Ring { width: 14 * 16, ticks: core::array::from_fn(tick), ..Ring::NONE }, 32);
}

/// A tram on the ring, or a large one in the middle.
pub fn tram(l: &mut List, angle: Option<f32>, color: u16) {
    let ((x, y), size) = angle.map_or((at(0.0, 0.0), 540), |angle| (at(angle, R - 5.0), 256));
    l.zoomed(Zoom { size, x, y }, |l| {
        let mut part = |x, y, w, h, r, color| l.round(Rect::sized(MID + x - w / 2, MID + y - h / 2, w, h), r, color, 32);
        part(0, 0, 46, 65, 18, WHITE);
        part(0, -10, 30, 23, 8, color);
        part(-9, 19, 10, 10, 5, color);
        part(9, 19, 10, 10, 5, color);
    });
}

/// How many, in the middle.
pub fn minutes(l: &mut List, minutes: u32, color: u16) {
    let mut text = Str::<8>::new();
    text.number(minutes);
    let larger = |l: &mut List, by: f32, y: i32, draw: &dyn Fn(&mut List)| {
        let size = (by * 256.0) as i32;
        // So that `y` comes out where it is without that.
        l.zoomed(Zoom { size, x: W * 8, y: y * 16 + ((H / 2 - y) * size >> 4) }, draw);
    };
    larger(l, 1.38, 172, &|l| {
        l.text_at(MID, 172 - DIGITS_84.line_height() / 2, Align::Center, DIGITS_84, text.as_str(), WHITE, 32);
    });
    larger(l, 1.6, 255, &|l| {
        l.text_at(MID, 255 - TITLE_28.line_height() / 2, Align::Center, TITLE_28, "min", color, 32);
    });
}
