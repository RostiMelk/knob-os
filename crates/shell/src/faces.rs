//! The clocks there are to choose from, for while nothing plays.

use gfx::{Align, H, List, Metal, Rect, Shade, W, Zoom, glow, mix, rgb, trig};

use crate::alarms;
use crate::anim::{Spring, Step, fade, smooth};
use crate::assets::{self, CONTOUR, HOURS, ICONS_18, NUMERALS, SUNBURST, TEXT_16, TEXT_18, TITLE_28, TRACK};
use crate::host::{Clock, USUAL_DAY, Watch};
use crate::services::Services;
use crate::stage;
use crate::text::Str;
use crate::BLACK;

mod bloom;
mod bubble;
mod glance;
mod prism;
mod sand;
mod spotlight;

const MID: i32 = W / 2;

/// Told how high up something is before it's drawn.
type At<'a> = &'a dyn Fn(&mut List, i32);

/// What there is to know for those with a file of their own.
struct Face<'a> {
    time: u32,
    /// Where the hand of the seconds points.
    second: u16,
    hours: &'a Hours,
    c: &'a Palette,
    at: At<'a>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub sky: u16,
    ink: u16,
    hand: u16,
    /// The hand of the seconds, and what goes with it.
    accent: u16,
    dark: bool,
}

impl Palette {
    const fn of(sky: u32, ink: u32, hand: u32) -> Palette {
        Palette { sky: rgb(sky), ink: rgb(ink), hand: rgb(hand), accent: rgb(hand), dark: false }
    }

    const fn with(self, accent: u32) -> Palette {
        Palette { accent: rgb(accent), ..self }
    }

    const fn dark(self) -> Palette {
        Palette { dark: true, ..self }
    }

    pub fn toward(&self, to: &Palette, part: f32) -> Palette {
        let some = |from, to| mix(from, to, (part * 32.0) as u32);
        Palette {
            sky: fade(self.sky, to.sky, part),
            ink: some(self.ink, to.ink),
            hand: some(self.hand, to.hand),
            accent: some(self.accent, to.accent),
            dark: to.dark,
        }
    }
}

const MORNING: Palette = Palette::of(0xf0ae62, 0x2e1c0a, 0xffffff);
pub const DAY: Palette = Palette::of(0x58935f, 0x0a0a0a, 0xffffff);
const EVENING: Palette = Palette::of(0xd99a9e, 0x4a1e26, 0xffffff);
/// Dim on purpose: numbers this large still read, and the room stays dark.
const NIGHT: Palette = Palette::of(0x141a2c, 0x4e5b82, 0xaeb8d6).dark();

const TRACK_DAY: Palette = Palette::of(0x000000, 0xffffff, 0xffffff).with(0xff9500);
const TRACK_NIGHT: Palette = Palette::of(0x000000, 0x6b7084, 0x9ba1b8).with(0xa8650a).dark();
const CONTOUR_DAY: Palette = Palette::of(0x000000, 0xffe9cd, 0xffffff).with(0xff453a);
const CONTOUR_NIGHT: Palette = Palette::of(0x000000, 0x6e6557, 0x9f9a92).with(0x9c2f28).dark();
const SPOT_DAY: Palette = Palette::of(0x000000, 0xeaf4ff, 0xffffff).with(0xbfe2ff);
const SPOT_NIGHT: Palette = Palette::of(0x000000, 0x7c858e, 0xa9b0b8).with(0x5f7180).dark();
const BUBBLE_DAY: Palette = Palette::of(0x000000, 0x2f86ff, 0xffffff);
const BUBBLE_NIGHT: Palette = Palette::of(0x000000, 0x123566, 0x9aa3b5).dark();
const PRISM_DAY: Palette = Palette::of(0x000000, 0xffffff, 0xffffff);
const PRISM_NIGHT: Palette = PRISM_DAY.dark();
const GLANCE_DAY: Palette = Palette::of(0x000000, 0xffffff, 0xffffff);
const GLANCE_NIGHT: Palette = GLANCE_DAY.dark();
/// Warm by day, and under the moon.
const SAND_DAY: Palette = Palette::of(0xd6b67c, 0x4f3513, 0x64452a).with(0xb98230);
const SAND_NIGHT: Palette = Palette::of(0x39404f, 0x0a0c12, 0x8d93a6).with(0x8a6f45).dark();
const PHOTO_DAY: Palette = Palette::of(0x000000, 0xffffff, 0xffffff);
const PHOTO_NIGHT: Palette = PHOTO_DAY.dark();
const STEEL_DAY: Palette = Palette::of(STEEL.0, 0xffffff, 0xffffff);
const STEEL_NIGHT: Palette = Palette::of(IRON.0, 0x8b91a3, 0xb4b9c9).dark();

