//! Lists.

use gfx::{Align, Arc, Image, List, Rect, Zoom, mix};

use super::{Blank, FAINT, MID, Person, QUIET, SOFT, faces, floor, icon, veil};
use crate::anim::{Spring, Step, coast, lerp};
use crate::assets::{self, ICONS_18, ICONS_26, TEXT_16, TEXT_18, THUMB};
use crate::host::Haptic;
use crate::services::Services;
use crate::text::{Str, fit};
use crate::{BLACK, WHITE};

/// In front of the name.
enum Lead<'a> {
    Nothing,
    Icon(&'static str),
    Cover(Result<Image, Blank>),
    Person(&'a Person),
    /// A line in its colors.
    Badge { line: &'a str, color: u16, ink: u16 },
}

/// Behind it.
enum End {
    Nothing,
    Value(Str<48>),
    Strong(Str<48>),
    /// So far on its way from not to being it.
    Chosen(f32),
    Playing(bool),
    /// Its thumb on its way from off to on, if there's something to switch.
    Switch(Option<Spring>, u16),
}

/// What's in one row of a list: `Row::new("Alarm").icon(BELL).value(..)`.
pub struct Row<'a> {
    lead: Lead<'a>,
    name: &'a str,
    about: Option<Str<48>>,
    end: End,
    /// How far from its place others have pushed it, in px.
    aside: i32,
    /// How far light has run from its end to the other, 0..=1.
    wave: f32,
}

impl<'a> Row<'a> {
    pub fn new(name: &'a str) -> Row<'a> {
        Row { lead: Lead::Nothing, name, about: None, end: End::Nothing, aside: 0, wave: 1.0 }
    }

    pub fn icon(self, icon: &'static str) -> Row<'a> {
        Row { lead: Lead::Icon(icon), ..self }
    }

    pub fn cover(self, cover: Result<Image, Blank>) -> Row<'a> {
        Row { lead: Lead::Cover(cover), ..self }
    }

    /// By their name, with their face.
    pub fn person(person: &'a Person) -> Row<'a> {
        Row { lead: Lead::Person(person), ..Row::new(person.name.as_str()) }
    }

    pub fn badge(self, line: &'a str, color: u16, ink: u16) -> Row<'a> {
        Row { lead: Lead::Badge { line, color, ink }, ..self }
    }

    /// A line below the name.
    pub fn about(self, about: Str<48>) -> Row<'a> {
        Row { about: Some(about), ..self }
    }

    pub fn value(self, value: Str<48>) -> Row<'a> {
        Row { end: End::Value(value), ..self }
    }

    /// The value is what they look for.
    pub fn strong(self, value: Str<48>) -> Row<'a> {
        Row { end: End::Strong(value), ..self }
    }

    /// One of several that can be on.
    pub fn chosen(self, on: bool) -> Row<'a> {
        self.choosing(on as i32 as f32)
    }

    pub fn choosing(self, on: f32) -> Row<'a> {
        Row { end: End::Chosen(on), ..self }
    }

    pub fn aside(self, aside: i32) -> Row<'a> {
        Row { aside, ..self }
    }

    pub fn wave(self, wave: f32) -> Row<'a> {
        Row { wave, ..self }
    }

    /// Whether it's the one that's on.
    pub fn playing(self, on: bool) -> Row<'a> {
        Row { end: End::Playing(on), ..self }
    }

    /// A switch whose thumb is there, from off to on. With nothing to switch, there's
    /// still the room for one, so it lines up with the others.
    pub fn switch(self, on: Option<Spring>, color: u16) -> Row<'a> {
        Row { end: End::Switch(on, color), ..self }
    }
}

/// A list of pills. The knob moves through it, and a finger can go straight
/// to any of them.
pub struct Rows {
    cursor: Spring,
    /// Middle of the first one.
    top: i32,
    /// How many are on screen; the rest scrolls.
    fits: usize,
    /// From one to the next.
    apart: i32,
}

const ROW: i32 = 58;
const WIDE: i32 = 268;

impl Rows {
    pub const fn new(top: i32, fits: usize) -> Rows {
        Rows { cursor: Spring::new(0.0, 40.0), top, fits, apart: ROW }
    }

    /// For something to read, a line each. Nothing is on the cursor then, so
    /// it starts in the middle: see `read`.
    pub const fn lines(top: i32, fits: usize, apart: i32) -> Rows {
        Rows { cursor: Spring::new((fits / 2) as f32, 40.0), top, fits, apart }
    }

    pub fn at(&self) -> usize {
        self.cursor.to as usize
    }

