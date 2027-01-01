//! What it's like outside. The next twelve hours are around the edge, each where
//! a clock has it: how light it will be, and how much falls. The sun or the moon
//! is where the hour hand would be, and turning the knob takes it along.

use gfx::glow::{COLORS, blend};
use gfx::{Align, Glow, List, MARKS, Ring, Tick, W, rgb, trig};

use crate::anim::{Spring, Step, lerp, sine, smooth};
use crate::assets::{self, SKY_26, TEXT_18, TEXT_22, TITLE_28};
use crate::ground::Ground;
use crate::host::{HOURS, Hour, Sky, USUAL_DAY, Weather};
use crate::services::Services;
use crate::stage::{self, QUIET, Roll};
use crate::text::Str;
use crate::WHITE;

const MID: i32 = W / 2;
/// From the middle to the sun, in px.
const FAR: f32 = 147.0;
/// Once around a clock, in minutes, and a day.
const AROUND: i32 = 720;
const DAY: i32 = 1440;
/// From one mark to the next.
const EACH: i32 = AROUND / MARKS as i32;

/// It goes back to now when nobody has turned it for this long, and the clock
/// may take over a little later.
const READ_MS: u32 = 7000;
const DONE_MS: u32 = 10_000;

/// Behind it all, and how far from the sun there's more than that.
const DARK: u32 = 0x0b0b0d;
const REACH: i32 = 270;

const SUNNY: u32 = 0xffc440;
const NIGHTLY: u32 = 0x5c70be;
const MOONLIT: u32 = 0xe8edff;
/// Clouds, by night and by day.
const GRAY: (u32, u32) = (0x4c5470, 0xbcc4d0);
const WET: u32 = 0x4aa0ff;
const WHITER: u32 = 0xffffff;

pub struct Outlook {
    /// How many hours from now they're looking at.
    ahead: usize,
    /// For how long nobody has turned it.
    quiet: u32,
    /// Where the sun is on its way there.
    at: Spring,
    roll: Roll,
    /// How long things have been falling.
    falls: u32,
}

/// What an hour looks like.
#[derive(Clone, Copy)]
struct Mood {
    mark: u32,
    sky: u32,
    sun: u32,
    light: f32,
    /// How much falls, 0..=1, and whether that's snow.
    wet: f32,
    snows: bool,
}

/// How much of the sky is covered, 0..=1.
fn clouds(sky: Sky) -> f32 {
    match sky {
        Sky::Clear => 0.0,
        Sky::Fair => 0.25,
        Sky::Partly => 0.55,
        _ => 1.0,
    }
}

fn snows(sky: Sky) -> bool {
    matches!(sky, Sky::Snow | Sky::SnowShowers | Sky::Sleet)
}

fn falls(hour: &Hour) -> bool {
    hour.rain > 0 || snows(hour.sky) || matches!(hour.sky, Sky::Drizzle | Sky::Rain | Sky::Showers | Sky::Thunder)
}

/// How light it is, 0..=1, and how much that's from a sun near the ground.
fn light(w: &Weather, minute: i32) -> (f32, f32) {
    const TWILIGHT: f32 = 80.0;
    let (rise, set) = w.sun.unwrap_or(USUAL_DAY);
    let up = (minute - rise as i32).min(set as i32 - minute) as f32;
    let low = (1.0 - up.abs() / TWILIGHT).max(0.0);
    (smooth(up / TWILIGHT + 0.5), low * low)
}

