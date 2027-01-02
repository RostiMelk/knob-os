use alloc::vec::Vec;

use gfx::{Arc, Glow, List, Pour, Rect, Wave, rgb, trig};

use crate::anim::{Spring, Step, lerp};
use crate::app::App;
use crate::assets::{self, ICONS_18, ICONS_38, TEXT_16, TEXT_22, TITLE_28};
use crate::ground::Ground;
use crate::host::{Coffee, Colleague, Event, Haptic, MAX_COLLEAGUES, OFFICES, Office, Tally, Token};
use crate::services::Services;
use crate::stage::{self, Button, Carousel, LINE_Y, MID, NOTE_Y, Person, Row, Rows, TILE_Y, TITLE_Y};
use crate::text::{Str, fit};
use crate::{Action, BLACK, WHITE};

/// How often to ask what's new while someone looks.
const FRESH_MS: u32 = 30_000;
/// How long they can take it back. The home waits a little longer than that.
const UNDO_MS: u32 = 6000;
/// Left alone that long, what they poured counts, or they've left.
const DONE_MS: u32 = 1600;
const LEFT_MS: u32 = 5000;
/// Until the line comes back once it's quiet.
const QUIET_MS: u32 = 250;
const LINE_MS: u32 = 450;

const LIGHT: u32 = 0x96552c;
const DOT: u16 = rgb(0x8a7464);
const QUARTER: u16 = rgb(0xcdb39c);
const AMBER: u16 = rgb(0xffc98d);
const CREAM: u16 = rgb(0xfbeedd);
const MUG: u16 = rgb(0xf6ebdd);
const HANDLE: u16 = rgb(0xc9b7a4);
const BROWN: u16 = rgb(0x4a2411);
const BEAN: u16 = rgb(0xb9743f);
const CREASE: u16 = rgb(0x3d1d0c);

/// How wide the picture in the middle is.
const PICTURE: f32 = 132.0;
/// Where everyone is around it, and where those nearby come closer.
const EDGE: f32 = 171.0;
const NEARBY: f32 = 157.0;
/// From here on a finger is on the edge.
const ON_EDGE: i32 = 136;
/// From one to the next for a finger.
const GAP: f32 = 60.0;
/// How far from the one in the middle the next ones are at least, in px.
const SPREAD: [f32; 4] = [0.0, 38.0, 68.0, 88.0];

/// Clicks for a pot, and for a cup the other way.
const POT: i32 = 3;
const CUP: i32 = 2;
/// Where the coffee stands before anyone pours, with one pot, two, and less a
/// cup. None of it is ever level with the text.
const START: f32 = 311.0;
const ONE: f32 = 214.0;
const TWO: f32 = 104.0;
const LESS: f32 = 350.0;
const EMPTY: f32 = 392.0;

const UNDO: Button = Button::new(MID, 289, 104);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// Everyone around the edge, by name, after the heroes at the top.
    People,
    /// The same, the best first, and the office after the last.
    Heroes,
    Offices,
}

#[derive(Clone, Copy)]
struct Drinker {
    id: u32,
    person: Person,
    tally: Option<Tally>,
}

const NOBODY: Drinker = Drinker { id: 0, person: Person { name: Str::new(), picture: None, color: 0 }, tally: None };

/// How much there is, and how it still moves.
struct Liquid {
    level: Spring,
    tilt: Spring,
    /// How high the waves are.
    swell: Spring,
    phase: f32,
}

#[derive(Clone, Copy)]
struct Bean {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    /// In turns.
    angle: f32,
    spin: f32,
}

/// Beans that rain on whoever made a pot.
struct Rain {
    left: u32,
    wait: u32,
    seed: u32,
    beans: Vec<Bean>,
}

/// What they get to hear for what they logged, their streak before that, and
/// when it was.
struct Said {
    text: Str<48>,
    before: u16,
    at: u32,
}

/// Turn to yourself, tap, and turn on: to the right that's a pot, to the left a
/// cup.
pub struct AppMain {
    page: Page,
    office: Option<u8>,
    token: Token,
    waiting: u8,
    /// An office is too much for the chip's own memory, which the rest of this is in.
    all: Vec<Drinker>,
    /// Whether they've been told at all.
    known: bool,
    /// Those who had any, the best first.
    heroes: Vec<u8>,
    choice: Carousel,
    rank: Carousel,
    offices: Rows,
    /// How many clicks they've poured.
    pours: Option<i32>,
    /// How much that's what the screen is for.
    pouring: Spring,
    liquid: Liquid,
    rain: Rain,
    /// Since when they've had the mug.
    sip: Option<u32>,
    mug: Spring,
    sink: Spring,
    /// The picture, when something lands on it.
    pop: Spring,
    /// How far the marks of the heroes are out.
    grown: Spring,
    said: Option<Said>,
    cheers: usize,
    looked: Option<u32>,
    touched: u32,
    /// For how long nobody has turned it.
    still: u32,
}

