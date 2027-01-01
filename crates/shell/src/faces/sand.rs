//! Hours pressed into sand. The hand of the seconds sweeps them away, and they
//! come back once it has passed. Turning the knob rakes it all the way round.

use gfx::{List, Sand, glow, sand, trig, wide};

use super::{Face, MID, turned};
use crate::anim::{Step, smooth};
use crate::{assets, rgb};

const RAKE_MS: u32 = 2600;
/// As long as it takes the rake to touch the sand, and to come off it.
const DROP_MS: f32 = 160.0;
/// Over how much of the way round sand falls back behind it.
const EDGE: f32 = 0.02;
/// As long as the hand takes to get all the way round.
const ROUND_MS: u32 = 60_000;
/// How far from the middle the innermost tooth is, how far apart they are and
/// how many, in px. `assets/faces/sand.py` has the lines they leave.
const TEETH: (i32, i32, i32) = (50, 11, 12);

/// The hand of the seconds, once it's the rake, and what that left. The hand
/// smooths it again.
#[derive(Clone, Copy)]
pub struct Rake {
    /// Where the hand was, in turns, and since when.
    at: f32,
    ms: u32,
    /// Which way it goes, or 0 if it never did.
    way: i32,
    /// How much there was already, clockwise from the hand.
    had: f32,
}

impl Rake {
    pub const NONE: Rake = Rake { at: 0.0, ms: 0, way: 0, had: 0.0 };

    pub fn start(&mut self, way: i32, second: f32) {
        if self.way != 0 && self.ms < RAKE_MS {
            return;
        }
        *self = Rake { at: second, ms: 0, way: way.signum(), had: self.raked(second).sweep };
    }

    pub fn step(&mut self, by: Step) -> bool {
        if self.way == 0 {
            return false;
        }
        self.ms += by.ms;
        if by.calm {
            self.ms = self.ms.max(RAKE_MS);
        }
        if self.ms > ROUND_MS {
            self.way = 0;
        }
        self.ms < RAKE_MS
    }

    /// What's raked, and where the hand is that does it, when it would be at
    /// `second` otherwise.
    fn raked(&self, second: f32) -> Raked {
        let still = Raked { from: second, sweep: 0.0, hand: second, down: 0.0, way: self.way };
        if self.way == 0 {
            return still;
        }
        // It ends where the hand is by then, which is a little further.
        let more = RAKE_MS as f32 / ROUND_MS as f32;
        if self.ms < RAKE_MS {
            let (ms, all) = (self.ms as f32, RAKE_MS as f32);
            let down = (ms / DROP_MS).min((all - ms) / DROP_MS).clamp(0.0, 1.0);
            let far = smooth((ms - DROP_MS * 0.6) / (all - DROP_MS * 1.2)) * (1.0 + self.way as f32 * more);
            let hand = self.at + far * self.way as f32;
            return match self.way {
                1.. => {
                    let sweep = far.max(self.had).min(1.0);
                    Raked { from: self.at + (far - 1.0).max(0.0), sweep, hand, down, ..still }
                }
                _ => Raked { from: hand, sweep: (far + self.had).min(1.0), hand, down, ..still },
            };
        }
        // Where it starts is where it ended, unless that's where it came from.
        let left = 1.0 - if self.way > 0 { 0.0 } else { more } - (self.ms - RAKE_MS) as f32 / ROUND_MS as f32;
        Raked { sweep: left.max(0.0), ..still }
    }
}

/// Clockwise, all in turns.
struct Raked {
    from: f32,
    sweep: f32,
    hand: f32,
    /// How far the teeth are in the sand, 0..=1.
    down: f32,
    way: i32,
}

/// As an angle of `gfx`.
fn angle(turns: f32) -> u16 {
    (turns * 65536.0) as i32 as u16
}

/// How deep the hour at `place` is, with the hand at `second`.
fn deep(place: f32, second: f32, rake: &Raked) -> u8 {
    let past = |a: f32| {
        let v = a + 2.0;
        v - v as i32 as f32
    };
    // A rake leaves nothing of what it went over.
    let inside = past(place - rake.from);
    let left = if inside < rake.sweep { 1.0 - (inside.min(rake.sweep - inside) / EDGE).min(1.0) } else { 1.0 };
    let since = past(second - place);
    let share = if since > 0.982 { (1.0 - since) / 0.018 } else { (since - 0.1) / 0.2 };
    (share.clamp(0.0, 1.0) * left * sand::DEEP as f32) as u8
}

