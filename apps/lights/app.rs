use gfx::{Code, List, Shine, W, rgb};

use crate::anim::{Spring, Step, lerp};
use crate::app::{App, Stays};
use crate::host::{Action, Dim, Event, Haptic, Lamp, Lamps, MAX_LAMPS};
use crate::services::Services;
use crate::stage::{self, Carousel, NEAR, SMALL, Tile, Way};
use crate::text::{Str, fit};
use crate::touch::Swipe;
use crate::{WHITE, assets};

/// Others switch them too, so it asks this often while someone looks.
const FRESH_MS: u32 = 10_000;
/// A detent, in percent.
const STEP: i32 = 5;
const DIM: Way = Way { icon: assets::LIGHT, label: "Dim" };
const PAPER: stage::Paper = stage::Paper { card: rgb(0xFFE9B8), ink: rgb(0x46300A), around: rgb(0x1A1408) };

#[derive(Clone, Copy)]
struct Place {
    name: Str<32>,
    on: bool,
    level: Option<u8>,
    color: u32,
    there: bool,
    all: bool,
    /// How much light it gives, 0 to 1, on its way to what it should be.
    shines: Spring,
}

impl Place {
    const NONE: Place = Place { name: Str::new(), on: false, level: None, color: 0, there: false, all: false, shines: Spring::new(0.0, 16.0) };

    fn percent(&self) -> u8 {
        if self.on { self.level.unwrap_or(100) } else { 0 }
    }

    /// `strong` is how bright the light gets where it's the brightest.
    fn shine(&self, strong: f32) -> Shine {
        let lit = self.shines.at.clamp(0.0, 1.0);
        // It comes on from what it looks like when it's off.
        let on = (lit / LEAST).min(1.0);
        let (pale, deep) = (mixed(self.color, 0xffffff, 0.3), deep(self.color));
        let core = mixed(deep, pale, lit * strong);
        Shine {
            core: mixed(OFF.core, mixed(0, core, lerp(0.7, 1.0, lit) * strong), on),
            edge: mixed(OFF.edge, mixed(0, deep, lerp(0.12, 0.8, lit) * strong), on),
        }
    }
}

const OFF: Shine = Shine { core: 0x2a2a2d, edge: 0x1a1a1c };
/// How much the dimmest lamp shines.
const LEAST: f32 = 0.2;

fn mixed(from: u32, to: u32, t: f32) -> u32 {
    let part = |shift: u32| (lerp((from >> shift & 255) as f32, (to >> shift & 255) as f32, t) as u32) << shift;
    part(16) | part(8) | part(0)
}

/// What a color becomes where there's less of it. Lamps say how white they are
/// in pale colors, and those would only turn gray.
fn deep(color: u32) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|shift| (color >> shift & 255) as i32);
    let white = g >= 0xc0 && b >= 0x60 && r + 16 >= b && (r - g).abs() < 64;
    if white { mixed(0x9dbcff, 0xff9838, ((r - b + 10) as f32 / 90.0).clamp(0.0, 1.0)) } else { color }
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    Unknown,
    Nobody,
    Locked,
    Lost,
    Here,
}

/// Lamps to turn through, where a tap switches one. Under them is a way to dim it.
pub struct AppMain {
    how: How,
    places: [Place; MAX_LAMPS],
    count: usize,
    row: Carousel,
    dims: bool,
    code: Option<&'static Code>,
    /// When it asked last.
    asked: Option<u32>,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { how: How::Unknown, places: [Place::NONE; MAX_LAMPS], count: 0, row: Carousel::new(), dims: false, code: None, asked: None }
    }

    fn nth(&self, i: i32) -> usize {
        i.rem_euclid(self.count.max(1) as i32) as usize
    }

    fn at(&self) -> usize {
        self.nth(self.row.points_at())
    }

    /// The one in the middle.
    fn place(&self) -> Option<&Place> {
        self.places[..self.count].get(self.at()).filter(|_| self.how == How::Here)
    }

    fn know(&mut self, all: &[Lamp]) {
        let on = self.place().map(|p| p.name);
        let first = self.count == 0;
        self.count = all.len().min(MAX_LAMPS);
        for (to, lamp) in self.places.iter_mut().zip(all) {
            let name = Str::from(lamp.name);
            let shines = if to.name == name { to.shines } else { Spring::new(0.0, 16.0) };
            *to = Place { name, on: lamp.on, level: lamp.level, color: lamp.color, there: lamp.there, all: lamp.all, shines };
            to.shines.to = shines_at(to);
            if first {
                to.shines.jump(to.shines.to);
            }
        }
        // Someone may have named another one, before the one they look at.
        let still = on.and_then(|name| self.places[..self.count].iter().position(|p| p.name == name));
        if still != Some(self.at()) {
            self.row.jump(still.unwrap_or(0) as i32);
        }
    }

    fn set(&mut self, dim: Dim, s: &mut Services) {
        let at = self.at();
        let place = &mut self.places[at];
        match dim {
            Dim::On => place.on = true,
            Dim::To(0) => place.on = false,
            Dim::To(level) => (place.on, place.level) = (true, Some(level)),
        }
        place.shines.to = shines_at(place);
        s.act(Action::Lamp(at as u8, dim));
    }
}