/// In the shade, and in the light.
const STEEL: (u32, u32) = (0x222429, 0xb4b8c0);
const IRON: (u32, u32) = (0x0b0c10, 0x3d424f);
static BY_DAY: Metal = Metal::new(STEEL.0, STEEL.1);
static BY_NIGHT: Metal = Metal::new(IRON.0, IRON.1);

const HOUR: u16 = 60;

/// `minute` is of the day, and so are when the sun rises and sets.
pub fn colors(watch: Watch, minute: u16, sun: Option<(u16, u16)>) -> Palette {
    let (rise, set) = sun.unwrap_or(USUAL_DAY);
    // Dark at bedtime, even in a summer when the sun stays up.
    let night = !(5 * HOUR..23 * HOUR).contains(&minute) || !(rise..set).contains(&minute);
    let either = |day, dark| if night { dark } else { day };
    match watch {
        Watch::Quarters if night => NIGHT,
        Watch::Quarters if minute < rise + 3 * HOUR => MORNING,
        Watch::Quarters if minute + 2 * HOUR >= set => EVENING,
        Watch::Quarters => DAY,
        Watch::Track => either(TRACK_DAY, TRACK_NIGHT),
        Watch::Sunburst => either(STEEL_DAY, STEEL_NIGHT),
        Watch::Contour => either(CONTOUR_DAY, CONTOUR_NIGHT),
        Watch::Spotlight => either(SPOT_DAY, SPOT_NIGHT),
        Watch::Bloom => {
            let [top, bottom, deep] = bloom::COLORS[minute as usize / 60 % bloom::COLORS.len()].map(|c| if night { glow::blend(c, 0, 0.72) } else { c });
            let all = Palette::of(glow::blend(top, bottom, 0.5), deep, top).with(bottom);
            if night { all.dark() } else { all }
        }
        Watch::Bubble => either(BUBBLE_DAY, BUBBLE_NIGHT),
        Watch::Prism => either(PRISM_DAY, PRISM_NIGHT),
        Watch::Sand => either(SAND_DAY, SAND_NIGHT),
        Watch::Glance => either(GLANCE_DAY, GLANCE_NIGHT),
        Watch::Photo => either(PHOTO_DAY, PHOTO_NIGHT),
    }
}

/// How an hour gives a little when the knob turns, and springs back.
#[derive(Clone, Copy)]
struct Nudge {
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

const STILL: Nudge = Nudge { off: 0.0, speed: 0.0, lean: 0.0, push: (0.0, 0), held: 0 };

impl Nudge {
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

/// How heavy Contour's hours are, in px: the one it is now, the one before, and
/// so on back to the one that comes next.
const WEIGHTS: [f32; 12] = [16.0, 14.0, 12.1, 10.3, 8.7, 7.3, 6.0, 4.8, 3.9, 3.2, 2.6, 2.4];
/// From 12 on, how much of that fits without closing its gaps.
const ROOM: [f32; 12] = [0.82, 1.0, 1.0, 1.0, 1.0, 0.78, 0.8, 1.0, 1.0, 1.0, 0.75, 0.88];
const THIN: f32 = WEIGHTS[11];

/// Something that goes around the dial once when the knob turns.
struct Lap {
    /// Which way, or 0 if there's none.
    way: i32,
    /// For how long it has.
    ms: u32,
}

impl Lap {
    const MS: u32 = 1500;

