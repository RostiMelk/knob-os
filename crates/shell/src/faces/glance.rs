//! The time, and four small dials around it: how warm it is between the coldest
//! and the warmest it gets, how much rain there's to come, the next one to leave
//! from their stop, and the battery. Turning the knob makes them swing.

use gfx::{Align, Arc, List, MARKS, Ring, Tick, W, Zoom, glow, trig};

use super::{Face, MID};
use crate::anim::{out, smooth};
use crate::assets::{self, ICONS_26, SKY_26, TEXT_16, TEXT_18, TEXT_22, TITLE_28};
use crate::host::Power;
use crate::services::Services;
use crate::text::Str;
use crate::{rgb, stage, weather};

/// From the middle to the middle of each dial, and how large those are, in px.
const ACROSS: i32 = 64;
const DOWN: i32 = 97;
const R: i32 = 39;
const WIDE: i32 = 9;
/// A dial is drawn this much larger and then zoomed out again, as what goes around
/// is always around the middle of the screen.
const LARGER: i32 = 2;
/// Where a dial that's open at the bottom starts, and how far it goes.
const START: f32 = 0.625;
const ALL: f32 = 0.75;
const TRACK: u32 = 0x26262b;

/// How much rain fills it, in 1/10 mm, and how much wind, in m/s.
const WET: f32 = 100.0;
const STORM: f32 = 24.0;
/// How many minutes it is around the dial.
const AROUND: u32 = 10;

/// Cold, mild and warm.
const WARMTH: [u32; 3] = [0x4aa8ff, 0xa6e3c4, 0xffb340];
const WATER: (u32, u32) = (0x1c6cf0, 0x53b4ff);
const AIR: (u32, u32) = (0x2aa79b, 0x7ff0dc);
const DAMP: (u32, u32) = (0x6a5cf5, 0xa9a0ff);
const POWER: (u32, u32) = (0x2fd158, 0x6be585);
const EMPTY: (u32, u32) = (0xff453a, 0xff6961);
const TRAM: u32 = 0x3aa0ff;

/// One of them: where it is, and how far all of them are from where they belong.
struct Dial<'a> {
    l: &'a mut List,
    x: i32,
    y: i32,
    /// 0..=1 as they come up.
    grown: f32,
    swing: f32,
    dark: bool,
}