impl Mood {
    #[inline(never)]
    fn of(w: &Weather, hour: &Hour, minute: i32) -> Mood {
        let (light, low) = light(w, minute.rem_euclid(DAY));
        let gray = smooth((clouds(hour.sky) - 0.35) / 0.5);
        let snows = snows(hour.sky);
        // A few millimeters are a lot for an hour.
        let wet = if falls(hour) { (0.25 + hour.rain as f32 / 40.0).min(1.0) } else { 0.0 };
        let wash = (wet * 2.5).min(1.0);
        let by_day = match snows {
            true => blend(0x7f8fa6, 0x9fb2d0, wash),
            false => blend(blend(0x3f97ff, 0x7f8fa6, gray), 0x35567f, wash),
        };
        let by_night = blend(0x1a2c6a, by_day, 0.2 * gray);
        let falling = if snows { WHITER } else { WET };
        let shines = blend(SUNNY, 0xbec6d2, gray);
        Mood {
            mark: blend(blend(blend(NIGHTLY, SUNNY, light), blend(GRAY.0, GRAY.1, light), gray), falling, wash),
            sky: blend(blend(by_night, by_day, light), 0xb0558f, low * (1.0 - 0.75 * gray)),
            sun: blend(shines, if snows { 0xdfe7f2 } else { 0x78b9ff }, wash),
            light,
            wet,
            snows,
        }
    }

    #[inline(never)]
    fn toward(&self, to: &Mood, t: f32) -> Mood {
        let near = if t < 0.5 { self } else { to };
        // Between rain and snow there's a little of neither.
        let wet = match self.snows == to.snows {
            true => lerp(self.wet, to.wet, t),
            false => near.wet * (1.0 - 2.0 * t).abs(),
        };
        Mood {
            mark: blend(self.mark, to.mark, t),
            sky: blend(self.sky, to.sky, t),
            sun: blend(self.sun, to.sun, t),
            light: lerp(self.light, to.light, t),
            wet,
            snows: near.snows,
        }
    }
}

/// Which hour of the forecast this is. It may be a little early or late.
fn first(w: &Weather, minute: i32) -> usize {
    let i = (minute / 60 - w.starts as i32).rem_euclid(HOURS as i32) as usize;
    if i > HOURS - 4 { 0 } else { i }
}

// Kept apart, or the clocks would no longer fit in the chip's cache.
impl Outlook {
    pub const fn new() -> Outlook {
        Outlook { ahead: 0, quiet: DONE_MS, at: Spring::new(0.0, 16.0), roll: Roll::new(), falls: 0 }
    }

    /// Someone still looks at it.
    pub fn is_read(&self) -> bool {
        self.quiet < DONE_MS
    }

    pub fn turn(&mut self, by: i32, time: u32, s: &mut Services) {
        let Some(w) = &s.weather else { return };
        self.quiet = 0;
        let count = HOURS - first(w, minute(time));
        if let Some(to) = stage::step(self.ahead, by, count, s) {
            self.ahead = to;
            self.at.to = to as f32;
        }
    }

    /// `since` is how long it's been on.
    #[inline(never)]
    pub fn tick(&mut self, by: Step, w: &Weather, time: u32, since: u32, covered: bool) -> bool {
        self.quiet = self.quiet.saturating_add(by.ms).min(DONE_MS);
        if self.quiet > READ_MS {
            self.ahead = 0;
            self.at.to = 0.0;
        }
        let moves = self.at.step(by) | self.roll.amount(self.hour(w, time).degrees.unsigned_abs() as u32, by);
        let now = first(w, minute(time)) + self.ahead;
        let wet = !by.calm && !covered && w.hours.iter().skip(now).take(13).any(falls);
        if wet {
            self.falls = self.falls.wrapping_add(by.ms);
        }
        moves | wet | (!by.calm && since < GROWN_MS)
    }