    fn start(&mut self, way: i32) {
        if self.way == 0 {
            *self = Lap { way: way.signum(), ms: 0 };
        }
    }

    fn step(&mut self, by: Step) -> bool {
        self.ms += by.ms;
        if by.calm || self.ms >= Lap::MS {
            self.way = 0;
        }
        self.way != 0
    }

    /// How far it is, 1 being all the way round, and how strong its light.
    fn light(&self) -> (f32, f32) {
        if self.way == 0 {
            return (0.0, 0.0);
        }
        let t = self.ms as f32 / Lap::MS as f32;
        (self.way as f32 * smooth(t) + (self.way < 0) as i32 as f32, (t * 6.0).min((1.0 - t) * 4.0).min(1.0))
    }
}

/// What moves about a clock: the twelve hours, from 12 on, and what else some
/// have.
pub struct Hours {
    nudges: [Nudge; 12],
    weights: [f32; 12],
    /// Since it came up.
    ms: u32,
    lap: Lap,
    rake: sand::Rake,
    drift: prism::Drift,
    roll: stage::Roll,
    /// Where the hand of the seconds is, in turns.
    second: f32,
    /// How far each is open, and how far all of them lean.
    petals: [Spring; bloom::ALL],
    sway: Spring,
}

impl Hours {
    /// All of them thin: the weight comes to them.
    pub const fn new() -> Hours {
        Hours {
            nudges: [STILL; 12],
            weights: [THIN; 12],
            ms: 0,
            lap: Lap { way: 0, ms: 0 },
            rake: sand::Rake::NONE,
            drift: prism::Drift::new(),
            roll: stage::Roll::new(),
            second: 0.0,
            petals: [Spring::bouncy(0.0, 13.0, 0.45); bloom::ALL],
            sway: Spring::bouncy(0.0, 11.0, 0.75),
        }
    }

    /// The knob turned.
    pub fn nudge(&mut self, by: i32) {
        self.lap.start(by);
        self.rake.start(by, self.second);
        self.drift.push(by);
        self.sway.speed += by as f32 * 5.0;
        for (i, n) in self.nudges.iter_mut().enumerate() {
            // One after another, the way it was turned.
            let place = if by > 0 { i } else { 11 - i } as u32;
            if n.push.0 == 0.0 {
                n.push.1 = place * 15 + 1;
            }
            n.push.0 += 9.0 * by as f32;
        }
    }