/// What someone is who's that far ahead, or behind.
fn standing(balance: i16) -> &'static str {
    match balance {
        6.. => "Coffee hero",
        1.. => "In credit",
        0 => "Even",
        -5.. => "Freeloader",
        _ => "Mega freeloader",
    }
}

/// So many clicks, as how many pots, how that reads, and what it's worth.
fn poured(clicks: i32) -> Option<(u8, &'static str, &'static str)> {
    const TWICE: i32 = POT * 2;
    match clicks {
        TWICE.. => Some((2, "Two pots", "+6")),
        POT.. => Some((1, "One pot", "+4")),
        c if c <= -CUP => Some((0, "One cup", "-1")),
        _ => None,
    }
}

/// A part of 1 as an angle.
fn angle(turns: f32) -> u16 {
    (turns * 65536.0) as i32 as u16
}

/// In 1/16 px.
fn at(turn: u16, r: f32) -> (i32, i32) {
    let r = (r * 16.0) as i32;
    (MID * 16 + (trig::sin(turn) * r >> 14), MID * 16 - (trig::cos(turn) * r >> 14))
}

/// How far `k` is from `at` the shorter way, `of` going round.
fn away(k: usize, at: f32, of: usize) -> f32 {
    let (of, d) = (of as f32, k as f32 - at);
    d - of * stage::floor(d / of + 0.5) as f32
}

/// Whether that's the one at a quarter of the way round, or nearest to it.
fn on_quarter(k: usize, of: usize) -> bool {
    (0..4).any(|q| (q * of + 2) / 4 == k)
}

/// What's `d` places away, in turns. Nearby they make room for each other, and
/// whoever is further away closes up, so that nobody else moves.
fn spread(d: f32, of: usize) -> f32 {
    const PX: f32 = 1.0 / (core::f32::consts::TAU * 165.0);
    const CLOSED: f32 = 12.0;
    let (far, gap) = (d.abs(), 1.0 / of as f32);
    let more = |i: usize| (SPREAD[i] * PX - i as f32 * gap).max(0.0);
    let more = if far < 3.0 { lerp(more(far as usize), more(far as usize + 1), far % 1.0) } else { more(3) * (1.0 - (far - 3.0) / CLOSED).max(0.0) };
    (far * gap + more).min(0.5) * d.signum()
}

fn part(alpha: f32) -> u32 {
    (alpha.clamp(0.0, 1.0) * 32.0 + 0.5) as u32
}

impl Liquid {
    const fn new() -> Liquid {
        Liquid { level: Spring::bouncy(EMPTY, 9.0, 0.15), tilt: Spring::bouncy(0.0, 9.0, 0.7), swell: Spring::new(0.0, 2.2), phase: 0.0 }
    }

    fn pushed(&mut self, by: i32) {
        self.tilt.speed += by.clamp(-3, 3) as f32 * 45.0;
        self.swell.at = (self.swell.at + 1.2 * by.abs() as f32).min(4.0);
    }

    fn shows(&self) -> bool {
        self.level.at < EMPTY - 10.0
    }

    fn step(&mut self, by: Step) -> bool {
        let moving = self.level.step(by) | self.tilt.step(by) | self.swell.step(by);
        if self.shows() {
            self.phase = (self.phase + by.ms as f32 / 1000.0) % 100.0;
        }
        moving
    }

    fn draw(&self, l: &mut List) {
        let px = |v: f32| (v * 16.0) as i32;
        let wave = |high: f32, speed: f32, step: i32| Wave { high: px(high), at: angle(self.phase * speed), step };
        let waves = [wave(1.6 + self.swell.at, 0.45, 300), wave(1.0 + self.swell.at * 0.5, -0.32, 520)];
        l.pour(Pour { y: px(self.level.at), tilt: px(self.tilt.at), waves }, &coffee(), CREAM, 32);
    }
}

/// Lighter the nearer to the top of the screen.
fn coffee() -> Glow {
    const ABOVE: i32 = 260;
    const R: i32 = 640;
    let colors = core::array::from_fn(|i| {
        let y = (i as i32 * R / 32 - ABOVE) as f32;
        gfx::glow::blend(0x9a5a30, 0x2c1408, ((y - 90.0) / 270.0).clamp(0.0, 1.0))
    });
    Glow { x: MID, y: -ABOVE, r: R, colors, ..Glow::NONE }
}

impl Rain {
    /// How far the middle of a bean is from that of the picture when they touch.
    const TOUCH: f32 = PICTURE / 2.0 + 11.0;

