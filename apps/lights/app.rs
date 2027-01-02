use gfx::glow::blend;
use gfx::{Glow, List, MARKS, Ring, Tick, W, rgb};

use crate::anim::{Spring, Step, lerp};
use crate::app::{App, Stays};
use crate::ground::Ground;
use crate::host::{Action, Dim, Event, Haptic, Lamp, Lamps, MAX_LAMPS};
use crate::services::{Place as Goes, Services};
use crate::stage::{self, Button, NOTE_Y, Row, Rows, live};
use crate::text::{Str, fit};
use crate::{WHITE, assets};

/// Others switch them too, so it asks this often while someone looks.
const FRESH_MS: u32 = 10_000;
/// A detent, in percent.
const STEP: i32 = 5;
/// Under the light: back, and into a room.
const LEFT: Button = Button::new(W / 2 - 50, 256, 92);
const RIGHT: Button = Button::new(W / 2 + 50, 256, 92);
const ALONE: Button = Button::new(W / 2, 256, 92);
const NEEDS: &str = "Lights need Wi-Fi";
const PAPER: stage::Paper = stage::Paper { card: rgb(0xFFE9B8), ink: rgb(0x46300A), around: rgb(0x1A1408) };

#[derive(Clone, Copy)]
struct Place {
    name: Str<32>,
    on: bool,
    level: Option<u8>,
    color: u32,
    there: bool,
    all: bool,
    /// It's in the room above it.
    inside: bool,
    /// How much light it gives, 0 to 1, on its way to what it should be.
    shines: Spring,
    /// The thumb of its switch.
    thumb: Spring,
}

impl Place {
    const NONE: Place = Place { name: Str::new(), on: false, level: None, color: 0, there: false, all: false, inside: false, shines: Spring::new(0.0, 16.0), thumb: stage::THUMB_OFF };

    fn says(&self) -> Str<48> {
        match self {
            Place { there: false, .. } => Str::from("No answer"),
            Place { on: false, .. } => Str::from("Off"),
            Place { level: None, .. } => Str::from("On"),
            _ => Str::percent(self.percent()),
        }
    }

    fn percent(&self) -> u8 {
        if self.on { self.level.unwrap_or(100) } else { 0 }
    }

    /// On its way to how it should look.
    fn aim(&mut self) {
        self.shines.to = match self.percent() {
            0 => 0.0,
            level => lerp(LEAST, 1.0, level as f32 / 100.0),
        };
        self.thumb.to = self.on as i32 as f32;
    }

    /// It shines from the top, dark enough to read on.
    fn glow(&self) -> Glow {
        const STRONG: f32 = 0.6;
        let lit = self.shines.at.clamp(0.0, 1.0);
        // It comes on from what it looks like when it's off.
        let on = (lit / LEAST).min(1.0);
        let (pale, deep) = (blend(self.color, 0xffffff, 0.3), deep(self.color));
        let core = blend(0, blend(deep, pale, lit * STRONG), lerp(0.7, 1.0, lit) * STRONG);
        let edge = blend(0, deep, lerp(0.12, 0.8, lit) * STRONG * 0.6);
        Glow::halo(W / 2, W / 4, W, blend(OFF, edge, on), blend(OFF, core, on), 1.0)
    }
}

const OFF: u32 = 0x1a1a1c;
/// With all of them off.
const GROUND: u32 = 0x101010;
/// How much the dimmest lamp shines.
const LEAST: f32 = 0.2;

/// What a color becomes where there's less of it. Lamps say how white they are
/// in pale colors, and those would only turn gray.
fn deep(color: u32) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|shift| (color >> shift & 255) as i32);
    let white = g >= 0xc0 && b >= 0x60 && r + 16 >= b && (r - g).abs() < 64;
    if white { blend(0x9dbcff, 0xff9838, ((r - b + 10) as f32 / 90.0).clamp(0.0, 1.0)) } else { color }
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    Unknown,
    Nobody,
    Locked,
    Lost,
    Here,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// All rooms.
    Rooms,
    /// What's in this one.
    Room(usize),
    /// How bright it is there.
    Dim(usize),
    /// A code, to say on a phone what's in which room.
    Scan,
}

