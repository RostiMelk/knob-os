//! What the knob shows while nothing plays: a clock and the weather, taking
//! turns, or the timer for as long as one runs.
//!
//! One face leaves upward and the next rises from below, top to bottom like a
//! wave, so that no place on the screen ever shows two of them.

use gfx::mix;
use gfx::{Align, H, List, Rect, W, rgb, trig};

use crate::alarms;
use crate::anim::{Spring, Step, fade};
use crate::assets::{self, DEGREES, ICONS_18, NUMERALS, SKY_26, TEXT_16, TEXT_22};
use crate::host::{Sky, USUAL_DAY, Weather};
use crate::services::Services;
use crate::stage::{self, PLAIN};
use crate::text::Str;
use crate::{BLACK, WHITE};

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

const EXIT_MS: f32 = 160.0;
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
const WAKE_DETENTS: i32 = 3;
const WAKE_MS: u32 = 900;

const MID: i32 = W / 2;

#[derive(Clone, Copy, PartialEq)]
struct Palette {
    sky: u16,
    ink: u16,
    hand: u16,
}

const fn palette(sky: u32, ink: u32, hand: u32) -> Palette {
    Palette { sky: rgb(sky), ink: rgb(ink), hand: rgb(hand) }
}

const MORNING: Palette = palette(0xf0ae62, 0x2e1c0a, 0xffffff);
const DAY: Palette = palette(0x58935f, 0x0a0a0a, 0xffffff);
const EVENING: Palette = palette(0xd99a9e, 0x4a1e26, 0x5e1f2c);
/// Dim on purpose: numbers this large still read, and the room stays dark.
const NIGHT: Palette = palette(0x141a2c, 0x4e5b82, 0xaeb8d6);

const HOUR: u16 = 60;

/// `minute` is of the day, and so are when the sun rises and sets.
fn colors(minute: u16, sun: Option<(u16, u16)>) -> Palette {
    // Dark at bedtime, even in a summer when the sun stays up.
    if !(5 * HOUR..23 * HOUR).contains(&minute) {
        return NIGHT;
    }
    let (rise, set) = sun.unwrap_or(USUAL_DAY);
    match minute {
        m if m < rise || m >= set => NIGHT,
        m if m < rise + 3 * HOUR => MORNING,
        m if m + 2 * HOUR >= set => EVENING,
        _ => DAY,
    }
}

/// A numeral that gives a little when the knob turns, and springs back.
#[derive(Clone, Copy)]
struct Numeral {
    /// Along the dial, clockwise, in px.
    off: f32,
    /// Px per ms.
    speed: f32,
    /// Where it's pushed to.
    lean: f32,
    /// On its way: how much, and in how many ms.
    push: (f32, u32),
    /// Keeps leaning for this long.
    held: u32,
}

const STILL: Numeral = Numeral { off: 0.0, speed: 0.0, lean: 0.0, push: (0.0, 0), held: 0 };

impl Numeral {
    const MOST: f32 = 14.0;

    fn step(&mut self, by: Step) -> bool {
        const RATE: f32 = 0.0138;
        const DAMPING: f32 = 0.28;
        if by.calm {
            *self = STILL;
            return false;
        }
        if self.push.0 != 0.0 {
            self.push.1 = self.push.1.saturating_sub(by.ms);
            if self.push.1 == 0 {
                self.lean = (self.lean + self.push.0).clamp(-Self::MOST, Self::MOST);
                self.push.0 = 0.0;
                self.held = 80;
            }
        }
        let mut left = by.ms.min(40);
        while left > 0 {
            let part = left.min(4);
            let dt = part as f32;
            let pull = RATE * RATE * (self.lean - self.off) - 2.0 * DAMPING * RATE * self.speed;
            self.speed += pull * dt;
            self.off = (self.off + self.speed * dt).clamp(-Self::MOST, Self::MOST);
            if self.held > 0 {
                self.held = self.held.saturating_sub(part);
            } else {
                self.lean *= 1.0 - dt / 100.0;
            }
            left -= part;
        }
        let moving = self.push.0 != 0.0 || self.lean.abs() > 0.3 || self.off.abs() > 0.3 || self.speed.abs() > 0.005;
        if !moving {
            *self = STILL;
        }
        moving
    }
}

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
    /// 12, 3, 6 and 9.
    numerals: [Numeral; 4],
    /// How far it's been turned, and when that started.
    turned: (i32, u32),
    /// What the hands point at, in ms since midnight.
    time: u32,
    /// How long the sky has been moving.
    sky: u32,
}