/// Even the dimmest looks lit.
fn shines_at(place: &Place) -> f32 {
    match place.percent() {
        0 => 0.0,
        level => lerp(LEAST, 1.0, level as f32 / 100.0),
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, _s: &mut Services) {
        match *e {
            Event::LampsAt(code) => self.code = Some(code),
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
                self.dims &= self.how == How::Here;
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.dims = false;
        self.asked = None;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        let Some(place) = self.place() else { return true };
        if !self.dims {
            self.row.by(by);
            s.act(Haptic::Tick);
            return true;
        }
        let now = place.percent();
        let to = match now as i32 / STEP * STEP + by * STEP {
            // The least there is, before it goes off.
            ..=0 if now > 1 => 1,
            to => to.clamp(0, 100),
        } as u8;
        if to != now {
            self.set(Dim::To(to), s);
            s.act(Haptic::Tick);
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let Some(place) = self.place().copied() else { return };
        if self.dims {
            self.dims = false;
        } else if place.there && place.level.is_some() && stage::on_way(x, y, s, &[DIM]).is_some() {
            self.dims = true;
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else if place.there {
            self.set(if place.on { Dim::To(0) } else { Dim::On }, s);
            s.act(Haptic::Click);
        }
    }

    fn drag(&mut self, dx: i32, _s: &mut Services) -> bool {
        let browses = !self.dims && self.place().is_some();
        if browses {
            self.row.drag(dx, NEAR);
        }
        browses
    }

    fn drop(&mut self, speed: f32, _s: &mut Services) {
        self.row.drop(speed, NEAR, 6.0);
    }

    fn swipe(&mut self, to: Swipe, _s: &mut Services) {
        self.dims &= to != Swipe::Right;
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if self.dims { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn stays(&self, _s: &Services) -> Stays {
        if self.how == How::Locked { Stays::Long } else { Stays::Briefly }
    }

    fn status(&self, _s: &Services) -> Str<48> {
        let mut out = Str::new();
        if self.how == How::Here {
            match self.places[..self.count].iter().filter(|p| p.on && p.there && !p.all).count() {
                0 => out.push("All off"),
                on => {
                    out.number(on as u32);
                    out.push(" on");
                }
            }
        }
        out
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let now = s.now();
        if self.asked.is_none_or(|t| now.wrapping_sub(t) > FRESH_MS) {
            self.asked = Some(now);
            s.act(Action::Lamps);
        }
        let mut moving = self.row.step(by);
        for place in &mut self.places[..self.count] {
            moving |= place.shines.step(by);
        }
        moving
    }

    fn ground(&self, _s: &Services) -> Option<u16> {
        Some(if self.how == How::Locked { PAPER.around } else { stage::PLAIN })
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let Some(place) = self.place() else {
            let (title, about) = match (self.how, self.code) {
                (_, None) => ("No network", ["Lights need Wi-Fi", ""]),
                (How::Locked, Some(code)) => {
                    stage::code(l, code, PAPER);
                    return stage::code_caption(l, "Scan to add your lamps", "They’re on an IKEA gateway");
                }
                (How::Unknown, _) => ("Looking", ["for your lamps", ""]),
                (How::Lost, _) => ("No answer", ["from the IKEA gateway.", "Is it plugged in?"]),
                (How::Nobody, _) => ("No gateway", ["Lamps need an IKEA gateway", "on the same network"]),
                (How::Here, _) => ("No lamps", ["Add some in IKEA’s app", ""]),
            };
            return stage::note(l, 158, title, about);
        };
        let mut level = Str::<8>::new();
        level.number(place.percent() as u32);
        level.push("%");
        if self.dims {
            // It shines from the top, dark enough to read on.
            l.shine(W * 8, W * 4, W * 16 * 9 / 5, place.shine(0.6), 32);
            stage::ticks(l, place.shines.at.min(1.0) * place.percent() as f32 * 0.6, WHITE, 32);
            let level = if place.on { level.as_str() } else { "Off" };
            stage::line(l, stage::CLOCK_Y, if place.on { assets::DIGITS_84 } else { assets::TITLE_28 }, level, WHITE, 32);
            return stage::line(l, 231, assets::TEXT_16, fit(&assets::TEXT_16, place.name.as_str(), 200).as_str(), WHITE, stage::SOFT);
        }
        let tile = |i: i32| Some(Tile::Lamp(self.places[self.nth(i)].shine(1.0)));
        stage::tiles(l, self.row.at.at, NEAR, SMALL, s.press, tile);
        let about = match place {
            Place { there: false, .. } => "No answer. Is it switched off?",
            Place { on: false, .. } => "Tap to switch on",
            Place { level: Some(_), .. } => level.as_str(),
            _ => "On",
        };
        stage::caption(l, place.name.as_str(), about);
        if place.there && place.level.is_some() {
            stage::ways(l, s, &[DIM]);
        } else {
            stage::countdown(l, s);
        }
    }
}