    pub fn jump(&mut self, to: usize) {
        self.cursor.jump(to as f32);
    }

    pub fn glide(&mut self, to: usize) {
        self.cursor.to = to as f32;
    }

    pub fn turn(&mut self, by: i32, count: usize, s: &mut Services) {
        // Quick turns cover more of a list that would take many.
        let by = if count > 40 { by * by.abs().min(8) } else { by };
        let to = (self.cursor.to + by as f32).clamp(0.0, count.max(1) as f32 - 1.0);
        if to != self.cursor.to {
            self.cursor.to = to;
            s.act(Haptic::Tick);
        }
    }

    /// Every detent moves the lines.
    pub fn read(&mut self, by: i32, count: usize, s: &mut Services) {
        let first = self.fits / 2;
        let to = (self.cursor.to as i32 + by * 2).clamp(first as i32, (first + count.saturating_sub(self.fits)) as i32) as f32;
        if to != self.cursor.to {
            self.cursor.to = to;
            s.act(Haptic::Tick);
        }
    }

    pub fn tick(&mut self, by: Step) -> bool {
        self.cursor.step(by)
    }

    /// There's more than fits on screen.
    pub fn longer(&self, count: usize) -> bool {
        count > self.fits
    }

    /// Whether a finger that sets off from `y`, `dy` further down, moves it. At
    /// the end of the list it's on its way to something else.
    pub fn gives(&self, y: i32, dy: i32, count: usize) -> bool {
        let most = count.saturating_sub(self.fits) as f32;
        let on = (0..self.fits as i32 * self.apart).contains(&(y - self.top + self.apart / 2));
        on && if dy < 0 { self.scroll(count) < most } else { self.scroll(count) > 0.0 }
    }

    /// Follows a finger `dy` px from where it took hold, at `from`. Returns how
    /// far past the top of the list it has pulled.
    pub fn drag(&mut self, from: f32, dy: i32, count: usize) -> i32 {
        let most = count.saturating_sub(self.fits) as f32;
        let scroll = from - dy as f32 / self.apart as f32;
        if most > 0.0 && self.scroll(count) != scroll.clamp(0.0, most) {
            self.cursor.jump(scroll.clamp(0.0, most) + (self.fits / 2) as f32);
        }
        (-scroll * self.apart as f32).max(0.0) as i32
    }

    /// The finger let go, moving at `speed` px per second.
    pub fn drop(&mut self, speed: f32, count: usize) {
        let to = self.cursor.at - coast(speed) / self.apart as f32;
        self.cursor.to = floor(to.clamp(0.0, count.max(1) as f32 - 1.0) + 0.5) as f32;
    }

    pub fn scroll(&self, count: usize) -> f32 {
        let most = count.saturating_sub(self.fits) as f32;
        (self.cursor.at - (self.fits / 2) as f32).clamp(0.0, most)
    }

    pub fn tap(&mut self, y: i32, count: usize) -> Option<usize> {
        let slot = (y - self.top + self.apart / 2).div_euclid(self.apart);
        (0..self.fits.min(count) as i32).contains(&slot).then(|| {
            self.cursor.to = (slot as f32 + self.scroll(count) + 0.5) as i32 as f32;
            self.at()
        })
    }

    pub fn draw<'a>(&self, l: &mut List, count: usize, row: impl Fn(usize) -> Row<'a>) {
        self.each(l, count, |l, i, y| draw_row(l, y, 1.0 - (i as f32 - self.cursor.at).abs().min(1.0), &row(i)));
    }

    /// Has each one drawn that's on screen, `y` being its middle.
    pub fn each(&self, l: &mut List, count: usize, mut draw: impl FnMut(&mut List, usize, i32)) {
        let scroll = self.scroll(count);
        // At the edge, how much of the list this is. It can't slide along.
        if count > self.fits && l.offset.1 == 0 {
            const LONG: f32 = 7000.0;
            let bar = |from: f32, to: f32| Arc {
                outer: 172 * 16,
                inner: 167 * 16,
                start: (16384.0 - LONG / 2.0 + from * LONG) as u16,
                sweep: ((to - from) * LONG) as u32,
            };
            let all = count as f32;
            l.arc(bar(0.0, 1.0), WHITE, 5);
            let long = (self.fits as f32 / all).max(0.06);
            let from = scroll / (all - self.fits as f32) * (1.0 - long);
            l.arc(bar(from, from + long), WHITE, 26);
        }
        self.each_seen(count, |i, y, seen| {
            let before = l.alpha;
            l.alpha = (before as f32 * seen) as u8;
            draw(l, i, y);
            l.alpha = before;
        });
    }

    /// Where the middle is of each one that's on screen, and how much of it can
    /// be seen, of 1.
    pub fn each_seen(&self, count: usize, mut each: impl FnMut(usize, i32, f32)) {
        let scroll = self.scroll(count);
        let last = self.fits as f32 - 1.0;
        let more = (count as f32 - self.fits as f32 - scroll).clamp(0.0, 1.0);
        let less = scroll.min(1.0);
        let first = scroll as usize;
        for i in first..count.min(first + self.fits + 1) {
            let slot = i as f32 - scroll;
            // Gone half a row outside the list. The outermost ones are dimmed
            // while there's more past them.
            let out = (-slot).max(slot - last).max(0.0) * 2.0;
            let edge = less * (1.0 - slot).clamp(0.0, 1.0) + more * (slot - last + 1.0).clamp(0.0, 1.0);
            let seen = (1.0 - out) * (1.0 - edge.min(1.0) * 0.45);
            if seen <= 0.03 {
                continue;
            }
            each(i, self.top + (slot * self.apart as f32) as i32, seen);
        }
    }
}