impl Idle {
    pub const fn new() -> Idle {
        Idle {
            face: Face::App,
            was: Face::App,
            left: 0.0,
            since: CHANGE_MS,
            side: 0,
            palette: (DAY, DAY, Spring::new(1.0, 5.0)),
            numerals: [STILL; 4],
            turned: (0, 0),
            time: 0,
            sky: 0,
        }
    }

    pub fn is_on(&self) -> bool {
        self.face != Face::App
    }

    /// Nothing of the app is left to see.
    pub fn covers(&self) -> bool {
        self.is_on() && self.app().0 == 0.0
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
        self.numerals = [STILL; 4];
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

    /// The knob turned. Says whether that was meant to wake it.
    pub fn turn(&mut self, by: i32, now: u32) -> bool {
        if now.wrapping_sub(self.turned.1) > WAKE_MS {
            self.turned = (0, now);
        }
        self.turned.0 += by;
        if self.turned.0.abs() >= WAKE_DETENTS {
            self.turned = (0, 0);
            return true;
        }
        for (i, n) in self.numerals.iter_mut().enumerate() {
            // One after another, the way it was turned.
            let place = if by > 0 { i } else { 3 - i } as u32;
            if n.push.0 == 0.0 {
                n.push.1 = place * 45 + 1;
            }
            n.push.0 += 9.0 * by as f32;
        }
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
                Face::Clock if self.since > CLOCK_MS && s.weather.is_some() => Face::Weather,
                Face::Weather if self.since <= WEATHER_MS && s.weather.is_some() => Face::Weather,
                _ => Face::Clock,
            };
            self.go(next, 0);
        }
        let now = colors((time / 60_000) as u16, s.weather.and_then(|w| w.sun));
        let (to, from, share) = &mut self.palette;
        if *to != now {
            *from = *to;
            *to = now;
            share.jump(if self.was == Face::App && self.since == 0 { 1.0 } else { 0.0 });
            share.to = 1.0;
        }
        let mut busy = share.step(by) | (self.since < CHANGE_MS);
        for n in &mut self.numerals {
            busy |= n.step(by);
        }
        let drifts = self.face == Face::Weather && !by.calm && s.weather.is_some_and(|w| w.look.is_some());
        if drifts && !covered {
            self.sky = self.sky.wrapping_add(by.ms);
        }
        // The hands sweep.
        busy | ((self.face == Face::Clock || drifts) && !covered)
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

    /// The color behind it, unless that's the app's.
    pub fn ground(&self, s: &Services) -> Option<u16> {
        match self.face {
            Face::App => None,
            Face::Clock => Some(self.palette.0.sky),
            Face::Weather => Some(s.weather.map_or(PLAIN, |_| s.shade)),
            Face::Timer => Some(PLAIN),
        }
    }

