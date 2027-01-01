//! A black dial. What the hands point at is lit, and a light goes around when
//! the knob turns.

use gfx::{Align, List, MARKS, Ring, Tick, mix, rgb, trig};

use super::{Face, MID, hand, turned};
use crate::BLACK;
use crate::assets::TITLE_28;

/// How far apart two places around the dial are, of 1.
fn apart(a: f32, b: f32) -> f32 {
    let far = a - b + 1.5;
    (far - far as i32 as f32 - 0.5).abs()
}

/// How much light from something at `from` there is at `place`, if it reaches as
/// far as `wide`.
fn lit(place: f32, from: f32, wide: f32) -> f32 {
    let near = (1.0 - apart(place, from) / wide).max(0.0);
    // More of a beam than a slope.
    near * (0.4 + 0.6 * near)
}

pub fn draw(l: &mut List, f: &Face) {
    let share = |every: u32| (f.time % every) as f32 / every as f32;
    let (hour, minute, second) = (share(12 * 3_600_000), share(3_600_000), f.second as f32 / 65536.0);
    let (lamp, on) = f.hours.lap.light();
    let seen = |place: f32| {
        let hands = lit(place, minute, 0.1).max(lit(place, second, 0.05)).max(lit(place, hour, 0.05) * 0.8);
        hands.max(lit(place, lamp, 0.16) * on)
    };
    let shade = |v: f32| mix(BLACK, f.c.ink, (v.min(1.0) * 32.0 + 0.5) as u32);

    (f.at)(l, MID);
    let place = |i: usize| i as f32 / MARKS as f32;
    let tick = |out: u16, long: u16, v: f32| Tick { out, long, color: shade(v), alpha: if v > 0.015 { 32 } else { 0 } };
    // The edge of the glass catches it too.
    let edge = Ring { turn: 0, width: 32, joined: true, ticks: core::array::from_fn(|i| tick(5 * 8, 0, seen(place(i)))) };
    l.ring(&edge, 32);
    let marks = Ring {
        turn: 0,
        width: 38,
        joined: false,
        ticks: core::array::from_fn(|i| if i % 5 == 0 { tick(0, 0, 0.0) } else { tick(15 * 8, 7 * 8, 0.06 + 0.94 * seen(place(i))) }),
    };
    l.ring(&marks, 32);

    let digit = TITLE_28.ink('0');
    for i in 1..=12u32 {
        let place = i as f32 / 12.0;
        let turn = (i * 65536 / 12) as u16;
        let (dx, dy) = trig::direction(turn);
        let (x, y) = (MID + ((dx * 124 + 8192) >> 14), MID + ((dy * 124 + 8192) >> 14));
        (f.at)(l, y);
        hand(l, turn, 148, 167, 4 * 16, 0, shade(0.06 + 0.94 * seen(place)), 32);
        let near = lit(place, hour, 0.075).max(lit(place, lamp, 0.16) * on);
        let mut text = crate::text::Str::<4>::new();
        text.number(i);
        l.text_at(x, y - (digit.y0 + digit.y1) / 2, Align::Center, TITLE_28, text.as_str(), shade((near * 1.6).max(0.06)), 32);
    }

    (f.at)(l, MID);
    for (every, long) in [(12 * 3_600_000, 92), (3_600_000, 140)] {
        let turn = turned(f.time, every);
        hand(l, turn, 14, long / 2 + 4, 4 * 16, 0, mix(BLACK, f.c.ink, 6), 32);
        for (wide, alpha) in [(17, 2), (13, 4), (10, 6)] {
            hand(l, turn, long / 2 - (wide - 7) / 2, long + (wide - 7) / 2, wide * 16, 0, f.c.accent, alpha);
        }
        hand(l, turn, long / 2, long, 7 * 16, 0, f.c.hand, 32);
    }
    hand(l, f.second, -26, 160, 30, 0, mix(BLACK, f.c.ink, 24), 32);
    l.disc(MID * 16, MID * 16, 12 * 16, f.c.hand, 32);
    l.disc(MID * 16, MID * 16, 5 * 16, rgb(0), 32);
}
