//! One finger, from where it lands to where it lifts.

use crate::FLICK;

/// How far a finger wanders without meaning to.
const SLOP: i32 = 12;
const SWIPE: i32 = 44;
const HOLD_MS: u32 = 420;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Swipe {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub struct Touch {
    start: (i32, i32),
    pub at: (i32, i32),
    since: u32,
    /// It hasn't moved enough to be anything but a tap or a hold.
    pub still: bool,
    /// The last few places it was, to tell its speed.
    trail: [(u32, i32, i32); 4],
}

impl Touch {
    pub fn new(x: i32, y: i32, now: u32) -> Touch {
        Touch { start: (x, y), at: (x, y), since: now, still: true, trail: [(now, x, y); 4] }
    }

    pub fn moved(&mut self, x: i32, y: i32, now: u32) {
        self.at = (x, y);
        self.trail.rotate_left(1);
        self.trail[3] = (now, x, y);
        let (dx, dy) = self.way();
        self.still &= dx.abs().max(dy.abs()) <= SLOP;
    }

    /// From where it landed.
    pub fn way(&self) -> (i32, i32) {
        (self.at.0 - self.start.0, self.at.1 - self.start.1)
    }

    pub fn held(&self, now: u32) -> bool {
        self.still && now.wrapping_sub(self.since) >= HOLD_MS
    }

    /// Pixels per second over the last moments, across and down. Brought back
    /// to where it started it means nothing, however fast.
    pub fn speed(&self, now: u32) -> (f32, f32) {
        let recent = self.trail.iter().filter(|p| now.wrapping_sub(p.0) <= 90);
        let Some(&(t, x, y)) = recent.min_by_key(|p| p.0) else { return (0.0, 0.0) };
        let ms = now.wrapping_sub(t).max(8) as f32;
        let speed = |way: i32, by: i32| if way.abs() < 24 { 0.0 } else { by as f32 * 1000.0 / ms };
        let (dx, dy) = self.way();
        (speed(dx, self.at.0 - x), speed(dy, self.at.1 - y))
    }

    /// What it was if it lifts now.
    pub fn swipe(&self, now: u32) -> Option<Swipe> {
        let ((dx, dy), (vx, vy)) = (self.way(), self.speed(now));
        let fast = vx.abs().max(vy.abs()) > FLICK;
        if self.still || !fast && dx.abs().max(dy.abs()) < SWIPE {
            return None;
        }
        Some(match (dx.abs() > dy.abs(), dx > 0, dy > 0) {
            (true, true, _) => Swipe::Right,
            (true, false, _) => Swipe::Left,
            (false, _, true) => Swipe::Down,
            (false, _, false) => Swipe::Up,
        })
    }
}