    /// `seen` of it shows. `timer` draws that.
    pub fn draw(&self, l: &mut List, s: &Services, seen: f32, mut timer: impl FnMut(&mut List)) {
        let was = if self.since < CHANGE_MS { self.was } else { Face::App };
        // The sky goes under what leaves, as there's no seeing through it.
        let faces = if self.face == Face::Weather { [self.face, was] } else { [was, self.face] };
        for face in faces {
            let at = |l: &mut List, y: i32| {
                let (part, shift) = self.seen(face, y);
                l.alpha = (part * seen * 32.0) as u8;
                l.offset = if self.side == 0 { (0, shift) } else { (shift, 0) };
            };
            match face {
                Face::App => {}
                Face::Clock => self.draw_clock(l, s, at),
                Face::Weather => {
                    if let Some(w) = &s.weather {
                        draw_weather(l, w, self.time, self.sky, at);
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

    fn draw_clock(&self, l: &mut List, s: &Services, at: impl Fn(&mut List, i32)) {
        let (to, from, share) = &self.palette;
        let part = (share.at * 32.0) as u32;
        let (ink, hand) = (mix(from.ink, to.ink, part), mix(from.hand, to.hand, part));
        for (which, n) in self.numerals.iter().enumerate() {
            draw_numeral(l, which, n.off as i32, ink, &at);
        }
        if let Some(c) = &s.clock {
            const DAYS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
            let mut date = Str::<12>::from(DAYS[c.weekday as usize % 7]);
            date.push(" ");
            date.number(c.day as u32);
            // Between the 9 and the 6.
            at(l, MID + 88);
            l.text_at(MID - 88, MID + 88 - TEXT_16.line_height() / 2, Align::Center, TEXT_16, date.as_str(), ink, 32);
        }
        // To the right, below or above the 3.
        let mut fact = |y: i32, icon: &str, text: &str| {
            let x = MID + 88 - (24 + TEXT_16.measure(text)) / 2;
            at(l, y);
            l.text_at(x, y - ICONS_18.line_height() / 2, Align::Left, ICONS_18, icon, ink, 32);
            l.text_at(x + 24, y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, text, ink, 32);
        };
        if let Some(left) = s.next_alarm().filter(|left| *left <= alarms::DAY) {
            let mut text = Str::<8>::new();
            text.hours(((self.time + left) % alarms::DAY / 60_000) as u16);
            fact(MID + 88, assets::BELL, text.as_str());
        }
        if let Some(left) = s.system.power.low() {
            let mut text = Str::<8>::new();
            text.number(left as u32);
            text.push("%");
            fact(MID - 88, stage::battery(left), text.as_str());
        }
        at(l, MID);
        // Whatever the hands move past is drawn again, so they only move once
        // it shows.
        let turn = |every: u32, step: u32| ((self.time % every) as f32 / every as f32 * 65536.0) as u32 / step * step;
        let time = self.time / 33 * 33;
        let second = ((time % 60_000) as f32 / 60_000.0 * 65536.0) as u16;
        for (turn, long) in [(turn(12 * 3_600_000, 16), 94), (turn(3_600_000, 16), 156)] {
            draw_line(l, turn as u16, 0, 22, 3 * 16, hand);
            draw_line(l, turn as u16, 22, long, 11 * 16, hand);
        }
        draw_line(l, second, -26, 162, 35, hand);
        l.round(Rect::sized(MID - 6, MID - 6, 12, 12), 6, hand, 32);
        l.round(Rect::sized(MID - 2, MID - 2, 4, 4), 2, fade(from.sky, to.sky, share.at), 32);
    }
}

/// Part of a hand, round ends and all, between two distances from the middle.
fn draw_line(l: &mut List, turn: u16, from: i32, to: i32, width: i32, color: u16) {
    let (dx, dy) = trig::direction(turn);
    let at = |r: i32| (MID * 16 + (dx * r >> 14), MID * 16 + (dy * r >> 14));
    l.bar(at(from * 16 + width / 2), at(to * 16 - width / 2), width, color, 32);
}

/// How far the ink of each is from the edge it stands at, for all of them to
/// come equally close to the round glass.
const EDGES: [i32; 4] = [19, 17, 13, 16];

fn draw_numeral(l: &mut List, which: usize, off: i32, ink: u16, at: &impl Fn(&mut List, i32)) {
    let (first, box_) = {
        let of = |c| NUMERALS.ink(c);
        match which {
            0 => {
                let (one, two) = (of('1'), of('2'));
                // Set tight, as large type should be.
                let step = NUMERALS.measure("1") - 8;
                (Some(step), one.union(two.shift(step, 0)))
            }
            1 => (None, of('3')),
            2 => (None, of('6')),
            _ => (None, of('9')),
        }
    };
    let (w, h) = (box_.w(), box_.h());
    let edge = EDGES[which];
    let (x, y) = match which {
        0 => (MID - w / 2 + off, edge),
        1 => (W - edge - w, MID - h / 2 + off),
        2 => (MID - w / 2 - off, H - edge - h),
        _ => (edge, MID - h / 2 - off),
    };
    at(l, y + h / 2);
    let (x, y) = (x - box_.x0, y - box_.y0);
    let mut put = |x, text| l.text_at(x, y, Align::Left, NUMERALS, text, ink, 32);
    match first {
        Some(step) => {
            put(x, "1");
            put(x + step, "2");
        }
        None => _ = put(x, ["", "3", "6", "9"][which]),
    }
}

fn draw_weather(l: &mut List, w: &Weather, time: u32, sky: u32, at: impl Fn(&mut List, i32)) {
    if let Some(look) = w.look {
        at(l, MID);
        l.offset = (0, 0);
        // Clouds take their time. What falls doesn't.
        let falls = look.falls.rain > 0 || look.falls.snow > 0;
        l.sky(gfx::sky::Sky { look, t: if falls { sky } else { sky / 33 * 33 } }, 32);
    }
    let minute = (time / 60_000) as u16;
    let mut text = Str::<24>::new();
    text.hours(minute);
    at(l, 50);
    stage::line(l, 50, TEXT_22, text.as_str(), WHITE, 32);

    // Only the digits are centered. The minus and the degree sign hang off
    // either side, so that the number stays put as they come and go.
    text.clear();
    text.number(w.degrees.unsigned_abs() as u32);
    let (first, last) = (text.as_str().chars().next().unwrap_or('0'), text.as_str().chars().last().unwrap_or('0'));
    let wide = DEGREES.measure(text.as_str());
    let left = DEGREES.ink(first).x0;
    let right = wide - DEGREES.measure(text.as_str().get(text.as_str().len() - 1..).unwrap_or("")) + DEGREES.ink(last).x1;
    let digit = DEGREES.ink('0');
    let (x, y) = (MID - (left + right) / 2, 130 - (digit.y0 + digit.y1) / 2);
    text.push("°");
    at(l, 130);
    // It's glass: some of the sky comes through, and it throws a soft shadow.
    for (dy, color, alpha) in [(3, BLACK, 6), (0, WHITE, 29)] {
        l.text_at(x, y + dy, Align::Left, DEGREES, text.as_str(), color, alpha);
        if w.degrees < 0 {
            let minus = DEGREES.ink('-');
            l.text_at(MID - (right - left) / 2 - 7 - minus.x1, y + dy, Align::Left, DEGREES, "-", color, alpha);
        }
    }

    let (icon, words) = look(w.sky, w.night);
    let wide = TEXT_22.measure(words) + 34;
    at(l, 206);
    l.text_at(MID - wide / 2, 206 - 13, Align::Left, SKY_26, icon, WHITE, 32);
    l.text_at(MID - wide / 2 + 34, 206 - TEXT_22.line_height() / 2, Align::Left, TEXT_22, words, WHITE, 32);

    text.clear();
    text.push("H:");
    text.signed(w.high as i32);
    text.push("°  L:");
    text.signed(w.low as i32);
    text.push("°");
    at(l, 232);
    stage::line(l, 232, TEXT_16, text.as_str(), WHITE, 32);

    let mut fact = |x: i32, icon: &str, value: &str| {
        at(l, 278);
        stage::icon(l, x, 266, SKY_26, icon, WHITE, 32);
        l.text_at(x, 293 - TEXT_16.line_height() / 2, Align::Center, TEXT_16, value, WHITE, 32);
    };
    if let Some((rise, set)) = w.sun {
        // Whichever comes next.
        let rises = !(rise..set).contains(&minute);
        text.clear();
        text.hours(if rises { rise } else { set });
        fact(MID - 76, if rises { assets::SUNRISE } else { assets::SUNSET }, text.as_str());
    }
    text.clear();
    text.number(w.wind as u32);
    text.push(" m/s");
    fact(if w.sun.is_some() { MID } else { MID - 44 }, assets::WIND, text.as_str());
    text.clear();
    text.number(w.damp as u32);
    text.push("%");
    fact(if w.sun.is_some() { MID + 76 } else { MID + 44 }, assets::DROPLETS, text.as_str());
}

fn look(sky: Sky, night: bool) -> (&'static str, &'static str) {
    match sky {
        Sky::Clear => (if night { assets::MOON } else { assets::SUN }, if night { "Clear" } else { "Sunny" }),
        Sky::Fair => (if night { assets::CLOUD_MOON } else { assets::CLOUD_SUN }, "Mostly clear"),
        Sky::Partly => (if night { assets::CLOUD_MOON } else { assets::CLOUD_SUN }, "Partly cloudy"),
        Sky::Cloudy => (assets::CLOUD, "Cloudy"),
        Sky::Fog => (assets::FOG, "Fog"),
        Sky::Drizzle => (assets::DRIZZLE, "Light rain"),
        Sky::Rain => (assets::RAIN, "Rain"),
        Sky::Showers => (assets::RAIN, "Showers"),
        Sky::Thunder => (assets::LIGHTNING, "Thunder"),
        Sky::Snow => (assets::SNOW, "Snow"),
        Sky::SnowShowers => (assets::SNOW, "Snow showers"),
        Sky::Sleet => (assets::SNOW, "Sleet"),
    }
}