    fn hour<'a>(&self, w: &'a Weather, time: u32) -> &'a Hour {
        &w.hours[(first(w, minute(time)) + self.ahead).min(HOURS - 1)]
    }

    /// How many minutes from now the sun is at. Every hour but this one starts
    /// with its first minute.
    fn minutes(&self, now: i32) -> i32 {
        (self.at.at * 60.0) as i32 - ((now % 60) as f32 * self.at.at.min(1.0)) as i32
    }

    /// What it looks like so many minutes from now.
    fn mood(moods: &[Mood; HOURS + 1], w: &Weather, now: i32, ahead: i32) -> Mood {
        let at = (first(w, now) as i32 * 60 + now % 60 + ahead).clamp(0, HOURS as i32 * 60 - 1);
        let i = (at / 60) as usize;
        moods[i].toward(&moods[i + 1], (at % 60) as f32 / 60.0)
    }

    fn moods(w: &Weather) -> [Mood; HOURS + 1] {
        core::array::from_fn(|i| Mood::of(w, &w.hours[i.min(HOURS - 1)], (w.starts as i32 + i as i32) * 60))
    }

    /// Where the sun is, in 1/16 px.
    fn sun(&self, now: i32) -> (i32, i32) {
        let turn = (now + self.minutes(now)).rem_euclid(AROUND) as u32 * 65536 / AROUND as u32;
        let (x, y) = trig::direction(turn as u16);
        let far = |v: i32| MID * 16 + ((v as f32 / 16384.0) * FAR * 16.0) as i32;
        (far(x), far(y))
    }

    /// It's lighter around the sun.
    #[inline(never)]
    pub fn ground(&self, w: &Weather, time: u32) -> Ground {
        let now = minute(time);
        let mood = Self::mood(&Self::moods(w), w, now, self.minutes(now));
        let (x, y) = self.sun(now);
        let near = if mood.light > 0.5 { mood.sun } else { MOONLIT };
        let around = lerp(0.3, 0.5, mood.light) * (1.0 - 0.5 * mood.wet);
        let mut glow = Glow::halo(x >> 4, y >> 4, REACH, DARK, mood.sky, 0.66);
        for (i, color) in glow.colors.iter_mut().enumerate() {
            let t = (1.0 - i as f32 * REACH as f32 / (COLORS as f32 - 1.0) / 46.0).max(0.0);
            *color = blend(*color, near, around * t * t);
        }
        Ground::Live(glow)
    }

    #[inline(never)]
    pub fn draw(&self, l: &mut List, w: &Weather, time: u32, since: u32, at: impl Fn(&mut List, i32)) {
        let now = minute(time);
        let moods = Self::moods(w);
        let ahead = self.minutes(now);
        at(l, MID);
        self.ring(l, &moods, w, now, since);

        let mood = Self::mood(&moods, w, now, ahead);
        let (x, y) = self.sun(now);
        at(l, y >> 4);
        if mood.light > 0.5 {
            l.disc(x, y, 24 * 16, rgb(mood.sun), 32);
        } else {
            l.text_at(x >> 4, (y >> 4) - SKY_26.line_height() / 2, Align::Center, SKY_26, assets::MOON_FULL, rgb(blend(MOONLIT, mood.sun, mood.wet)), 32);
        }

        let hour = self.hour(w, time);
        let i = (first(w, now) + self.ahead).min(HOURS - 1);
        let mut text = Str::<24>::new();
        text.hours(if self.ahead == 0 { now } else { (w.starts as i32 + i as i32) % 24 * 60 } as u16);
        at(l, 100);
        stage::line(l, 100, TEXT_22, text.as_str(), WHITE, QUIET);
        at(l, 163);
        stage::degrees(l, 163, hour.degrees, &self.roll);
        let night = if self.ahead == 0 && i == 0 { w.night } else { light(w, (w.starts as i32 + i as i32) % 24 * 60 + 30).0 < 0.5 };
        at(l, 228);
        stage::line(l, 228, TITLE_28, look(hour.sky, night).1, WHITE, 32);
        at(l, 257);
        stage::line(l, 257, TEXT_18, next(w, i).as_str(), WHITE, QUIET);
    }

    /// The hours from the sun on. They come up one after another.
    #[inline(never)]
    fn ring(&self, l: &mut List, moods: &[Mood; HOURS + 1], w: &Weather, now: i32, since: u32) {
        // In 1/8 px, and 1/16.
        const OUT: f32 = 97.0;
        const APART: f32 = 72.0;
        const SHORT: f32 = 38.0;
        const WIDE: i32 = 68;
        let none = Ring { width: WIDE, ..Ring::NONE };
        // Snow is dots, up to three for each.
        let (mut marks, mut more) = (none, [none; 2]);
        let t = (self.falls / 33 * 33) as f32 / 1000.0;
        let from = self.minutes(now);
        let mut snow = false;
        for i in 0..MARKS {
            let mut ahead = (i as i32 * EACH - now).rem_euclid(AROUND);
            if ahead < from - EACH / 2 {
                ahead += AROUND;
            }
            let far = (ahead - from).rem_euclid(AROUND);
            // Room for the sun.
            let near = far.min(AROUND - far) as f32 / EACH as f32;
            let known = (first(w, now) as i32 * 60 + now % 60 + ahead) < HOURS as i32 * 60;
            let grown = smooth((since as f32 - 260.0 - far as f32 * 0.7) / 260.0);
            let alpha = smooth((near - 1.0) / 1.0) * grown * if known { lerp(32.0, 15.0, far as f32 / AROUND as f32) } else { 4.0 };
            let mood = Self::mood(moods, w, now, ahead);
            let color = rgb(mood.mark);
            let wave = sine(t * 5.0 - i as f32 * 1.9);
            if mood.snows && mood.wet > 0.0 && known {
                snow = true;
                let sway = sine(t * 2.0 + i as f32 * 1.3) * 5.0;
                let dots = 1.0 + mood.wet * 2.4;
                marks.ticks[i] = Tick { out: (OUT + 5.0 + sway) as u16, long: 0, color, alpha: alpha as u8 };
                for (k, ring) in more.iter_mut().enumerate() {
                    let there = (dots - 1.0 - k as f32).clamp(0.0, 1.0);
                    ring.ticks[i] = Tick { out: (OUT + 5.0 + sway + APART * (k + 1) as f32) as u16, long: 0, color, alpha: (alpha * there) as u8 };
                }
            } else {
                let long = SHORT + if known { mood.wet * (108.0 + 30.0 * wave) } else { 0.0 };
                marks.ticks[i] = Tick { out: OUT as u16, long: (long * (0.3 + 0.7 * grown)) as u16, color, alpha: alpha as u8 };
            }
        }
        l.ring(&marks, 32);
        if snow {
            more.iter().for_each(|ring| l.ring(ring, 32));
        }
    }
}