/// Rooms, each with a switch. One of them opens to dim it all at once, and from
/// there to the lamps in it.
pub struct AppMain {
    how: How,
    places: [Place; MAX_LAMPS],
    count: usize,
    page: Page,
    rooms: Rows,
    lamps: Rows,
    /// When it asked last.
    asked: Option<u32>,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            how: How::Unknown,
            places: [Place::NONE; MAX_LAMPS],
            count: 0,
            page: Page::Rooms,
            rooms: Rows::new(102, 4),
            lamps: Rows::new(102, 3),
            asked: None,
        }
    }

    fn all(&self) -> &[Place] {
        &self.places[..self.count]
    }

    /// The room it's in.
    fn above(&self, i: usize) -> Option<usize> {
        self.all()[i].inside.then(|| self.all()[..i].iter().rposition(|p| !p.inside)).flatten()
    }

    /// What one of the lists shows.
    fn listed(&self, room: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        (0..self.count).filter(move |i| self.above(*i) == room)
    }

    fn same(&self, name: &(Str<32>, Option<Str<32>>)) -> Option<usize> {
        (0..self.count).find(|i| self.named(*i) == *name)
    }

    /// There can be one of that name in every room.
    fn named(&self, i: usize) -> (Str<32>, Option<Str<32>>) {
        (self.places[i].name, self.above(i).map(|room| self.places[room].name))
    }

    fn know(&mut self, all: &[Lamp]) {
        let first = self.count == 0;
        let names = |i: Option<usize>| i.map(|i| self.named(i));
        let looks = match self.page {
            Page::Rooms | Page::Scan => None,
            Page::Room(i) | Page::Dim(i) => Some(self.named(i)),
        };
        let inner = match self.page {
            Page::Room(i) => Some(i),
            Page::Dim(i) => self.above(i),
            Page::Rooms | Page::Scan => None,
        };
        let last = !first && self.rooms.at() == self.listed(None).count();
        let chosen = names(self.listed(None).nth(self.rooms.at()));
        let lamp = inner.and_then(|room| names(self.listed(Some(room)).nth(self.lamps.at())));
        let before = self.places;
        let known = self.count;
        self.count = all.len().min(MAX_LAMPS);
        for (i, (to, lamp)) in self.places.iter_mut().zip(all).enumerate() {
            let name = Str::from(lamp.name);
            // Most of the time it's where it was.
            let was = before[..known].get(i).filter(|p| p.name == name).or(before[..known].iter().find(|p| p.name == name));
            let Place { shines, thumb, .. } = *was.unwrap_or(&Place::NONE);
            let Lamp { on, level, color, there, all, inside, .. } = *lamp;
            *to = Place { name, on, level, color, there, all, inside, shines, thumb };
            to.aim();
            if first {
                to.shines.jump(to.shines.to);
                to.thumb.jump(to.thumb.to);
            }
        }
        // Someone may have named another one, before the one they look at.
        if let Some(looks) = looks {
            self.page = match (self.page, self.same(&looks)) {
                (Page::Room(_), Some(i)) if self.holds(i) => Page::Room(i),
                (Page::Dim(_), Some(i)) => Page::Dim(i),
                _ => Page::Rooms,
            };
        }
        let still = |name: Option<(Str<32>, Option<Str<32>>)>| name.and_then(|name| self.same(&name)).map(|i| (i, self.above(i)));
        let at = |(i, room)| self.listed(room).position(|other| other == i);
        let (room, lamp) = (still(chosen).and_then(at), still(lamp).and_then(at));
        let room = room.or(last.then(|| self.listed(None).count()));
        for (rows, to) in [(&mut self.rooms, room), (&mut self.lamps, lamp)] {
            if to != Some(rows.at()) {
                rows.jump(to.unwrap_or(0));
            }
        }
    }

    /// There's more than the room itself to see.
    fn holds(&self, room: usize) -> bool {
        self.listed(Some(room)).next().is_some()
    }

    /// The rows of that list. Under all rooms, one more leads to a phone.
    fn rows(&self, room: Option<usize>) -> usize {
        self.listed(room).count() + room.is_none() as usize
    }

    fn open(&mut self, i: usize, s: &mut Services) {
        let place = &self.places[i];
        if !place.there {
            return;
        }
        if place.level.is_some() {
            self.page = Page::Dim(i);
        } else if self.holds(i) {
            self.enter_room(i);
        } else {
            self.flip(i, s);
        }
    }

    fn scans(&self) -> bool {
        self.how == How::Locked || self.how == How::Here && self.page == Page::Scan
    }

    fn enter_room(&mut self, i: usize) {
        self.page = Page::Room(i);
        self.lamps.jump(0);
    }

    fn flip(&mut self, i: usize, s: &mut Services) {
        if self.places[i].there {
            self.set(i, if self.places[i].on { Dim::To(0) } else { Dim::On }, s);
            s.act(Haptic::Click);
        }
    }

    /// How it'll be, until the gateway says how it is.
    fn set(&mut self, i: usize, dim: Dim, s: &mut Services) {
        let within = |o: &AppMain, other: usize| other == i || o.places[i].all || o.above(other) == Some(i);
        // Dimming a room leaves off what is.
        let some_on = self.places[i].on;
        for other in 0..self.count {
            if !within(self, other) {
                continue;
            }
            let place = &mut self.places[other];
            match dim {
                Dim::On => place.on = true,
                Dim::To(0) => place.on = false,
                Dim::To(_) if some_on && !place.on => {}
                Dim::To(level) => (place.on, place.level) = (true, place.level.map(|_| level)),
            }
            place.aim();
        }
        if let Some(room) = self.above(i) {
            let on = self.listed(Some(room)).any(|i| self.places[i].on);
            self.places[room].on = on;
            self.places[room].aim();
        }
        s.act(Action::Lamp(i as u8, dim));
    }

    fn row(&self, i: usize) -> Row<'_> {
        let place = &self.places[i];
        Row::new(place.name.as_str()).about(place.says()).switch(place.there.then_some(place.thumb), rgb(blend(deep(place.color), 0xffffff, 0.12)))
    }

    /// What the switches that are on throw on the glass, from where they are.
    fn spill(&self, rows: &Rows, room: Option<usize>) -> Glow {
        let (mut all, mut height, mut color) = (0.0, 0.0, 0);
        let count = self.rows(room);
        rows.each_seen(count, |n, y, seen| {
            let Some(i) = self.listed(room).nth(n) else { return };
            let place = &self.places[i];
            let lit = place.shines.at.clamp(0.0, 1.0) * seen;
            if lit > 0.0 {
                all += lit;
                height += lit * y as f32;
                color = blend(color, deep(place.color), lit / all);
            }
        });
        if all < 0.01 {
            return Glow::plain(GROUND);
        }
        let strong = all / (all + 0.9);
        Glow::halo(stage::SWITCH_MID, (height / all) as i32, 230, blend(GROUND, blend(0, color, 0.13), strong), color, strong * 0.72)
    }

    fn draw_light(&self, l: &mut List, s: &Services, i: usize) {
        let place = &self.places[i];
        stage::ticks(l, place.shines.at.min(1.0) * place.percent() as f32 * 0.6, WHITE, 32);
        stage::line(l, 94, assets::TEXT_22, fit(&assets::TEXT_22, place.name.as_str(), 210).as_str(), WHITE, 32);
        stage::line(l, 156, if place.on { assets::DIGITS_84 } else { assets::TITLE_28 }, place.says().as_str(), WHITE, 32);
        stage::line(l, 212, assets::TEXT_16, if place.on { "Tap to switch off" } else { "Tap to switch on" }, WHITE, stage::SOFT);
        if self.holds(i) {
            LEFT.draw(l, s, assets::BACK, "Back", None);
            RIGHT.draw(l, s, "", "Lamps", None);
        } else {
            ALONE.draw(l, s, assets::BACK, "Back", None);
        }
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, _s: &mut Services) {
        match *e {
            Event::Lamps(how) => {
                self.how = match how {
                    Lamps::Nobody => How::Nobody,
                    Lamps::Locked => How::Locked,
                    Lamps::Lost => How::Lost,
                    Lamps::All(all) => {
                        self.know(all);
                        How::Here
                    }
                };
            }
            _ => {}
        }
    }

    /// Where they dimmed last is most likely where they are.
    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.page = match self.page {
            Page::Room(i) => Page::Dim(i),
            Page::Dim(i) => Page::Dim(self.above(i).unwrap_or(i)),
            Page::Rooms | Page::Scan => Page::Rooms,
        };
        if matches!(self.page, Page::Dim(i) if self.places[i].level.is_none() || self.places[i].all) {
            self.page = Page::Rooms;
        }
        self.asked = None;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if self.how != How::Here {
            return true;
        }
        let i = match self.page {
            Page::Dim(i) => i,
            Page::Rooms => {
                let count = self.rows(None);
                self.rooms.turn(by, count, s);
                return true;
            }
            Page::Room(i) => {
                let count = self.rows(Some(i));
                self.lamps.turn(by, count, s);
                return true;
            }
            Page::Scan => return true,
        };
        let now = self.places[i].percent();
        let to = match now as i32 / STEP * STEP + by * STEP {
            // The least there is, before it goes off.
            ..=0 if now > 1 => 1,
            to => to.clamp(0, 100),
        } as u8;
        if to != now {
            self.set(i, Dim::To(to), s);
            s.act(Haptic::Tick);
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if self.how != How::Here {
            if self.how == How::Unknown && s.system.wifi.is_empty() {
                s.go = Some(Goes::Networks);
            }
            return;
        }
        match self.page {
            Page::Dim(i) => {
                let holds = self.holds(i);
                let buttons = if holds { &[LEFT, RIGHT][..] } else { &[ALONE] };
                match stage::on_button(x, y, buttons) {
                    Some(RIGHT) => self.enter_room(i),
                    Some(_) => self.back(s),
                    None => self.flip(i, s),
                }
            }
            Page::Room(_) if stage::BACK.holds(x, y) => self.back(s),
            Page::Rooms | Page::Room(_) => {
                let room = if let Page::Room(i) = self.page { Some(i) } else { None };
                let count = self.rows(room);
                let Some(row) = if room.is_some() { &mut self.lamps } else { &mut self.rooms }.tap(y, count) else { return };
                let found = self.listed(room).nth(row);
                match found {
                    Some(i) if stage::on_switch(x) => self.flip(i, s),
                    Some(i) => self.open(i, s),
                    None => self.page = Page::Scan,
                }
            }
            Page::Scan => self.back(s),
        }
    }

    fn list(&mut self, _s: &Services) -> Option<(&mut Rows, usize)> {
        let (room, count) = match self.page {
            _ if self.how != How::Here => return None,
            Page::Rooms => (false, self.rows(None)),
            Page::Room(i) => (true, self.rows(Some(i))),
            _ => return None,
        };
        Some((if room { &mut self.lamps } else { &mut self.rooms }, count))
    }

    fn back(&mut self, _s: &mut Services) {
        self.page = match self.page {
            Page::Dim(i) => self.above(i).map_or(Page::Rooms, Page::Room),
            Page::Room(i) if self.places[i].level.is_some() => Page::Dim(i),
            _ => Page::Rooms,
        };
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if matches!(self.page, Page::Dim(_)) && self.how == How::Here { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn stays(&self, _s: &Services) -> Stays {
        if self.scans() { Stays::Long } else { Stays::Briefly }
    }

    fn status(&self, _s: &Services) -> Str<48> {
        let mut out = Str::new();
        if self.how == How::Here {
            // A room with something in it doesn't count besides that.
            match (0..self.count).filter(|i| self.places[*i].on && self.places[*i].there && !self.places[*i].all && !self.holds(*i)).count() {
                0 => out.push("All off"),
                on => {
                    out.number(on as u32);
                    out.push(" on");
                }
            }
        }
        out
    }

    fn on_icon(&mut self, s: &mut Services) {
        let now = s.now();
        if self.asked.is_none_or(|t| now.wrapping_sub(t) > FRESH_MS) {
            self.asked = Some(now);
            s.act(Action::Lamps);
        }
    }

    fn pictured(&self, _s: &Services) -> bool {
        false
    }

    fn live(&self, l: &mut List, _s: &Services) {
        const RAYS: usize = 20;
        // How bright those are that are on.
        let on = || self.all().iter().filter(|p| p.on && p.there && !p.all);
        let level = on().map(|p| p.percent() as u32).sum::<u32>().checked_div(on().count() as u32).unwrap_or(0);
        live::picture(l, assets::bulb(false), 32);
        if level > 0 {
            live::picture(l, assets::bulb(true), 16 + level * 16 / 100);
        }
        let lit = (level as usize * RAYS).div_ceil(100);
        let mut rays = Ring { width: 9 * 16, ..Ring::NONE };
        for (i, ray) in rays.ticks.iter_mut().step_by(MARKS / RAYS).enumerate() {
            let (color, alpha) = if i < lit { (rgb(0xffc24d), 32) } else { (WHITE, 6) };
            *ray = Tick { out: 18 * 8, long: 20 * 8, color, alpha };
        }
        l.ring(&rays, 32);
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        self.on_icon(s);
        let mut moving = self.rooms.tick(by) | self.lamps.tick(by);
        for place in &mut self.places[..self.count] {
            moving |= place.shines.step(by) | place.thumb.step(by);
        }
        moving
    }

    fn ground(&self, _s: &Services) -> Option<Ground> {
        match self.page {
            _ if self.scans() => Some(Ground::Plain(PAPER.around)),
            _ if self.how != How::Here || self.count == 0 => Some(Ground::Plain(stage::PLAIN)),
            Page::Dim(i) => Some(Ground::Live(self.places[i].glow())),
            Page::Room(i) => Some(Ground::Live(self.spill(&self.lamps, Some(i)))),
            Page::Rooms | Page::Scan => Some(Ground::Live(self.spill(&self.rooms, None))),
        }
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let code = s.codes.map(|c| c.lamps);
        if self.how != How::Here || self.count == 0 {
            let (title, about) = match self.how {
                _ if self.how == How::Locked || code.is_none() => {
                    return stage::scan(l, code, PAPER, "Scan to add your lamps", "Works with IKEA lamps", NEEDS);
                }
                How::Unknown if s.system.wifi.is_empty() => ("No Wi-Fi", ["Tap to connect", ""]),
                How::Unknown => ("Looking", ["for your lamps", ""]),
                How::Lost => ("No answer", ["from the IKEA gateway.", "Is it plugged in?"]),
                How::Nobody => ("No gateway", ["Lamps need an IKEA gateway", "on the same network"]),
                How::Here | How::Locked => ("No lamps", ["Add some in IKEA’s app", ""]),
            };
            return stage::note(l, NOTE_Y, title, about);
        }
        let list = |l: &mut List, title: &str, rows: &Rows, room: Option<usize>| {
            stage::title(l, title);
            rows.draw(l, self.rows(room), |n| match self.listed(room).nth(n) {
                Some(i) => self.row(i),
                None => Row::new("Arrange rooms").about(Str::from("On your phone")).switch(None, 0),
            });
        };
        match self.page {
            Page::Dim(i) => self.draw_light(l, s, i),
            Page::Rooms => list(l, "Lights", &self.rooms, None),
            Page::Room(i) => {
                list(l, self.places[i].name.as_str(), &self.lamps, Some(i));
                stage::back(l, s);
            }
            Page::Scan => stage::scan(l, code, PAPER, "Scan to arrange rooms", "From your phone", NEEDS),
        }
    }
}
