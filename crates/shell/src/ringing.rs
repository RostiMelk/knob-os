//! Something rings, over whatever else there is, until someone answers.

use gfx::{Align, List, Zoom};

use crate::alarms::DAY;
use crate::anim::{Spring, Step, lerp, sine};
use crate::drawer::Drawer;
use crate::services::{Ring, Rings, Services};
use crate::stage::{self, MID, ORANGE};
use crate::text::Str;
use crate::{BLACK, WHITE, assets};

/// How long there's to see of what they chose.
const AGAIN_MS: u32 = 1500;
const DONE_MS: u32 = 850;
const MINUTE: u32 = 60_000;

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Snooze,
    Stop,
}

pub(crate) struct Ringing {
    pub drawer: Drawer,
    /// What rang last.
    pub what: Rings,
    at: Option<u16>,
    missed: bool,
    answer: Option<Answer>,
    /// How long ago that was.
    since: u32,
    /// From two buttons to one.
    merged: Spring,
    /// How wide the one they picked is.
    wide: Spring,
    quiet: Spring,
}

impl Ringing {
    pub const fn new() -> Ringing {
        Ringing {
            drawer: Drawer::from_bottom(),
            what: Rings::Timer,
            at: None,
            missed: false,
            answer: None,
            since: 0,
            merged: Spring::bouncy(0.0, 15.0, 0.3),
            wide: Spring::bouncy(0.0, 15.0, 0.3),
            quiet: Spring::new(0.0, 6.0),
        }
    }

    /// The button they picked swallows the other.
    pub fn answered(&mut self, snoozes: bool) {
        self.answer = Some(if snoozes { Answer::Snooze } else { Answer::Stop });
        self.since = 0;
        self.merged.to = 1.0;
        self.quiet.to = 1.0;
        self.wide.jump(stage::LEFT.w as f32);
        (self.wide.to, self.wide.speed) = if snoozes { (150.0, 500.0) } else { (40.0, 900.0) };
    }

    /// They still see what they answered.
    pub fn holds(&self) -> bool {
        self.answer.is_some_and(|answer| self.since < if answer == Answer::Snooze { AGAIN_MS } else { DONE_MS })
    }

    /// Enough of that.
    pub fn close(&mut self) {
        self.since = self.since.max(AGAIN_MS);
        self.drawer.close();
    }

    pub fn tick(&mut self, by: Step, glass: bool, ring: Option<&Ring>) -> bool {
        self.since = self.since.saturating_add(by.ms);
        if let Some(ring) = ring {
            (self.what, self.at, self.missed) = (ring.what, ring.at, ring.missed);
            self.answer = None;
            self.merged.jump(0.0);
            self.quiet.jump(0.0);
            self.drawer.open();
        } else if !self.holds() {
            self.drawer.close();
        }
        self.drawer.tick(by, glass) | self.merged.step(by) | self.wide.step(by) | self.quiet.step(by) | self.holds()
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        self.drawer.draw(l, |l| {
            if self.missed {
                return self.draw_missed(l, s);
            }
            let since = s.ring.as_ref().filter(|_| !s.preferences.calm).map(|r| s.now().wrapping_sub(r.since));
            self.draw_marks(l, since);
            self.draw_time(l, since, s);
            self.draw_buttons(l, s);
            if s.ring.as_ref().is_some_and(|r| r.unheard) {
                stage::line(l, 290, assets::TEXT_16, "Ringing only here", WHITE, stage::QUIET);
            }
        });
    }

    /// It rang, and nobody came.
    fn draw_missed(&self, l: &mut List, s: &Services) {
        stage::ticks(l, 0.0, ORANGE, 32);
        stage::line(l, 108, assets::TEXT_16, if self.what == Rings::Alarm { "Missed alarm" } else { "Timer ended" }, ORANGE, 32);
        match self.at {
            Some(at) => stage::hours(l, stage::CLOCK_Y, at, [32, 32], stage::STILL),
            None => stage::clock(l, stage::CLOCK_Y, 0, stage::STILL),
        }
        stage::MIDDLE.draw(l, s, "", "OK", None);
    }

    /// While it rings, light runs down both sides of them every other second.
    fn draw_marks(&self, l: &mut List, since: Option<u32>) {
        const ROUND_MS: u32 = 1900;
        const LATER_MS: f32 = 260.0;
        let left = match (self.answer, self.what) {
            (Some(Answer::Snooze), Rings::Alarm) => 9,
            (Some(Answer::Snooze), Rings::Timer) => 5,
            _ => 60,
        };
        stage::marks(l, ORANGE, |i| {
            let down = i.min(60 - i) as f32 / 30.0;
            let wave = |ms: f32| {
                let part = (ms - down * 430.0) / 330.0;
                if (0.0..1.0).contains(&part) { sine(part * core::f32::consts::PI) } else { 0.0 }
            };
            let lit = since.map_or(0.0, |ms| {
                let ms = (ms % ROUND_MS) as f32;
                wave(ms).max(wave(ms - LATER_MS) * 0.75)
            });
            match self.answer {
                // They go out from the top.
                Some(Answer::Stop) => (0.72 * (1.0 + down - self.since as f32 / 420.0).clamp(0.0, 1.0), 32),
                Some(Answer::Snooze) => (0.72, if i < left { 32 } else { lerp(32.0, 8.0, self.quiet.at) as u32 }),
                None => (0.72 + lit * 0.5, 26 + (lit * 6.0) as u32),
            }
        });
    }

