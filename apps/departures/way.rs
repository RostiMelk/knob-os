//! How far off it is: it drives around the edge of the glass to the stop at the
//! top, and leaves when it's time.

use gfx::trig::direction;
use gfx::{List, MARKS, Ring, Tick, rgb};

use crate::anim::{Spring, Step, lerp, smooth};
use crate::stage::MID;
use crate::text::Str;
use crate::{BLACK, WHITE};

/// All the way around, in ms. Whatever's further off waits at the start.
const AROUND: f32 = 15.0 * 60_000.0;
const START: f32 = 0.09;
const STOP: f32 = 0.985;
/// Out of sight, right behind the stop.
const HIDDEN: f32 = 0.02;
const LEAVES_MS: f32 = 1300.0;
/// To the middle of the track.
const R: f32 = 164.0;

pub struct Way {
    at: Spring,
    /// Which one, by its line and its time, and whether it was at the stop.
    on: Option<(Str<8>, u32)>,
    there: bool,
    /// So far past the stop, 0..=1.
    gone: Option<f32>,
}

fn turn(at: f32) -> u16 {
    (at * 65536.0) as i32 as u16
}

impl Way {
    pub const fn new() -> Way {
        Way { at: Spring::new(HIDDEN, 5.0), on: None, there: false, gone: None }
    }

    /// The next one comes from the start.
    pub fn restart(&mut self) {
        (self.on, self.gone) = (None, None);
        self.at.jump(HIDDEN);
    }

    /// `next` is what they wait for and when, `left` ms from now.
    pub fn tick(&mut self, line: Str<8>, when: u32, left: u32, by: Step) -> bool {
        if self.on != Some((line, when)) {
            // Another line's is just somewhere else on the same way.
            let left = self.there && self.on.is_some_and(|(before, _)| before == line);
            self.gone = (left && !by.calm).then_some(0.0);
            self.on = Some((line, when));
        }
        if let Some(gone) = &mut self.gone {
            *gone += by.ms as f32 / LEAVES_MS;
            if *gone < 1.0 {
                return true;
            }
            self.gone = None;
            self.at.jump(HIDDEN);
        }
        // For its last minute it says "now", and stands there.
        let left = left.saturating_sub(60_000);
        self.there = left == 0;
        let to = 1.0 - left as f32 / AROUND;
        self.at.to = lerp(START, STOP, to.max(0.0));
        // Second by second it needs no gliding, which would keep the chip awake.
        if (self.at.to - self.at.at).abs() < 0.002 {
            self.at.jump(self.at.to);
        }
        self.at.step(by)
    }

    pub fn draw(&self, l: &mut List, color: u16) {
        const CARS: i32 = 3;
        const APART: f32 = 23.0 / (R * core::f32::consts::TAU);
        let gone = self.gone.unwrap_or(0.0);
        let at = self.at.at + 0.14 * smooth(gone);
        let seen = (1.0 - gone) * ((at - HIDDEN) * 24.0).clamp(0.0, 1.0);

        let (front, back) = (at + APART * 0.75, at - APART * (CARS as f32 - 0.25));
        let mut ring = Ring { width: 96, ..Ring::NONE };
        for (i, tick) in ring.ticks.iter_mut().enumerate().skip(1) {
            let here = i as f32 / 60.0;
            let over = [0.0, 1.0].iter().any(|more| (back..front).contains(&(here + more)));
            let (color, alpha) = if here < at { (color, 32) } else { (rgb(0x4a4a50), 26) };
            *tick = Tick { out: ((180.0 - R) * 8.0) as u16, long: 0, color, alpha: if over { lerp(alpha as f32, 0.0, seen) as u8 } else { alpha } };
        }
        l.ring(&ring, 32);

        let stop = (MID * 16, (MID - R as i32) * 16);
        for (r, color) in [(8, WHITE), (4, BLACK)] {
            l.bar(stop, stop, r * 32, color, 32);
        }
        for car in 0..CARS {
            draw_car(l, at - car as f32 * APART, 1.0, color, (seen * 32.0) as u32);
        }
    }
}

/// `big` of its size, `at` so far around.
fn draw_car(l: &mut List, at: f32, big: f32, color: u16, alpha: u32) {
    let out = direction(turn(at));
    // From the middle of the car, `along` the track and `off` it, in px.
    let place = |along: f32, off: f32| {
        let (along, r) = (along * big, R + off * big);
        let x = (out.0 as f32 * r - out.1 as f32 * along) / 1024.0;
        let y = (out.1 as f32 * r + out.0 as f32 * along) / 1024.0;
        (MID * 16 + x as i32, MID * 16 + y as i32)
    };
    let wide = |px: f32| (px * big * 16.0) as i32;
    for off in [-3.0, 3.0] {
        l.bar(place(-6.0, off), place(6.0, off), wide(10.0), color, alpha);
    }
    for along in [-4.5, 4.5] {
        l.bar(place(along, -1.2), place(along, 1.2), wide(6.0), WHITE, alpha);
    }
}

/// The same in an icon, where everything is fewer and larger. Nothing drives
/// without a time.
pub fn draw_small(l: &mut List, left: Option<u32>, color: u16) {
    const BIG: f32 = 2.3;
    const APART: f32 = 0.054;
    const DOTS: usize = 30;
    let at = left.map(|left| lerp(START + APART, 0.95, 1.0 - (left as f32 / AROUND).min(1.0)));
    let mut ring = Ring { width: 11 * 16, ..Ring::NONE };
    for (i, tick) in ring.ticks.iter_mut().enumerate().step_by(MARKS / DOTS).skip(1) {
        let here = i as f32 / MARKS as f32;
        let over = at.is_some_and(|at| (at - APART * 1.75..at + APART * 0.75).contains(&here));
        let (color, alpha) = if at.is_some_and(|at| here < at) { (color, 32) } else { (WHITE, 8) };
        *tick = Tick { out: ((180.0 - R) * 8.0) as u16, long: 0, color, alpha: if over { 0 } else { alpha } };
    }
    l.ring(&ring, 32);
    let stop = (MID * 16, (MID - R as i32) * 16);
    for (r, color) in [(18, WHITE), (9, BLACK)] {
        l.bar(stop, stop, r * 32, color, 32);
    }
    if let Some(at) = at {
        draw_car(l, at - APART, BIG, color, 32);
        draw_car(l, at, BIG, color, 32);
    }
}