/// The one `by` further along `count` of them, if there is one. It can be felt.
pub fn step(at: usize, by: i32, count: usize, s: &mut Services) -> Option<usize> {
    let to = (at as i32 + by).clamp(0, count.max(1) as i32 - 1) as usize;
    (to != at).then(|| {
        s.act(Haptic::Tick);
        to
    })
}

/// `y` is its middle, and `lit` how much of the cursor is on it, of 1.
fn draw_row(l: &mut List, y: i32, lit: f32, r: &Row) {
    let y = y + r.aside;
    let tall = r.about.is_some();
    let (left, right) = (MID - WIDE / 2, MID + WIDE / 2);
    let (high, round) = match r.end {
        End::Switch(..) => (52, 20),
        _ if tall => (52, 18),
        _ => (50, 25),
    };
    let least = if matches!(r.lead, Lead::Cover(_)) { 0.0 } else { 3.0 };
    veil(l, Rect::sized(left, y - high / 2, WIDE, high), round, lerp(least, 7.0, lit) as u32);
    if r.wave < 1.0 {
        let far = (r.wave * (2.0 - r.wave) * WIDE as f32) as i32 + 26;
        let high = high.min(far);
        veil(l, Rect { x0: right - far.min(WIDE), y0: y - high / 2, x1: right, y1: y + high - high / 2 }, round.min(high / 2), ((1.0 - r.wave) * 9.0) as u32);
    }
    let ink = lerp(SOFT as f32, 32.0, lit) as u32;
    let x = left + draw_lead(l, left, y, ink, r);
    let room = draw_end(l, right, y, ink, right - x, r);
    let up = if tall { 11 } else { 0 };
    l.text_at(x, y - up - TEXT_18.line_height() / 2, Align::Left, TEXT_18, fit(&TEXT_18, r.name, room).as_str(), WHITE, ink);
    if let Some(about) = &r.about {
        l.text_at(x, y + up - TEXT_16.line_height() / 2, Align::Left, TEXT_16, fit(&TEXT_16, about.as_str(), room).as_str(), WHITE, QUIET);
    }
}

/// How far in the name starts.
fn draw_lead(l: &mut List, left: i32, y: i32, ink: u32, r: &Row) -> i32 {
    const AFTER_COVER: i32 = THUMB + 17;
    match r.lead {
        Lead::Nothing => if r.about.is_some() { 18 } else { 22 },
        Lead::Icon(icon) => {
            l.text_at(left + 18, y - 9, Align::Left, ICONS_18, icon, WHITE, ink);
            47
        }
        Lead::Cover(Ok(image)) => {
            l.scaled((left + 5 + THUMB / 2) * 16, y * 16, THUMB * 16, image, 32);
            AFTER_COVER
        }
        Lead::Person(person) => {
            faces(l, ((left + 7 + THUMB / 2) * 16, y * 16), (THUMB - 8) * 16, 0, core::iter::once(person), 32);
            AFTER_COVER
        }
        Lead::Cover(Err(blank)) => {
            let (mid, glow) = (left + 5 + THUMB / 2, blank.glow as u32);
            l.round(Rect::sized(mid - THUMB / 2, y - THUMB / 2, THUMB, THUMB), 13, WHITE, glow);
            if blank.over {
                icon(l, mid, y, ICONS_18, assets::MUSIC, WHITE, FAINT);
            }
            // Nobody has said what it's called yet either.
            if r.name.is_empty() {
                for (y, wide) in [(y - 10, 132), (y + 11, 84)] {
                    l.round(Rect::sized(left + AFTER_COVER, y - 5, wide, 10), 5, WHITE, glow);
                }
            }
            AFTER_COVER
        }
        Lead::Badge { line, color, ink } => {
            badge(l, left + 13, y, line, color, ink);
            // Those above and below start in the same place, unless one has a
            // long name.
            13 + badge_width(line).max(38) + 10
        }
    }
}