/// Until the last of the marks has come up.
const GROWN_MS: u32 = 260 + AROUND as u32 * 7 / 10 + 260;

fn minute(time: u32) -> i32 {
    (time / 60_000) as i32 % DAY
}

/// What's going to change in the twelve hours from that one on, or how warm it
/// gets if nothing falls.
fn next(w: &Weather, from: usize) -> Str<24> {
    let hours = &w.hours[from..(from + 13).min(HOURS)];
    let now = &hours[0];
    let mut text = Str::new();
    if let Some(i) = hours.iter().position(|h| falls(h) != falls(now)) {
        text.push(if falls(now) { "Stops at " } else if snows(hours[i].sky) { "Snow at " } else { "Rain at " });
        text.hours((w.starts as usize + from + i) as u16 % 24 * 60);
        return text;
    }
    if falls(now) {
        text.push("For hours");
        return text;
    }
    let most = hours.iter().map(|h| h.degrees).max().unwrap_or(now.degrees);
    let least = hours.iter().map(|h| h.degrees).min().unwrap_or(now.degrees);
    let (way, to) = if most > now.degrees { ("Dry, up to ", most) } else { ("Dry, down to ", least) };
    text.push(if most == least { "Dry for hours" } else { way });
    if most != least {
        text.signed(to as i32);
        text.push("°");
    }
    text
}

/// Its icon, and what it's called.
pub fn look(sky: Sky, night: bool) -> (&'static str, &'static str) {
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