    pub fn step(&mut self, by: Step, time: u32) -> bool {
        let hour = (time / 3_600_000) as usize;
        self.ms = self.ms.saturating_add(by.ms);
        self.second = (time % 60_000) as f32 / 60_000.0;
        let mut busy = self.lap.step(by) | self.rake.step(by) | self.drift.step(by) | self.sway.step(by);
        busy |= self.roll.hours((time / 60_000) as u16, by);
        for (i, petal) in self.petals.iter_mut().enumerate() {
            // Those that are open already come one after another.
            let open = bloom::opens(i, time) && self.ms >= i as u32 * 90;
            petal.to = open as i32 as f32;
            petal.rate = if open { 13.0 } else { 20.0 };
            busy |= petal.step(by);
        }
        for (i, (n, weight)) in self.nudges.iter_mut().zip(&mut self.weights).enumerate() {
            busy |= n.step(by);
            let age = (hour + 12 - i) % 12;
            let left = WEIGHTS[age] * ROOM[i] - *weight;
            if by.calm || left.abs() < 0.05 {
                *weight += left;
                continue;
            }
            let ms = by.ms as f32;
            *weight += left * ms / (ms + 120.0 + age as f32 * 25.0);
            busy = true;
        }
        busy
    }
}

pub fn draw(watch: Watch, l: &mut List, s: &Services, time: u32, hours: &Hours, c: &Palette, at: At) {
    // Whatever the hands move past is drawn again, so they only move once it
    // shows.
    let second = ((time / 33 * 33 % 60_000) as f32 / 60_000.0 * 65536.0) as u16;
    let face = Face { time, second, hours, c, at };
    match watch {
        Watch::Spotlight => spotlight::draw(l, &face),
        Watch::Bloom => bloom::draw(l, &face),
        Watch::Sand => sand::draw(l, &face),
        Watch::Bubble => bubble::draw(l, &face),
        Watch::Prism => prism::draw(l, s, &face),
        Watch::Glance => glance::draw(l, s, &face),
        Watch::Quarters => {
            for which in 0..4 {
                numeral(l, which, hours.nudges[which * 3].off as i32, c.ink, at);
            }
            if let Some(now) = &s.clock {
                // Between the 9 and the 6.
                at(l, MID + 88);
                l.text_at(MID - 88, MID + 88 - TEXT_16.line_height() / 2, Align::Center, TEXT_16, date(now, ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"]).as_str(), c.ink, 32);
            }
            // To the right, below or above the 3.
            facts(l, s, MID + 88, 88, c.ink, at);
            at(l, MID);
            hands(l, time, second, c, &Hands { hour: 94, minute: 156, wide: 11, second: 162, shadow: false });
        }
        Watch::Track => {
            at(l, MID);
            l.dial(TRACK, c.ink, 32);
            around(l, hours, TITLE_28, 139, 1, c.ink, at);
            if let Some(now) = &s.clock {
                let mut day = Str::<4>::new();
                day.number(now.day as u32);
                at(l, MID);
                l.text_at(MID + 88, MID - TEXT_16.line_height() / 2, Align::Center, TEXT_16, day.as_str(), c.accent, 32);
            }
            facts(l, s, MID, 66, c.ink, at);
            at(l, MID);
            hands(l, time, second, c, &Hands { hour: 88, minute: 150, wide: 11, second: 164, shadow: false });
        }
        Watch::Sunburst => {
            at(l, MID);
            l.shade(Shade { turn: second, metal: if c.dark { &BY_NIGHT } else { &BY_DAY } }, 32);
            l.dial(SUNBURST, c.ink, 32);
            around(l, hours, TEXT_16, 149, 5, c.ink, at);
            facts(l, s, MID, 52, c.ink, at);
            at(l, MID);
            hands(l, time, second, c, &Hands { hour: 88, minute: 150, wide: 11, second: 164, shadow: true });
        }
        Watch::Contour => {
            for (i, &(x, y, mark)) in CONTOUR.iter().enumerate() {
                at(l, y + mark.h as i32 / 2);
                // Turning the knob sends a swell around.
                let weight = hours.weights[i] + hours.nudges[i].off.abs().min(8.0) * 0.4 * ROOM[i];
                l.mark(x, y, mark, (weight.min(16.5 * ROOM[i]) * 16.0) as i32, c.ink, 32);
            }
            facts(l, s, MID, 60, c.ink, at);
            at(l, MID);
            hands(l, time, second, c, &Hands { hour: 74, minute: 112, wide: 12, second: 114, shadow: false });
        }
        Watch::Photo => {
            let photo = s.trial.or(s.photo);
            let ink = photo.map_or(c.ink, |p| p.ink);
            at(l, MID);
            // The clock comes once the photo is there, and goes before it: seen
            // through, neither would hide the other.
            let seen = l.alpha;
            l.alpha = (seen * 2).min(32);
            match photo {
                Some(photo) => l.photo(photo.picture, false, 32),
                None => l.scaled(MID * 16, MID * 16, W * 16, assets::sound_picture(SOFT).round(), 32),
            }
            let at = |l: &mut List, y: i32| {
                l.alpha = seen;
                at(l, y);
                l.alpha = (l.alpha * 2).saturating_sub(32);
            };
            let low = photo.is_some_and(|p| p.low);
            let place = |y: i32| if low { W - y } else { y };
            beside(l, s, place(48), ink, &at);
            digital(l, time, place(108), ink, &at);
            l.alpha = (seen * 2).min(32);
            if let Some(photo) = photo {
                l.photo(photo.picture, true, 32);
            }
            if c.dark {
                l.fill(Rect::SCREEN, BLACK, 17);
            }
        }
    }
}

/// What there is until they choose one: colors, as soft as those they listen to.
const SOFT: usize = 0;

/// The time in digits.
fn digital(l: &mut List, time: u32, y: i32, ink: u16, at: At) {
    let mut text = Str::<8>::new();
    text.hours((time / 60_000) as u16);
    let digit = HOURS.ink('0');
    at(l, y);
    l.text_at(MID, y - (digit.y0 + digit.y1) / 2, Align::Center, HOURS, text.as_str(), ink, 32);
}

/// What else there is to know, in a row past the digits: the day, the next alarm, and a
/// battery that's nearly empty.
fn beside(l: &mut List, s: &Services, y: i32, ink: u16, at: At) {
    const ICON: i32 = 22;
    const GAP: i32 = 14;
    let mut all = [("", Str::<12>::new()); 3];
    if let Some(now) = &s.clock {
        all[0].1 = date(now, ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
    }
    if let Some(at) = alarm(s) {
        all[1] = (assets::BELL, at);
    }
    if let Some(left) = s.system.power.low() {
        all[2] = (stage::battery(left), Str::percent(left));
    }
    let some = || all.iter().filter(|(_, text)| !text.is_empty());
    let wide = |(icon, text): &(&str, Str<12>)| if icon.is_empty() { 0 } else { ICON } + TEXT_18.measure(text.as_str());
    let mut x = MID - (some().map(|one| wide(one) + GAP).sum::<i32>() - GAP) / 2;
    at(l, y);
    for one in some() {
        let (icon, text) = one;
        let mut end = x;
        if !icon.is_empty() {
            l.text_at(x, y - ICONS_18.line_height() / 2, Align::Left, ICONS_18, icon, ink, 32);
            end += ICON;
        }
        l.text_at(end, y - TEXT_18.line_height() / 2, Align::Left, TEXT_18, text.as_str(), ink, 32);
        x += wide(one) + GAP;
    }
}

fn date(now: &Clock, days: [&str; 7]) -> Str<12> {
    let mut date = Str::from(days[now.weekday as usize % 7]);
    date.push(" ");
    date.number(now.day as u32);
    date
}

/// When the next one is, if that's within a day.
fn alarm(s: &Services) -> Option<Str<12>> {
    let left = s.next_alarm().filter(|left| *left <= alarms::DAY)?;
    let mut text = Str::new();
    text.hours(((s.time()? + left) % alarms::DAY / 60_000) as u16);
    Some(text)
}

/// How the photo someone tries looks.
pub fn draw_trial(l: &mut List, s: &Services, hours: &Hours) {
    let time = s.time().unwrap_or(36_576_000);
    draw(Watch::Photo, l, s, time, hours, &PHOTO_DAY, &|_: &mut List, _| {});
}

/// One of them smaller, to choose from. `zoom` says where.
pub fn draw_small(watch: Watch, l: &mut List, s: &Services, hours: &Hours, zoom: Zoom) {
    // Ten past ten is when clocks look their best.
    let time = s.time().unwrap_or(36_576_000);
    let mut c = colors(watch, (time / 60_000) as u16, s.weather.as_ref().and_then(|w| w.sun));
    // Dimmed for the night, there'd be little to see of a photo.
    c.dark &= watch != Watch::Photo;
    l.zoomed(zoom, |l| {
        match watch {
            _ if watch.fills() => {}
            _ => l.round(Rect::SCREEN, MID, c.sky, 32),
        }
        draw(watch, l, s, time, hours, &c, &|_: &mut List, _| {});
    });
}

/// The next alarm `far` below the middle, and a battery that's nearly empty as
/// far above it.
fn facts(l: &mut List, s: &Services, x: i32, far: i32, ink: u16, at: At) {
    let mut fact = |y: i32, icon: &str, text: &str| {
        let x = x - (24 + TEXT_16.measure(text)) / 2;
        at(l, y);
        l.text_at(x, y - ICONS_18.line_height() / 2, Align::Left, ICONS_18, icon, ink, 32);
        l.text_at(x + 24, y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, text, ink, 32);
    };
    if let Some(text) = alarm(s) {
        fact(MID + far, assets::BELL, text.as_str());
    }
    if let Some(left) = s.system.power.low() {
        fact(MID - far, stage::battery(left), Str::<8>::percent(left).as_str());
    }
}

/// Twelve numbers upright around the middle, each `every` more than the last:
/// the hours or, in fives, the minutes.
fn around(l: &mut List, hours: &Hours, font: gfx::Font, r: i32, every: u32, ink: u16, at: At) {
    let digit = font.ink('0');
    for (i, n) in (1u32..).zip(hours.nudges.iter().cycle().skip(1).take(12)) {
        let (dx, dy) = trig::direction((i * 65536 / 12) as u16);
        // They give along the dial.
        let off = n.off as i32 / 2;
        let x = MID + ((dx * r - dy * off + 8192) >> 14);
        let y = MID + ((dy * r + dx * off + 8192) >> 14);
        let mut text = Str::<4>::new();
        if every > 1 && i * every < 10 {
            text.push("0");
        }
        text.number(i * every);
        at(l, y);
        l.text_at(x, y - (digit.y0 + digit.y1) / 2, Align::Center, font, text.as_str(), ink, 32);
    }
}

/// How far they reach from the middle, and how wide the two are.
struct Hands {
    hour: i32,
    minute: i32,
    wide: i32,
    second: i32,
    shadow: bool,
}

/// Where a hand points that takes `every` ms to go around. It goes in small
/// steps, as the eye can't tell and there's less to draw.
fn turned(time: u32, every: u32) -> u16 {
    (((time % every) as f32 / every as f32 * 65536.0) as u32 / 16 * 16) as u16
}

fn hands(l: &mut List, time: u32, second: u16, c: &Palette, size: &Hands) {
    let both = [(turned(time, 12 * 3_600_000), size.hour), (turned(time, 3_600_000), size.minute)];
    if size.shadow {
        for (turn, long) in both {
            hand(l, turn, 22, long, (size.wide + 3) * 16, 3, BLACK, 7);
        }
        hand(l, second, -26, size.second, 45, 3, BLACK, 7);
    }
    for (turn, long) in both {
        hand(l, turn, 0, 26, 3 * 16 + 8, 0, c.hand, 32);
        hand(l, turn, 22, long, size.wide * 16, 0, c.hand, 32);
    }
    hand(l, second, -26, size.second, 35, 0, c.accent, 32);
    l.round(Rect::sized(MID - 6, MID - 6, 12, 12), 6, c.accent, 32);
    l.round(Rect::sized(MID - 2, MID - 2, 4, 4), 2, c.sky, 32);
}

/// Part of a hand, round ends and all, between two distances from the middle.
/// Shadows fall `down` px.
#[allow(clippy::too_many_arguments)]
fn hand(l: &mut List, turn: u16, from: i32, to: i32, width: i32, down: i32, color: u16, alpha: u32) {
    let (dx, dy) = trig::direction(turn);
    let at = |r: i32| (MID * 16 + (dx * r >> 14), (MID + down) * 16 + (dy * r >> 14));
    l.bar(at(from * 16 + width / 2), at(to * 16 - width / 2), width, color, alpha);
}

/// How far the ink of each is from the edge it stands at, for all of them to
/// come equally close to the round glass.
const EDGES: [i32; 4] = [19, 17, 13, 16];

fn numeral(l: &mut List, which: usize, off: i32, ink: u16, at: At) {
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