    /// From -0.5 to 0.5.
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (self.seed >> 16 & 0x3ff) as f32 / 1023.0 - 0.5
    }

    /// Whether one landed on the picture, and whether any are left.
    fn step(&mut self, by: Step) -> (bool, bool) {
        if by.calm {
            self.left = 0;
        }
        self.wait = self.wait.saturating_sub(by.ms);
        if self.left > 0 && self.wait == 0 {
            (self.left, self.wait) = (self.left - 1, 60);
            let [x, vx, angle, spin] = [0; 4].map(|_| self.random());
            self.beans.push(Bean { x: MID as f32 + x * 160.0, y: -20.0, vx: vx * 60.0, vy: 120.0, angle, spin: spin * 3.0 });
        }
        let mut landed = false;
        for b in &mut self.beans {
            let mut left = by.ms;
            while left > 0 {
                let ms = left.min(6);
                landed |= b.step(ms as f32 / 1000.0);
                left -= ms;
            }
        }
        self.beans.retain(|b| b.y < 380.0);
        (landed, self.left > 0 || !self.beans.is_empty())
    }
}

impl Bean {
    fn step(&mut self, s: f32) -> bool {
        self.vy += 1000.0 * s;
        self.x += self.vx * s;
        self.y += self.vy * s;
        self.angle += self.spin * s;
        let (dx, dy) = (self.x - MID as f32, self.y - TILE_Y as f32);
        let square = dx * dx + dy * dy;
        if square >= Rain::TOUCH * Rain::TOUCH {
            return false;
        }
        // That's close to the root, for it has only just got there.
        let far = (square / Rain::TOUCH + Rain::TOUCH) * 0.5;
        let (nx, ny) = (dx / far, dy / far);
        (self.x, self.y) = (MID as f32 + nx * Rain::TOUCH, TILE_Y as f32 + ny * Rain::TOUCH);
        let into = self.vx * nx + self.vy * ny;
        if into < 0.0 {
            self.vx -= 1.55 * into * nx;
            self.vy -= 1.55 * into * ny;
            self.spin += nx * 0.5;
        }
        into < -200.0
    }

