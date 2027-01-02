//! What the knob shows while nothing plays: the clock of their choice and the
//! weather, taking turns, or the timer for as long as one runs.
//!
//! One face leaves upward and the next rises from below, top to bottom like a
//! wave, so that no place on the screen ever shows two of them.

use gfx::{H, List};

use crate::anim::{Spring, Step};
use crate::faces::{self, Hours, Palette, colors};
use crate::ground::Ground;
use crate::services::Services;
use crate::stage::PLAIN;
use crate::weather::Outlook;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    /// None of them: the app in front.
    App,
    Clock,
    Weather,
    Timer,
}

const CLOCK_MS: u32 = 20_000;
const WEATHER_MS: u32 = 10_000;

const EXIT_MS: f32 = 130.0;
/// How much later the bottom of the screen follows the top.
const EXIT_WAVE_MS: f32 = 100.0;
const EXIT_SHIFT: f32 = -10.0;
const ENTER_MS: f32 = 360.0;
const ENTER_DELAY_MS: f32 = 130.0;
/// The app leaves in one piece, and nothing comes until it's gone.
const AFTER_APP_MS: f32 = 200.0;
const ENTER_WAVE_MS: f32 = 160.0;
const ENTER_SHIFT: f32 = 16.0;
/// Sent sideways by a finger, they go further.
const SWIPE_EXIT: f32 = 24.0;
const SWIPE_ENTER: f32 = 40.0;
const CHANGE_MS: u32 = (AFTER_APP_MS + ENTER_WAVE_MS + ENTER_MS) as u32;

/// Turned this far in one go, someone wants the app and didn't just bump it.
const WAKE_DETENTS: i32 = 2;
const WAKE_MS: u32 = 1500;

pub struct Idle {
    face: Face,
    /// The one leaving.
    was: Face,
    /// How much of that there was to see when it had to go.
    left: f32,
    /// How long ago `face` took over, in ms.
    since: u32,
    /// They go up, or with a finger: -1 left, 1 right.
    side: i32,
    palette: (Palette, Palette, Spring),
    hours: Hours,
    /// How far it's been turned, and when that started.
    turned: (i32, u32),
    /// What the hands point at, in ms since midnight.
    time: u32,
    outlook: Outlook,
    stays: bool,
}

impl Idle {
    pub const fn new() -> Idle {
        Idle {
            face: Face::App,
            was: Face::App,
            left: 0.0,
            since: CHANGE_MS,
            side: 0,
            palette: (faces::DAY, faces::DAY, Spring::new(1.0, 5.0)),
            hours: Hours::new(),
            turned: (0, 0),
            time: 0,
            outlook: Outlook::new(),
            stays: false,
        }
    }

    /// The clock and the weather don't take turns anymore.
    pub fn stay(&mut self) {
        self.stays = true;
    }

    pub fn is_on(&self) -> bool {
        self.face != Face::App
    }

    pub fn face(&self) -> Face {
        self.face
    }

    fn go(&mut self, to: Face, side: i32) {
        if to == self.face {
            return;
        }
        let seen = self.seen(self.face, H / 2).0;
        // One that hadn't come up yet makes no difference to the one leaving.
        if seen > 0.05 || to == self.was {
            self.was = self.face;
            self.left = seen;
            self.since = 0;
        }
        self.face = to;
        self.side = side;
        self.hours = Hours::new();
        if to == Face::Weather {
            self.outlook = Outlook::new();
        }
    }

    /// Someone wants to see it now. It comes in as something else leaves.
    pub fn show(&mut self, s: &Services) {
        let Some(time) = s.time() else { return };
        self.vanish();
        self.face = if s.timer.running { Face::Timer } else { Face::Clock };
        (self.left, self.since, self.side, self.time) = (0.0, 0, 0, time);
        let now = colors(s.preferences.watch, (time / 60_000) as u16, s.weather.as_ref().and_then(|w| w.sun));
        (self.palette.0, self.palette.1) = (now, now);
        self.hours = Hours::new();
    }

    pub fn wake(&mut self) {
        self.go(Face::App, 0);
    }

    /// The same, but something else covers up the change.
    pub fn vanish(&mut self) {
        (self.face, self.was, self.since) = (Face::App, Face::App, CHANGE_MS);
    }

    /// The other face now. They keep taking turns from there.
    pub fn swipe(&mut self, side: i32, s: &Services) {
        match self.face {
            Face::Clock if s.weather.is_some() => self.go(Face::Weather, side),
            Face::Weather => self.go(Face::Clock, side),
            _ => {}
        }
    }

    /// The knob turned. Says whether that was meant to wake it. The weather has
    /// hours to go through instead.
    pub fn turn(&mut self, by: i32, now: u32, s: &mut Services) -> bool {
        if self.face == Face::Weather {
            self.outlook.turn(by, self.time, s);
            return false;
        }
        if now.wrapping_sub(self.turned.1) > WAKE_MS {
            self.turned = (0, now);
        }
        self.turned.0 += by;
        if self.turned.0.abs() >= WAKE_DETENTS {
            self.turned = (0, 0);
            return true;
        }
        self.hours.nudge(by);
        false
    }