pub fn draw(l: &mut List, f: &Face) {
    let (dark, light) = (wide(f.c.ink), wide(f.c.sky));
    let stops = [dark, glow::blend(dark, light, 0.6), light, glow::blend(light, 0xfffaf0, if f.c.dark { 0.25 } else { 0.72 })];
    let shades = core::array::from_fn(|i| {
        let t = i as f32 / 5.0;
        let from = (t as usize).min(2);
        rgb(glow::blend(stops[from], stops[from + 1], t - from as f32))
    });
    let second = f.second as f32 / 65536.0;
    let rake = f.hours.rake.raked(second);
    let all = Sand {
        map: assets::sand(),
        shades,
        hours: core::array::from_fn(|i| deep(i as f32 / 12.0, second, &rake)),
        from: angle(rake.from),
        sweep: (rake.sweep.min(1.0) * 65536.0) as u32,
        soft: (angle(EDGE), angle(EDGE)),
    };
    (f.at)(l, MID);
    l.sand(&all, 32);

    let both = [(turned(f.time, 12 * 3_600_000), 92), (turned(f.time, 3_600_000), 138)];
    // The light comes from the upper left, and is soft.
    for (turn, long) in both {
        for (grows, alpha) in [(5, 4), (0, 7)] {
            stick(l, turn, (22 - grows / 2, long + grows / 2), 13 + grows, (5, 6), 0, alpha);
        }
    }
    for (turn, long) in both {
        stick(l, turn, (0, 26), 4, (0, 0), glow::blend(wide(f.c.hand), 0, 0.25), 32);
        stick(l, turn, (22, long), 14, (0, 0), glow::blend(wide(f.c.hand), 0, 0.22), 32);
        stick(l, turn, (23, long - 1), 11, (0, 0), wide(f.c.hand), 32);
        stick(l, turn, (26, long - 5), 3, (-2, -2), glow::blend(wide(f.c.hand), 0xffffff, 0.16), 32);
    }

    let hand = angle(rake.hand);
    let way = if rake.down > 0.0 { rake.way } else { 1 };
    // What it drags along settles behind it.
    for i in 0..9u32 {
        let life = ((f.time / 33 * 33 + i * 211) % 620) as f32 / 620.0;
        let r = 58.0 + (i * 47 % 105) as f32;
        let behind = (2.0 + life * (9.0 + (i % 4) as f32 * 3.0)) / (r * 6.283) * way as f32;
        let (dx, dy) = trig::direction(hand.wrapping_sub(angle(behind)));
        let at = |d: i32| MID * 16 + ((d as f32 * r) as i32 >> 10);
        let color = if i % 3 == 0 { stops[1] } else { stops[3] };
        l.disc(at(dx), at(dy), 30 + (i as i32 % 3) * 9, rgb(color), ((1.0 - life) * 30.0) as u32);
    }
    let wood = wide(f.c.accent);
    let wider = (rake.down * 4.0) as i32;
    stick(l, hand, (-28, 164), 5 + wider, (2, 3), 0, 5);
    stick(l, hand, (-28, 164), 3 + wider, (2, 3), 0, 6);
    if rake.down > 0.0 {
        // Its teeth reach back from it, to where the lines start.
        let (dx, dy) = trig::direction(hand);
        let (first, apart, count) = TEETH;
        for r in (0..count).map(|i| first + i * apart) {
            let at = |back: f32| {
                let back = (back * 16.0) as i32 * way;
                (MID * 16 + (dx * r >> 10) + (dy * back >> 14), MID * 16 + (dy * r >> 10) - (dx * back >> 14))
            };
            l.bar(at(0.0), at(3.0 + 6.0 * rake.down), 56, rgb(glow::blend(wood, 0, 0.28)), 32);
        }
        stick(l, hand, (TEETH.0 - 8, 180), 3 + wider, (0, 0), wood, 32);
    }
    stick(l, hand, (-28, 164), 3, (0, 0), wood, 32);
    l.disc(MID * 16 + 24, MID * 16 + 32, 17 * 16, 0, 7);
    l.disc(MID * 16, MID * 16, 15 * 16, f.c.accent, 32);
    l.disc(MID * 16, MID * 16, 6 * 16, rgb(stops[3]), 32);
}

/// Between two distances from the middle, `off` to the right and down, all in
/// px.
fn stick(l: &mut List, turn: u16, (from, to): (i32, i32), width: i32, off: (i32, i32), color: u32, alpha: u32) {
    let (dx, dy) = trig::direction(turn);
    let at = |r: i32| ((MID + off.0) * 16 + (dx * r >> 10), (MID + off.1) * 16 + (dy * r >> 10));
    l.bar(at(from + width / 2), at(to - width / 2), width * 16, rgb(color), alpha);
}