impl Dial<'_> {
    fn ink(&self, color: u32) -> u16 {
        rgb(if self.dark { glow::blend(color, 0, 0.45) } else { color })
    }

    fn share(&self, of: f32) -> f32 {
        (of.clamp(0.0, 1.0) * self.grown + self.swing).clamp(0.0, 1.0)
    }

    /// So far along the edge, in 1/16 px.
    fn at(&self, turn: f32) -> (i32, i32) {
        let (dx, dy) = trig::direction((turn * 65536.0) as i32 as u16);
        (self.x * 16 + (dx * R >> 10), self.y * 16 + (dy * R >> 10))
    }

    fn large(&mut self, draw: impl FnOnce(&mut List)) {
        self.l.zoomed(Zoom { size: 256 / LARGER, x: self.x * 16, y: self.y * 16 }, draw);
    }

    fn track(&mut self) {
        let ink = self.ink(TRACK);
        let half = WIDE * LARGER * 8;
        let arc = Arc { outer: R * LARGER * 16 + half, inner: R * LARGER * 16 - half, start: (START * 65536.0) as u16, sweep: (ALL * 65536.0) as u32 };
        self.large(|l| l.arc(arc, ink, 32));
    }

    /// Filled up to `share`, from one color to the other, with a mark at the end.
    fn gauge(&mut self, share: f32, (from, to): (u32, u32)) {
        self.fill(share, |far| glow::blend(from, to, far));
        self.mark(share, to);
    }

    /// `color` is told how far along it is, 1 being all of the dial.
    fn fill(&mut self, share: f32, color: impl Fn(f32) -> u32) {
        self.track();
        let end = self.share(share) * ALL;
        let mut ring = Ring { turn: (START * 65536.0) as u16, width: WIDE * LARGER * 16, joined: true, ..Ring::NONE };
        for (i, tick) in ring.ticks.iter_mut().enumerate() {
            let far = i as f32 / MARKS as f32;
            let on = far + 1.0 / MARKS as f32 <= end + 0.001;
            let color = self.ink(color((far / ALL).min(1.0)));
            *tick = Tick { out: ((W / 2 - R * LARGER) * 8) as u16, long: 0, color, alpha: if on { 32 } else { 0 } };
        }
        self.large(|l| l.ring(&ring, 32));
    }

    fn mark(&mut self, share: f32, color: u32) {
        let (x, y) = self.at(START + self.share(share) * ALL);
        let ink = self.ink(color);
        self.l.disc(x, y, 15 * 16, 0, 32);
        self.l.disc(x, y, 10 * 16, ink, 32);
    }

    /// What it is, in the middle, and in what.
    fn says(&mut self, value: &str, unit: &str) {
        let (font, gap) = if TITLE_28.measure(value) > 2 * (R - WIDE) - 4 { (TEXT_18, 1) } else { (TITLE_28, 2) };
        let ink = self.ink(0xffffff);
        let quiet = self.ink(0xb4b4be);
        let digit = font.ink('0');
        let (wide, more) = (font.measure(value), if unit.is_empty() { 0 } else { gap + TEXT_16.measure(unit) });
        let x = self.x - (wide + more) / 2;
        let y = self.y - (digit.y0 + digit.y1) / 2;
        self.l.text_at(x, y, Align::Left, font, value, ink, 32);
        // On the same line.
        let low = y + digit.y1 - TEXT_16.ink('0').y1;
        self.l.text_at(x + wide + gap, low, Align::Left, TEXT_16, unit, quiet, 32);
    }

    /// Where it's open, at the bottom.
    fn icon(&mut self, font: gfx::Font, icon: &str, color: u32) {
        let ink = self.ink(color);
        self.l.zoomed(Zoom { size: 190, x: self.x * 16, y: (self.y + 31) * 16 }, |l| stage::icon(l, MID, MID, font, icon, ink, 32));
    }

    fn warmth(&mut self, s: &Services) {
        let Some(w) = &s.weather else { return self.nothing(assets::SUN) };
        let share = match w.high - w.low {
            1.. => (w.degrees - w.low) as f32 / (w.high - w.low) as f32,
            _ => 0.5,
        };
        // All of it is how warm the day gets.
        let swing = core::mem::take(&mut self.swing);
        self.fill(1.0, |far| match far * 2.0 {
            half @ ..1.0 => glow::blend(WARMTH[0], WARMTH[1], half),
            half => glow::blend(WARMTH[1], WARMTH[2], half - 1.0),
        });
        self.swing = swing;
        self.mark(share, 0xffffff);
        let mut text = Str::<8>::new();
        text.signed(w.degrees as i32);
        text.push("°");
        self.says(text.as_str(), "");
        let (icon, _) = weather::look(w.sky, w.night);
        self.icon(SKY_26, icon, if icon == assets::SUN { 0xffcf4a } else { 0xd8d8e0 });
    }

    fn rain(&mut self, s: &Services) {
        let Some(w) = &s.weather else { return self.nothing(assets::UMBRELLA) };
        self.gauge(w.rain as f32 / WET, WATER);
        let mut text = Str::<8>::new();
        // Less than one is still some.
        if (1..10).contains(&w.rain) {
            text.push("0.");
            text.number(w.rain as u32);
        } else {
            text.number((w.rain as u32 + 5) / 10);
        }
        self.says(text.as_str(), "mm");
        self.icon(SKY_26, assets::UMBRELLA, 0xd8d8e0);
    }

    fn wind(&mut self, s: &Services) {
        let Some(w) = &s.weather else { return self.nothing(assets::WIND) };
        self.gauge(w.wind as f32 / STORM, AIR);
        let mut text = Str::<8>::new();
        text.number(w.wind as u32);
        self.says(text.as_str(), "m/s");
        self.icon(SKY_26, assets::WIND, 0xd8d8e0);
    }

    fn damp(&mut self, s: &Services) {
        let Some(w) = &s.weather else { return self.nothing(assets::DROPLETS) };
        self.gauge(w.damp as f32 / 100.0, DAMP);
        let mut text = Str::<8>::new();
        text.number(w.damp as u32);
        self.says(text.as_str(), "%");
        self.icon(SKY_26, assets::DROPLETS, 0xd8d8e0);
    }

    /// It's on its way to the top, and gets there when it leaves.
    fn leaves(&mut self, minutes: u32, at: u16) {
        const DOTS: usize = MARKS / 2;
        let share = self.share(1.0 - minutes as f32 / AROUND as f32);
        let (on, off) = (self.ink(TRAM), self.ink(0x4a4a50));
        // Two cars of it, and a little room around those.
        let (front, back) = (share + 0.05, share - 0.13);
        let mut ring = Ring { width: 18 * LARGER * 4, ..Ring::NONE };
        for i in 0..DOTS {
            let here = i as f32 / DOTS as f32;
            let over = [-1.0, 0.0, 1.0].iter().any(|more| (back..front).contains(&(here + more)));
            let out = ((W / 2 - R * LARGER) * 8) as u16;
            ring.ticks[i * 2] = Tick { out, long: 0, color: if here < share { on } else { off }, alpha: if over { 0 } else { 32 } };
        }
        self.large(|l| l.ring(&ring, 32));
        let window = self.ink(0xffffff);
        for car in 0..2 {
            let turn = share - car as f32 * 0.075;
            let (a, b) = (self.at(turn - 0.016), self.at(turn + 0.016));
            self.l.bar(a, b, 11 * 16, on, 32);
            for side in [-0.011, 0.011] {
                let (x, y) = self.at(turn + side);
                self.l.disc(x, y, 3 * 16 + 8, window, 32);
            }
        }
        let mut text = Str::<8>::new();
        match minutes {
            0 => text.push("Now"),
            1..60 => text.number(minutes),
            _ => text.hours(at),
        }
        let few = (1..60).contains(&minutes);
        match few {
            true => self.says(text.as_str(), "min"),
            false => {
                let (font, ink) = (if minutes == 0 { TEXT_22 } else { TEXT_18 }, self.ink(0xffffff));
                self.l.text_at(self.x, self.y - font.line_height() / 2, Align::Center, font, text.as_str(), ink, 32);
            }
        };
    }

    fn battery(&mut self, left: Option<u8>) {
        let Some(left) = left else {
            self.fill(1.0, |far| glow::blend(POWER.0, POWER.1, far));
            let ink = self.ink(POWER.1);
            return stage::icon(self.l, self.x, self.y, ICONS_26, assets::CHARGING, ink, 32);
        };
        let low = Power::Battery(left).low().is_some();
        self.gauge(left as f32 / 100.0, if low { EMPTY } else { POWER });
        let mut text = Str::<8>::new();
        text.number(left as u32);
        self.says(text.as_str(), "%");
        self.icon(ICONS_26, stage::battery(left), if low { EMPTY.1 } else { 0xd8d8e0 });
    }

    /// Nobody has told yet.
    fn nothing(&mut self, icon: &str) {
        self.track();
        self.icon(SKY_26, icon, 0x6a6a72);
    }
}