    fn draw_time(&self, l: &mut List, since: Option<u32>, s: &Services) {
        let ink = lerp(32.0, if self.answer == Some(Answer::Stop) { 12.0 } else { 20.0 }, self.quiet.at) as u32;
        match self.what {
            Rings::Timer => {
                stage::minutes(l, 108, s.timer.total);
                stage::clock(l, stage::CLOCK_Y, 0, stage::STILL);
            }
            Rings::Alarm => {
                // It shakes, then waits for the next time around.
                let shake = since.map(|ms| (ms % 1900) as f32).filter(|ms| *ms < 1100.0);
                let shake = shake.map_or(0.0, |ms| sine(ms / 24.0) * 4.0 * (1.0 - ms / 1100.0));
                l.zoomed(Zoom { size: 256, x: MID * 16 + (shake * 16.0) as i32, y: 96 * 16 }, |l| {
                    stage::icon(l, MID, MID, assets::ICONS_38, assets::BELL, gfx::mix(ORANGE, WHITE, (self.quiet.at * 16.0) as u32), 32);
                });
                stage::hours(l, stage::CLOCK_Y, (s.time().unwrap_or(0) / MINUTE) as u16, [ink; 2], stage::STILL);
            }
        }
        if self.answer == Some(Answer::Snooze) && !s.preferences.calm {
            for i in 0..3 {
                let part = (self.since as f32 / 1500.0 + i as f32 / 3.0) % 1.0;
                let zoom = Zoom { size: lerp(190.0, 300.0, part) as i32, x: ((MID as f32 + 26.0 + part * 30.0) * 16.0) as i32, y: ((90.0 - part * 44.0) * 16.0) as i32 };
                let seen = sine(part * core::f32::consts::PI) * self.quiet.at * 28.0;
                l.zoomed(zoom, |l| stage::line(l, MID, assets::TEXT_18, "z", WHITE, seen as u32));
            }
        }
    }

    fn draw_buttons(&self, l: &mut List, s: &Services) {
        let Some(answer) = self.answer else {
            stage::LEFT.draw(l, s, "", "Snooze", None);
            return stage::RIGHT.draw(l, s, "", "Stop", Some(ORANGE));
        };
        let (mut picked, mut other) = (stage::LEFT, stage::RIGHT);
        let mut looks = [None, Some(ORANGE)];
        if answer == Answer::Stop {
            (picked, other) = (other, picked);
            looks.reverse();
        }
        let merged = self.merged.at;
        let gone = 1.0 - merged * 2.4;
        if gone > 0.03 {
            let other = stage::Button::new(lerp(other.x as f32, MID as f32, merged) as i32, other.y, lerp(other.w as f32, 40.0, merged) as i32);
            other.fill(l, looks[1], 0.0, (gone * 32.0) as u32);
        }
        let picked = stage::Button::new(lerp(picked.x as f32, MID as f32, merged) as i32, picked.y, self.wide.at.max(40.0) as i32);
        picked.fill(l, looks[0], 0.0, 32);
        let y = picked.y;
        match answer {
            Answer::Snooze => {
                let ms = match self.what {
                    Rings::Alarm => s.alarms.snoozed(s.now()).unwrap_or(0),
                    Rings::Timer => s.timer.left,
                };
                let mut until = Str::<16>::from("Until ");
                match s.time() {
                    Some(now) => until.hours(((now + ms) % DAY / MINUTE) as u16),
                    None => until = Str::from("Snoozed"),
                }
                let seen = ((self.wide.at - 112.0) / 30.0).clamp(0.0, 1.0);
                l.text_at(picked.x, y - assets::TEXT_16.line_height() / 2, Align::Center, assets::TEXT_16, until.as_str(), WHITE, (seen * 32.0) as u32);
            }
            Answer::Stop => {
                let seen = ((self.since as f32 - 160.0) / 160.0).clamp(0.0, 1.0);
                let zoom = Zoom { size: lerp(120.0, 256.0, seen) as i32, x: picked.x * 16, y: y * 16 };
                l.zoomed(zoom, |l| stage::icon(l, MID, MID, assets::ICONS_26, assets::CHECK, BLACK, (seen * 32.0) as u32));
            }
        }
    }
}