    /// `rests` is whether it should show anything at all. Under something else
    /// the hands stand still, for `covered`.
    pub fn tick(&mut self, by: Step, rests: bool, covered: bool, s: &Services) -> bool {
        self.since = self.since.saturating_add(by.ms);
        if by.calm {
            self.since = self.since.max(CHANGE_MS);
        }
        let Some(time) = s.time().filter(|_| rests) else {
            self.wake();
            return self.since < CHANGE_MS;
        };
        if !covered {
            self.time = time;
            let next = match self.face {
                _ if s.timer.running => Face::Timer,
                Face::Clock if self.since > CLOCK_MS && !self.stays && s.weather.is_some() => Face::Weather,
                Face::Weather if (self.since <= WEATHER_MS || self.stays || self.outlook.is_read()) && s.weather.is_some() => Face::Weather,
                _ => Face::Clock,
            };
            self.go(next, 0);
        }
        let now = colors(s.preferences.watch, (time / 60_000) as u16, s.weather.as_ref().and_then(|w| w.sun));
        let (to, from, share) = &mut self.palette;
        if *to != now {
            *from = *to;
            *to = now;
            share.jump(if self.was == Face::App && self.since == 0 { 1.0 } else { 0.0 });
            share.to = 1.0;
        }
        let mut busy = share.step(by) | (self.since < CHANGE_MS);
        // Not before there's any of them to see.
        if self.face == Face::Clock && self.since > ENTER_DELAY_MS as u32 {
            busy |= self.hours.step(by, self.time);
        }
        if self.face == Face::Weather && let Some(w) = &s.weather {
            busy |= self.outlook.tick(by, w, self.time, self.since, covered);
        }
        let sweeps = self.face == Face::Clock && s.preferences.watch.sweeps();
        busy | (sweeps && !covered)
    }

    /// How much of a face there is to see at a height on the screen, 0..=1, and
    /// how far it's off its place.
    fn seen(&self, face: Face, y: i32) -> (f32, i32) {
        let down = y as f32 / H as f32;
        let since = self.since as f32;
        if face == self.face {
            let delay = if self.was == Face::App { AFTER_APP_MS } else { ENTER_DELAY_MS };
            let t = ((since - delay - ENTER_WAVE_MS * down) / ENTER_MS).clamp(0.0, 1.0);
            let rest = (1.0 - t) * (1.0 - t) * (1.0 - t);
            let far = if self.side == 0 { ENTER_SHIFT } else { -SWIPE_ENTER * self.side as f32 };
            (t, (far * rest) as i32)
        } else if face == self.was {
            let t = ((since - EXIT_WAVE_MS * down) / EXIT_MS).clamp(0.0, 1.0);
            let far = if self.side == 0 { EXIT_SHIFT } else { SWIPE_EXIT * self.side as f32 };
            ((1.0 - t) * self.left, (far * t) as i32)
        } else {
            (0.0, 0)
        }
    }

    /// How much there is of the app, and how far down.
    pub fn app(&self) -> (f32, i32) {
        self.seen(Face::App, H / 2)
    }

    /// What's behind it, unless that's the app's.
    pub fn ground(&self, s: &Services) -> Option<Ground> {
        Some(match self.face {
            Face::App => return None,
            Face::Clock => Ground::Plain(self.palette.0.sky),
            Face::Weather => s.weather.as_ref().map_or(Ground::Plain(PLAIN), |w| self.outlook.ground(w, self.time)),
            Face::Timer => Ground::Plain(PLAIN),
        })
    }

    /// `seen` of it shows. `timer` draws that.
    pub fn draw(&self, l: &mut List, s: &Services, seen: f32, mut timer: impl FnMut(&mut List)) {
        let was = if self.since < CHANGE_MS { self.was } else { Face::App };
        // What fills the screen goes under what leaves, as there's no seeing
        // through it.
        let fills = self.face == Face::Clock && s.preferences.watch.fills();
        let faces = if fills { [self.face, was] } else { [was, self.face] };
        for face in faces {
            let at = |l: &mut List, y: i32| {
                let (part, shift) = self.seen(face, y);
                l.alpha = (part * seen * 32.0) as u8;
                l.offset = if self.side == 0 { (0, shift) } else { (shift, 0) };
            };
            match face {
                Face::App => {}
                Face::Clock => {
                    let (to, from, share) = &self.palette;
                    faces::draw(s.preferences.watch, l, s, self.time, &self.hours, &from.toward(to, share.at), &at);
                }
                Face::Weather => {
                    if let Some(w) = &s.weather {
                        self.outlook.draw(l, w, self.time, self.since, at);
                    }
                }
                Face::Timer => {
                    at(l, H / 2);
                    timer(l);
                }
            }
        }
        l.alpha = 32;
        l.offset = (0, 0);
    }
}