pub fn draw(l: &mut List, s: &Services, f: &Face) {
    let ink = if f.c.dark { 18 } else { 32 };
    (f.at)(l, MID);
    // A little smaller than a timer.
    l.zoomed(Zoom { size: 228, x: W * 8, y: W * 8 }, |l| stage::hours(l, MID, (f.time / 60_000) as u16, [ink; 2], &f.hours.roll));

    for i in 0..4 {
        let (right, low) = (i % 2, i / 2);
        let (x, y) = (MID + ACROSS * (right * 2 - 1), MID + DOWN * (low * 2 - 1));
        (f.at)(l, y);
        let t = (f.hours.ms as f32 - 120.0 - i as f32 * 70.0) / 700.0;
        let grown = smooth(out(t.clamp(0.0, 1.0)));
        let mut dial = Dial { l, x, y, grown, swing: f.hours.sway.at * 0.35, dark: f.c.dark };
        match i {
            0 => dial.warmth(s),
            1 => dial.rain(s),
            2 => match s.leaves {
                Some((minutes, at)) => dial.leaves(minutes, at),
                None => dial.wind(s),
            },
            _ => match s.system.power {
                Power::Battery(left) => dial.battery(Some(left)),
                Power::Cable => dial.battery(None),
                Power::Unknown => dial.damp(s),
            },
        }
    }
}