    fn draw(&self, l: &mut List) {
        let (x, y) = trig::direction(angle(self.angle));
        let mut line = |long: i32, width: i32, color: u16| {
            let (cx, cy) = ((self.x * 16.0) as i32, (self.y * 16.0) as i32);
            let (dx, dy) = (x * long >> 14, y * long >> 14);
            l.bar((cx - dx, cy - dy), (cx + dx, cy + dy), width, color, 32);
        };
        line(5 * 16, 21 * 16, BEAN);
        line(9 * 16, 40, CREASE);
    }
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            page: Page::People,
            office: None,
            token: Token::Fine,
            waiting: 0,
            all: Vec::new(),
            known: false,
            heroes: Vec::new(),
            choice: Carousel::new(),
            rank: Carousel::new(),
            offices: Rows::new(122, 3),
            pours: None,
            pouring: Spring::new(0.0, 15.0),
            liquid: Liquid::new(),
            rain: Rain { left: 0, wait: 0, seed: 7, beans: Vec::new() },
            sip: None,
            mug: Spring::bouncy(0.0, 11.0, 0.12),
            sink: Spring::bouncy(0.0, 10.0, 0.3),
            pop: Spring::bouncy(1.0, 14.0, 0.5),
            grown: Spring::bouncy(0.0, 8.0, 0.2),
            said: None,
            cheers: 0,
            looked: None,
            touched: 0,
            still: LINE_MS,
        }
    }

    /// Everyone, and the heroes before them.
    fn places(&self) -> usize {
        self.all.len() + 1
    }

    fn chosen(&self) -> Option<&Drinker> {
        self.all.get(self.choice.center(self.places()).checked_sub(1)?)
    }

    /// And the office after them.
    fn ranks(&self) -> usize {
        self.heroes.len() + 1
    }

    /// Who's that far up, unless it's the office.
    fn hero(&self, rank: usize) -> Option<&Drinker> {
        self.heroes.get(rank).map(|i| &self.all[*i as usize])
    }

    fn two_at_once(&self) -> bool {
        self.office.is_some_and(|i| OFFICES[i as usize].pots > 1)
    }

    /// The page, unless they have to say where they are first.
    fn page(&self) -> Page {
        if self.office.is_none() { Page::Offices } else { self.page }
    }

    fn meet(&mut self, all: &[Colleague]) {
        let chosen = self.chosen().map(|d| d.id);
        self.all.reserve_exact(MAX_COLLEAGUES + 1 - self.all.len());
        for (i, c) in all.iter().take(MAX_COLLEAGUES).enumerate() {
            // Those who were there already keep their faces.
            match self.all[i..].iter().position(|d| d.id == c.id) {
                Some(further) => self.all[i..=i + further].rotate_right(1),
                None => self.all.insert(i, Drinker { id: c.id, ..NOBODY }),
            }
            let to = &mut self.all[i];
            to.person.name = Str::from(c.name);
            to.person.color = stage::COLORS[c.id as usize % stage::COLORS.len()];
            to.tally = c.tally;
        }
        self.all.truncate(all.len());
        if let Some(id) = chosen && self.chosen().is_none_or(|d| d.id != id) {
            self.choice.jump(self.all.iter().position(|d| d.id == id).map_or(0, |i| i as i32 + 1));
        }
        self.rank();
    }

    fn rank(&mut self) {
        let worth = |d: &Drinker| d.tally.map_or((0, 0), |t| (t.balance, t.pots));
        let some = |d: &Drinker| d.tally.is_some_and(|t| t.pots + t.cups > 0);
        self.heroes.clear();
        self.heroes.extend((0..self.all.len()).filter(|i| some(&self.all[*i])).map(|i| i as u8));
        self.heroes.sort_by_key(|i| core::cmp::Reverse(worth(&self.all[*i as usize])));
    }

    /// Has the home get what's near them first.
    fn look(&mut self, s: &mut Services) {
        self.looked = Some(s.now());
        let best = || self.heroes.first().copied().unwrap_or(0);
        let who = match self.page {
            Page::Heroes => self.heroes.get(self.rank.center(self.ranks())).copied().unwrap_or_else(best),
            _ => self.choice.center(self.places()).checked_sub(1).map_or_else(best, |i| i as u8),
        };
        s.act(Action::Coffee(Coffee::Look(who)));
    }

    fn start(&mut self) {
        self.stop();
        self.pours = Some(0);
        self.liquid.level.to = START;
    }

    /// Nothing is poured, and nothing celebrated.
    fn stop(&mut self) {
        (self.pours, self.said, self.sip, self.rain.left) = (None, None, None, 0);
        (self.mug.to, self.sink.to, self.liquid.level.to) = (0.0, 0.0, EMPTY);
    }

    fn pour(&mut self, by: i32, clicks: i32, s: &mut Services) {
        let most = if self.two_at_once() { POT * 2 } else { POT };
        let to = (clicks + by).clamp(-CUP, most);
        let what = poured(to);
        s.act(if what != poured(clicks) && what.is_some() { Haptic::Bump } else { Haptic::Tick });
        self.pours = Some(to);
        self.liquid.pushed(by);
        self.liquid.level.to = match what {
            Some((2, ..)) => TWO,
            Some((1, ..)) => ONE,
            Some(_) => LESS,
            None if to > 0 => lerp(START, 306.0, to as f32 / 2.0),
            None => lerp(START, LESS, -to as f32 / 2.0),
        };
    }

    /// They've poured what they wanted to, if anything.
    fn done(&mut self, clicks: i32, s: &mut Services) {
        const CHEERS: [[&str; 4]; 2] = [["Enjoy!", "Cup logged", "Skål!", "Drink up!"], ["What a hero!", "Fresh pot!", "Legend move", "Brewtiful!"]];
        self.stop();
        let Some(((pots, ..), who)) = poured(clicks).zip(self.chosen()) else { return };
        let (id, before) = (who.id, who.tally.map_or(0, |t| t.streak));
        s.act(Action::Coffee(Coffee::Log { who: id, pots }));
        s.act(Haptic::Bump);
        let text = if pots > 1 { "Double hero!" } else { CHEERS[pots as usize][self.cheers % 4] };
        self.said = Some(Said { text: Str::from(text), before, at: s.now() });
        self.cheers += 1;
        match pots {
            0 => (self.sip, self.mug.to) = (Some(s.now()), 1.0),
            _ => (self.rain.left, self.rain.wait) = (6 + 7 * pots as u32, 250),
        }
    }

    /// Whether something is going on that takes all of the screen.
    fn is_busy(&self) -> bool {
        self.pours.is_some() || self.rain.left > 0 || !self.rain.beans.is_empty() || self.mug.at > 0.02
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, _s: &mut Services) {
        match *e {
            Event::Colleagues(Office { which, token, waiting, people }) => {
                if which != self.office {
                    self.stop();
                    self.page = Page::People;
                    self.all.clear();
                    self.choice.jump(0);
                    self.rank.jump(0);
                }
                (self.office, self.token, self.waiting, self.known) = (which, token, waiting, people.is_some());
                self.meet(people.unwrap_or_default());
                let streak = self.chosen().and_then(|d| d.tally).map_or(0, |t| t.streak);
                if let Some(Said { text, before, .. }) = &mut self.said
                    && streak > *before
                    && streak > 1
                {
                    text.clear();
                    text.push("Day ");
                    text.number(streak as u32);
                    text.push(" in a row!");
                }
            }
            Event::Portrait(id, face) => {
                if let Some(d) = self.all.iter_mut().find(|d| d.id == id) {
                    d.person.picture = Some(face);
                }
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.stop();
        (self.page, self.looked) = (Page::People, None);
        self.choice.jump(0);
    }

    fn leave(&mut self, _s: &mut Services) {
        if self.pours.is_some() {
            self.stop();
        }
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        self.touched = s.now();
        match self.page() {
            Page::Offices => self.offices.turn(by, OFFICES.len(), s),
            Page::People if self.all.is_empty() => {}
            Page::People => {
                if let Some(clicks) = self.pours {
                    self.pour(by, clicks, s);
                    return true;
                }
                self.stop();
                self.choice.by(by);
                s.act(Haptic::Tick);
                self.look(s);
            }
            Page::Heroes => {
                self.rank.by(by);
                s.act(Haptic::Tick);
                self.look(s);
            }
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.touched = s.now();
        let (dx, dy) = (x - MID, y - MID);
        let edge = (dx * dx + dy * dy > ON_EDGE * ON_EDGE).then(|| trig::turn(dx as f32, dy as f32) as f32 / 65536.0);
        match self.page() {
            Page::Offices => {
                if let Some(i) = self.offices.tap(y, OFFICES.len()) {
                    self.page = Page::People;
                    s.act(Action::Coffee(Coffee::Office(i as u8)));
                }
            }
            Page::People if self.all.is_empty() => {
                if stage::on_pill(x, y) {
                    self.page = Page::Offices;
                }
            }
            Page::People => {
                if let Some(clicks) = self.pours {
                    self.done(clicks, s);
                } else if self.said.is_some() && UNDO.holds(x, y) {
                    self.stop();
                    s.act(Action::Coffee(Coffee::Undo));
                } else if let Some(turns) = edge {
                    let (of, from) = (self.places(), self.choice.center(self.places()));
                    let off = |k: &usize| {
                        let there = from as f32 / of as f32 + spread(away(*k, from as f32, of), of) - turns;
                        (there - stage::floor(there + 0.5) as f32).abs()
                    };
                    let to = (0..of).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0);
                    self.stop();
                    self.choice.follow(to, of);
                    s.act(Haptic::Click);
                    self.look(s);
                } else if self.chosen().is_some() {
                    self.start();
                    s.act(Haptic::Click);
                } else {
                    self.rank.jump(0);
                    self.grown.jump(0.0);
                    self.grown.to = 1.0;
                    self.page = Page::Heroes;
                    self.look(s);
                }
            }
            Page::Heroes => {
                let at = self.rank.center(self.ranks());
                if let Some(turns) = edge {
                    self.rank.follow((turns * self.ranks() as f32 + 0.5) as usize % self.ranks(), self.ranks());
                    s.act(Haptic::Click);
                    self.look(s);
                } else if let Some(i) = self.heroes.get(at) {
                    self.choice.jump(*i as i32 + 1);
                    self.page = Page::People;
                    self.look(s);
                } else {
                    self.offices.jump(self.office.unwrap_or(0) as usize);
                    self.page = Page::Offices;
                }
            }
        }
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        self.touched = s.now();
        match self.page() {
            Page::People if !self.all.is_empty() && self.pours.is_none() => {
                self.stop();
                self.choice.drag(dx, GAP);
            }
            _ => return false,
        }
        true
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        self.choice.drop(speed, GAP, 8.0);
        self.look(s);
    }

    fn back(&mut self, _s: &mut Services) {
        if self.pours.is_some() {
            self.stop();
        }
        self.page = match self.page {
            Page::Offices if !self.all.is_empty() => Page::Heroes,
            _ => Page::People,
        };
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        match self.page() {
            Page::Offices => stage::BAR_R,
            // That's where they take it back.
            _ if self.said.is_some() => stage::NO_BAR,
            _ => stage::BAR_IN_TICKS_R,
        }
    }

    fn status(&self, _s: &Services) -> Str<48> {
        Str::from(self.office.map_or("", |i| OFFICES[i as usize].name))
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let since = |then: u32| s.now().wrapping_sub(then);
        let idle = since(self.touched);
        if self.said.as_ref().is_some_and(|said| since(said.at) > UNDO_MS) {
            self.said = None;
            self.still = 0;
        }
        if let Some(then) = self.sip {
            let t = since(then);
            (self.mug.to, self.sink.to) = ((t < 2100) as u32 as f32, (1000..2100).contains(&t) as u32 as f32);
            if t >= 2100 {
                self.sip = None;
            }
        }
        if let Some(clicks) = self.pours
            && idle > if poured(clicks).is_some() { DONE_MS } else { LEFT_MS }
        {
            self.done(clicks, s);
        }
        if self.office.is_some() && self.looked.is_none_or(|then| s.now().wrapping_sub(then) > FRESH_MS) {
            self.look(s);
        }
        self.pouring.to = self.pours.is_some() as u32 as f32;
        let turns = self.choice.step(by) | self.rank.step(by);
        let apart = |c: &Carousel| (c.at.at - c.at.to).abs() > 0.1 || c.held();
        self.still = if apart(&self.choice) || apart(&self.rank) || self.is_busy() { 0 } else { (self.still + by.ms).min(LINE_MS) };
        if by.calm {
            self.still = LINE_MS;
        }
        let (landed, rains) = self.rain.step(by);
        if landed {
            self.pop.speed -= 0.25;
        }
        let pours = self.liquid.step(by) | self.pouring.step(by) | self.pours.is_some();
        let sips = self.mug.step(by) | self.sink.step(by) | self.sip.is_some() | self.pop.step(by);
        turns | pours | rains | sips | self.grown.step(by) | self.offices.tick(by) | self.said.is_some() | (self.still < LINE_MS)
    }

    fn ground(&self, _s: &Services) -> Option<Ground> {
        Some(Ground::Plain(BLACK))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        if self.token == Token::Missing {
            return stage::note(l, NOTE_Y, "Not set up", ["Add a Sanity token on the page", "that installs the knob"]);
        }
        match self.page() {
            Page::People if self.all.is_empty() => self.draw_nobody(l, s),
            Page::People => self.draw_people(l, s),
            Page::Heroes => self.draw_heroes(l),
            Page::Offices => {
                stage::heading(l, "Your office", "Where is this knob?");
                self.offices.draw(l, OFFICES.len(), |i| Row::new(OFFICES[i].name).chosen(self.office == Some(i as u8)));
            }
        }
    }
}

/// What's on the edge is lit from there.
fn lamp(l: &mut List, turn: u16, strong: f32) {
    if strong > 0.02 {
        let (x, y) = at(turn, 176.0);
        l.spot(Glow::halo(x >> 4, y >> 4, 185, 0, LIGHT, strong));
    }
}

fn words(l: &mut List, title: &str, about: &str, (strong, quiet): (f32, f32)) {
    stage::line(l, TITLE_Y, TITLE_28, fit(&TITLE_28, title, 250).as_str(), WHITE, part(strong));
    stage::line(l, LINE_Y, TEXT_16, about, WHITE, part(quiet) * 24 / 32);
}

/// Its front, `x` being its middle and `y` its top. What's in it is drawn
/// between that and its `back`.
fn mug_back(l: &mut List, x: i32, y: i32, w: i32, h: i32) {
    let outside = core::mem::replace(&mut l.offset, (0, 0));
    l.offset = (outside.0 + x + w / 2 - MID, outside.1 + y + h * 2 / 5 - MID);
    l.arc(Arc { outer: h * 5, inner: h * 3, start: 0, sweep: 0x8000 }, HANDLE, 32);
    l.offset = outside;
    l.round(Rect::sized(x - w / 2, y - 9, w, 30), 9, HANDLE, 32);
    l.round(Rect::sized(x - w / 2 + 6, y - 5, w - 12, 20), 6, BROWN, 32);
}

fn mug_front(l: &mut List, x: i32, y: i32, w: i32, h: i32, label: &str) {
    l.round(Rect::sized(x - w / 2, y, w, h / 2), 7, MUG, 32);
    l.round(Rect::sized(x - w / 2, y + 8, w, h - 8), h / 3, MUG, 32);
    stage::line(l, y + h / 2 + 1, TITLE_28, label, BROWN, 32);
}

impl AppMain {
    fn draw_place(&self, l: &mut List, y: i32) {
        stage::pill_at(l, y, assets::PIN, self.office.map_or("", |i| OFFICES[i as usize].name));
    }

    fn draw_nobody(&self, l: &mut List, s: &Services) {
        let (title, lines) = match self.token {
            Token::Refused => ("Sanity said no", ["Its token may be too old.", "Install the knob with a new one"]),
            _ if self.known => ("Nobody here", ["No one active in the studio", "works at this office"]),
            _ => ("Looking", [s.offline().unwrap_or("for who works here"), ""]),
        };
        self.draw_place(l, 68);
        stage::note(l, NOTE_Y, title, lines);
    }

    fn draw_people(&self, l: &mut List, s: &Services) {
        let pouring = self.pouring.at.clamp(0.0, 1.0);
        let busy = self.is_busy() && self.pours.is_none();
        let here = angle(self.choice.at.at / self.places() as f32);
        if self.liquid.shows() {
            self.liquid.draw(l);
        } else {
            // It comes back as the last of the coffee leaves.
            lamp(l, here, 0.5 * (1.0 - (EMPTY - self.liquid.level.at).abs() / 10.0));
        }
        if !busy {
            let whole = l.alpha;
            l.alpha = (whole as u32 * part(1.0 - pouring * 2.0) / 32) as u8;
            self.draw_edge(l);
            l.alpha = whole;
        }

        // It follows the turn a little.
        let off = (self.choice.at.at - self.choice.points_at() as f32).clamp(-1.0, 1.0);
        let (sin, cos) = (trig::sin(here) as f32 / 16384.0, trig::cos(here) as f32 / 16384.0);
        let (x, y) = (MID as f32 - cos * off * 22.0, TILE_Y as f32 - sin * off * 10.0 + self.sink.at * 14.0);
        let seen = 1.0 - off.abs() * 0.75;
        let size = stage::pressed(PICTURE * (1.0 - off.abs() * 0.04) * self.pop.at, s.press);

        let mug = self.mug.at.max(0.0);
        let mug_y = lerp(376.0, 200.0, mug) as i32;
        if mug > 0.01 {
            mug_back(l, MID, mug_y, 142, 112);
        }
        let Some(who) = self.chosen() else { return self.draw_start(l, (x, y, size), seen) };
        if pouring > 0.02 {
            l.disc((x * 16.0) as i32, (y * 16.0) as i32, ((size + 6.0 * pouring) * 16.0) as i32, CREAM, part(pouring));
        }
        stage::face(l, &who.person, x, y, size, part(seen));
        if mug > 0.01 {
            mug_front(l, MID, mug_y, 142, 112, "-1");
        }

        let quiet = if self.mug.to > 0.0 { 0.0 } else { (1.0 - pouring * 2.0).min(1.0 - mug * 1.6).clamp(0.0, 1.0) };
        if let Some(said) = &self.said {
            words(l, said.text.as_str(), "", (quiet, 0.0));
            if quiet == 1.0 {
                UNDO.draw(l, s, assets::UNDO, "Undo", None);
            }
        } else if quiet > 0.0 {
            let mut about = Str::<48>::new();
            match who.tally {
                None => about.push("Counting\u{2026}"),
                Some(Tally { pots: 0, cups: 0, .. }) => about.push("No coffee yet"),
                Some(t) if t.streak > 1 => {
                    about.number(t.streak as u32);
                    about.push(if t.at_risk { " days, make one today" } else { " days in a row" });
                }
                Some(t) => about.push(standing(t.balance)),
            }
            let rested = (self.still as f32 - QUIET_MS as f32) / (LINE_MS - QUIET_MS) as f32;
            words(l, who.person.name.as_str(), about.as_str(), (seen * quiet, rested * quiet));
        }
        if let Some(clicks) = self.pours {
            let shown = pouring * 2.0 - 1.0;
            let (worth, what) = match poured(clicks) {
                Some((_, what, worth)) => (worth, what),
                None => ("Turn", "Right to pour, left to drink"),
            };
            words(l, worth, what, (shown, shown));
        }
        for bean in &self.rain.beans {
            bean.draw(l);
        }
    }

    /// Before the first of them: who leads, and the way to the rest.
    fn draw_start(&self, l: &mut List, (x, y, size): (f32, f32, f32), seen: f32) {
        let mut about = Str::<48>::new();
        if self.token == Token::Refused {
            about.push("Sanity refused the token");
        } else if self.waiting > 0 {
            about.number(self.waiting as u32);
            about.push(" not sent yet");
        } else if let Some(best) = self.hero(0) {
            let name = best.person.name.as_str();
            about.push(fit(&TEXT_16, name.split(' ').next().unwrap_or(name), 150).as_str());
            about.push(" leads");
        } else {
            about.push("No coffee yet");
        }
        match self.hero(0) {
            Some(best) => stage::face(l, &best.person, x, y, size, part(seen)),
            None => badge(l, (x * 16.0) as i32, (y * 16.0) as i32, size, seen),
        }
        let rested = (self.still as f32 - QUIET_MS as f32) / (LINE_MS - QUIET_MS) as f32;
        words(l, "Heroes", about.as_str(), (seen, rested));
    }

    /// Everyone is always in the same place, and those around the one in the
    /// middle have a face.
    fn draw_edge(&self, l: &mut List) {
        const FACE: f32 = 0.12;
        let (of, here) = (self.places(), self.choice.at.at);
        let place = |k: usize| {
            let d = away(k, here, of);
            let near = (1.15 - d.abs() / 2.9).clamp(0.0, 1.0);
            (at(angle(here / of as f32 + spread(d, of)), lerp(EDGE, NEARBY, near)), d.abs(), near)
        };
        for k in 0..of {
            let ((x, y), _, near) = place(k);
            if near >= FACE {
                continue;
            }
            let (size, color) = if k == 0 { (8, AMBER) } else if on_quarter(k, of) { (6, QUARTER) } else { (4, DOT) };
            l.disc(x, y, size * 16, color, 28);
        }
        let middle = stage::floor(here + 0.5);
        for i in [3, -3, 2, -2, 1, -1, 0] {
            // With only a few of them, they'd be there twice.
            if i * 2 > of as i32 || i * 2 <= -(of as i32) {
                continue;
            }
            let k = (middle + i).rem_euclid(of as i32) as usize;
            let ((x, y), far, near) = place(k);
            if near < FACE {
                continue;
            }
            let size = lerp(6.0, 34.0, near);
            if far < 0.5 {
                l.disc(x, y, ((size + 5.0) * 16.0) as i32, CREAM, 32);
            }
            match k.checked_sub(1) {
                Some(i) => stage::face(l, &self.all[i].person, x as f32 / 16.0, y as f32 / 16.0, size, part(lerp(0.35, 1.0, near))),
                None => badge(l, x, y, size, 1.0),
            }
        }
    }

    fn draw_heroes(&self, l: &mut List) {
        let (of, here) = (self.ranks(), self.rank.at.at);
        let now = self.rank.center(of);
        let balance = |d: &Drinker| d.tally.map_or(0, |t| t.balance);
        let [first, last] = [self.hero(0), self.hero(of.saturating_sub(2))].map(|d| d.map_or(0, balance));
        // How good that is, from the last of them to the first.
        let good = |d: &Drinker| (balance(d) - last) as f32 / (first - last).max(1) as f32;
        lamp(l, angle(here / of as f32), 0.5);
        for k in 0..of {
            let turn = angle(k as f32 / of as f32);
            let near = (1.0 - away(k, here, of).abs()).max(0.0);
            let long = self.hero(k).map_or(0.0, |d| good(d) * 24.0);
            let long = long * self.grown.at.max(0.0) + near * 3.0;
            l.bar(at(turn, 172.0), at(turn, 171.0 - long), lerp(4.0 * 16.0, 6.0 * 16.0, near) as i32, if near > 0.5 { AMBER } else { rgb(0xa08470) }, lerp(18.0, 32.0, near) as u32);
        }
        let off = (here - self.rank.points_at() as f32).clamp(-1.0, 1.0);
        let (x, seen) = (MID as f32 - off * 14.0, 1.0 - off.abs() * 0.6);
        let Some(who) = self.hero(now) else {
            l.disc((x * 16.0) as i32, 150 * 16, 100 * 16, WHITE, 3);
            stage::icon(l, x as i32, 150, ICONS_38, assets::PIN, WHITE, part(seen));
            return words(l, OFFICES[self.office.unwrap_or(0) as usize].name, "Change office", (seen, seen));
        };
        let (top, size) = (146, 100.0);
        let y = top as f32 + lerp(18.0, -34.0, good(who));
        if now == 0 {
            wreath(l, x, y, size / 2.0, (1.0 - off.abs() * 1.5).max(0.0) * self.grown.at);
        }
        mug_back(l, x as i32, top, 128, 84);
        stage::face(l, &who.person, x, y, size, 32);
        let (mut rank, mut about) = (Str::<8>::new(), Str::<48>::new());
        rank.number(now as u32 + 1);
        mug_front(l, x as i32, top, 128, 84, rank.as_str());
        about.push(if balance(who) > 0 { "+" } else { "" });
        about.signed(balance(who) as i32);
        words(l, who.person.name.as_str(), "", (seen, 0.0));
        stage::line(l, LINE_Y + 1, TEXT_22, about.as_str(), AMBER, part(seen));
    }
}

/// Where the heroes are.
fn badge(l: &mut List, x: i32, y: i32, size: f32, seen: f32) {
    l.disc(x, y, (size * 16.0) as i32, AMBER, part(seen));
    if size > 24.0 {
        stage::icon(l, x >> 4, y >> 4, if size > 60.0 { ICONS_38 } else { ICONS_18 }, assets::TROPHY, BROWN, part(seen));
    }
}

/// Leaves up both sides of a picture that's `r` wide.
fn wreath(l: &mut List, x: f32, y: f32, r: f32, grown: f32) {
    for k in 0..16 {
        let (side, up) = (if k % 2 == 0 { 1.0 } else { -1.0 }, (k / 2) as f32);
        let long = 13.0 * (grown * 2.2 - up * 0.15).clamp(0.0, 1.0);
        if long < 1.0 {
            continue;
        }
        // Each points on along the picture, and a little away from it.
        let turn = angle(0.41 - up * 0.047);
        let lean = turn.wrapping_sub(angle(0.15));
        let place = |r: f32, long: f32| {
            let part = |f: fn(u16) -> i32| (f(turn) as f32 * r + f(lean) as f32 * long) / 1024.0;
            ((x * 16.0 + side * part(trig::sin)) as i32, (y * 16.0 - part(trig::cos)) as i32)
        };
        l.bar(place(r + 9.0, 0.0), place(r + 9.0, long), 8 * 16, CREAM, 32);
    }
}