/// What it leaves for the name, of the `room` there is up to the edge.
fn draw_end(l: &mut List, right: i32, y: i32, ink: u32, room: i32, r: &Row) -> i32 {
    match &r.end {
        End::Nothing | End::Playing(false) => room - if r.about.is_some() { 14 } else { 32 },
        End::Playing(true) => {
            icon(l, right - 24, y, ICONS_18, assets::SOUND, WHITE, 32);
            room - 42
        }
        End::Switch(on, color) => {
            if let Some(on) = *on {
                draw_switch(l, y, on, *color);
            }
            room - SWITCH_W - 18
        }
        End::Chosen(on) => {
            let x = right - 25;
            if *on < 0.97 {
                icon(l, x, y, ICONS_26, assets::RING, WHITE, FAINT);
            }
            let half = (on * 13.0 + 0.5) as i32;
            if half > 1 {
                l.round(Rect { x0: x - half, y0: y - half, x1: x + half, y1: y + half }, half, WHITE, 32);
                l.zoomed(Zoom { size: (on * 256.0) as i32, x: x * 16, y: y * 16 }, |l| icon(l, MID, MID, ICONS_18, assets::CHECK, BLACK, 32));
            }
            room - 46
        }
        End::Strong(v) => {
            l.text_at(right - 18, y - TEXT_18.line_height() / 2, Align::Right, TEXT_18, v.as_str(), WHITE, ink);
            room - 18 - TEXT_18.measure(v.as_str()) - 10
        }
        End::Value(v) => {
            // The longer one gives way, down to half the row.
            let room = room - 20 - 12;
            let name = (room - TEXT_16.measure(v.as_str())).max(room / 2);
            let v = fit(&TEXT_16, v.as_str(), room - TEXT_18.measure(fit(&TEXT_18, r.name, name).as_str()));
            l.text_at(right - 20, y - TEXT_16.line_height() / 2, Align::Right, TEXT_16, v.as_str(), WHITE, QUIET);
            name
        }
    }
}

const SWITCH_W: i32 = 54;
const SWITCH_X: i32 = MID + WIDE / 2 - 12 - SWITCH_W;

/// A switch's thumb that's off. It overshoots a little.
pub const THUMB_OFF: Spring = Spring::bouncy(0.0, 15.0, 0.35);

pub const SWITCH_MID: i32 = SWITCH_X + SWITCH_W / 2;

/// Whether that's on the switch at the end of a row.
pub fn on_switch(x: i32) -> bool {
    x > SWITCH_X - 10
}

/// The faster its thumb goes, the longer it gets.
fn draw_switch(l: &mut List, y: i32, thumb: Spring, color: u16) {
    const SIZE: f32 = 24.0;
    const ROOM: f32 = SWITCH_W as f32 - 6.0;
    let on = thumb.at.clamp(0.0, 1.0);
    let back = mix(WHITE, color, (on * 32.0) as u32);
    l.round(Rect::sized(SWITCH_X, y - 15, SWITCH_W, 30), 15, back, lerp(6.0, 32.0, on) as u32);
    let fast = (thumb.speed.abs() / 9.0).min(1.0);
    let (wide, high) = (SIZE + fast * 13.0, (SIZE - fast * 4.0) as i32);
    let x = SWITCH_X + 3 + (on * (ROOM - wide) + 0.5) as i32;
    l.round(Rect::sized(x, y - high / 2, wide as i32, high), high / 2, WHITE, lerp(20.0, 32.0, on) as u32);
}

/// How wide the sign of a bus or a tram is.
pub fn badge_width(line: &str) -> i32 {
    (TEXT_16.measure(line) + 14).max(34)
}

pub fn badge(l: &mut List, x: i32, y: i32, line: &str, color: u16, ink: u16) {
    let wide = badge_width(line);
    l.round(Rect::sized(x, y - 12, wide, 24), 8, color, 32);
    l.text_at(x + wide / 2, y - TEXT_16.line_height() / 2, Align::Center, TEXT_16, line, ink, 32);
}
