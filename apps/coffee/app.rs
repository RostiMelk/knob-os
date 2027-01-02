mod brew;

use alloc::vec::Vec;

use gfx::{List, cup, rgb, trig};

use crate::anim::{Spring, Step, lerp};
use crate::app::App;
use crate::assets::{self, ICONS_18, ICONS_38, TEXT_16, TEXT_22, TITLE_28};
use crate::ground::Ground;
use crate::host::{Coffee, Colleague, Event, Haptic, MAX_COLLEAGUES, OFFICES, Office, Tally, Token};
use crate::services::Services;
use crate::stage::{self, Button, Carousel, LINE_Y, MID, NOTE_Y, Person, Row, Rows, TITLE_Y};
use crate::text::{Str, fit};
use crate::{Action, BLACK, WHITE};
use brew::{Brew, Look, Milk, earned};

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
/// For how long the cup shows what they just had.
const HAD_MS: u32 = 2600;

const AMBER: u16 = rgb(0xffc98d);
const CREAM: u16 = rgb(0xfbeedd);
const BROWN: u16 = rgb(0x4a2411);

/// How wide the picture in the middle is, and how far down.
const PICTURE: f32 = 112.0;
const PICTURE_Y: i32 = cup::SPOUT.1;
/// Where everyone is around it, and where those nearby come closer.
const EDGE: f32 = 176.0;
const NEARBY: f32 = 155.0;
/// From here on a finger is on the edge.
const ON_EDGE: i32 = 136;
/// From one to the next for a finger.
const GAP: f32 = 60.0;
/// How far from the one in the middle the next ones are at least, in px.
const SPREAD: [f32; 4] = [0.0, 38.0, 68.0, 88.0];

/// Clicks for a pot, and for a cup the other way.
const POT: i32 = 3;
const CUP: i32 = 2;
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
    brew: Brew,
    /// Since when they've had what they logged, and how many pots that was.
    had: Option<(u32, u8)>,
    /// The picture, when something lands on it.
    pop: Spring,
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
            brew: Brew::new(),
            had: None,
            pop: Spring::bouncy(1.0, 14.0, 0.5),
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
    fn ask(&mut self, s: &mut Services) {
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
        self.brew.ripple(1);
    }

    /// Nothing is poured, and nothing celebrated.
    fn stop(&mut self) {
        (self.pours, self.said, self.had) = (None, None, None);
    }

    fn pour(&mut self, by: i32, clicks: i32, s: &mut Services) {
        let most = if self.two_at_once() { POT * 2 } else { POT };
        let to = (clicks + by).clamp(-CUP, most);
        let what = poured(to);
        let more = what != poured(clicks) && what.is_some();
        s.act(if more { Haptic::Bump } else { Haptic::Tick });
        self.pours = Some(to);
        self.brew.push(by);
        if to != clicks {
            self.brew.ripple(1 + more as usize);
            self.pop.speed += if more { 1.4 } else { 0.5 };
        }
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
        self.had = Some((s.now(), pots));
        self.brew.ripple(3);
        self.pop.speed += if pots > 0 { 2.6 } else { -2.0 };
    }

    /// What's in the cup.
    fn look(&self) -> Look {
        if let Some(clicks) = self.pours {
            return match poured(clicks) {
                Some((2, ..)) => brew::HERO,
                Some((1, ..)) => Look { foam: 1.0, milk: Milk::Rings },
                Some(_) => brew::BLACK,
                None => Look { foam: brew::PLAIN.foam + clicks as f32 * 0.16, milk: Milk::None },
            };
        }
        match self.had {
            Some((_, 0)) => return brew::BLACK,
            Some(_) => return brew::HERO,
            None => {}
        }
        let who = match self.page {
            Page::Heroes => self.hero(self.rank.center(self.ranks())),
            _ if self.choice.center(self.places()) == 0 => return brew::HERO,
            _ => self.chosen(),
        };
        who.and_then(|d| d.tally).map_or(brew::PLAIN, |t| earned(t.balance))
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
        self.brew.empty();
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
                self.brew.push(by);
                s.act(Haptic::Tick);
                self.ask(s);
            }
            Page::Heroes => {
                self.rank.by(by);
                self.brew.push(by);
                s.act(Haptic::Tick);
                self.ask(s);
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
                    self.ask(s);
                } else if self.chosen().is_some() {
                    self.start();
                    s.act(Haptic::Click);
                } else {
                    self.rank.jump(0);
                    self.page = Page::Heroes;
                    self.ask(s);
                }
            }
            Page::Heroes => {
                let at = self.rank.center(self.ranks());
                if let Some(turns) = edge {
                    self.rank.follow((turns * self.ranks() as f32 + 0.5) as usize % self.ranks(), self.ranks());
                    s.act(Haptic::Click);
                    self.ask(s);
                } else if let Some(i) = self.heroes.get(at) {
                    self.choice.jump(*i as i32 + 1);
                    self.page = Page::People;
                    self.ask(s);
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
        self.ask(s);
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
        if self.had.is_some_and(|(then, _)| since(then) > HAD_MS) {
            self.had = None;
        }
        if let Some(clicks) = self.pours
            && idle > if poured(clicks).is_some() { DONE_MS } else { LEFT_MS }
        {
            self.done(clicks, s);
        }
        if self.office.is_some() && self.looked.is_none_or(|then| s.now().wrapping_sub(then) > FRESH_MS) {
            self.ask(s);
        }
        self.pouring.to = self.pours.is_some() as u32 as f32;
        let turns = self.choice.step(by) | self.rank.step(by);
        let apart = |c: &Carousel| (c.at.at - c.at.to).abs() > 0.1 || c.held();
        let stirs = apart(&self.choice) || apart(&self.rank);
        self.still = if stirs || self.pours.is_some() { 0 } else { (self.still + by.ms).min(LINE_MS) };
        if by.calm {
            self.still = LINE_MS;
        }
        let brews = self.brew.step(by, self.look(), stirs);
        let pours = self.pouring.step(by) | self.pours.is_some() | self.had.is_some() | self.pop.step(by);
        turns | brews | pours | self.offices.tick(by) | self.said.is_some() | (self.still < LINE_MS)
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
            Page::Heroes => self.draw_heroes(l, s),
            Page::Offices => {
                stage::heading(l, "Your office", "Where is this knob?");
                self.offices.draw(l, OFFICES.len(), |i| Row::new(OFFICES[i].name).chosen(self.office == Some(i as u8)));
            }
        }
    }
}

fn words(l: &mut List, title: &str, about: &str, (strong, quiet): (f32, f32)) {
    stage::line(l, TITLE_Y, TITLE_28, fit(&TITLE_28, title, 250).as_str(), WHITE, part(strong));
    stage::line(l, LINE_Y, TEXT_16, about, WHITE, part(quiet) * 24 / 32);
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
        self.brew.draw(l);
        let whole = l.alpha;
        l.alpha = (whole as u32 * part(1.0 - pouring * 2.0) / 32) as u8;
        self.draw_edge(l, &self.choice, self.places(), |k| self.all.get(k.wrapping_sub(1)), assets::TROPHY);
        l.alpha = whole;
        let (x, y, size, seen) = self.middle(&self.choice, self.places(), s);
        let Some(who) = self.chosen() else { return self.draw_start(l, (x, y, size), seen) };
        portrait(l, &who.person, (x, y, size));
        let quiet = (1.0 - pouring * 2.0).clamp(0.0, 1.0);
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
            Some(best) => portrait(l, &best.person, (x, y, size)),
            None => badge(l, (x * 16.0) as i32, (y * 16.0) as i32, size, assets::TROPHY, seen),
        }
        let rested = (self.still as f32 - QUIET_MS as f32) / (LINE_MS - QUIET_MS) as f32;
        words(l, "Heroes", about.as_str(), (seen, rested));
    }

    /// Where the picture in the middle is, how wide, and how much it shows. It
    /// follows the turn a little.
    fn middle(&self, c: &Carousel, of: usize, s: &Services) -> (f32, f32, f32, f32) {
        let here = angle(c.at.at / of as f32);
        let off = (c.at.at - c.points_at() as f32).clamp(-1.0, 1.0);
        let (sin, cos) = (trig::sin(here) as f32 / 16384.0, trig::cos(here) as f32 / 16384.0);
        let size = stage::pressed(PICTURE * (1.0 - off.abs() * 0.12) * self.pop.at, s.press);
        (MID as f32 - cos * off * 16.0, PICTURE_Y as f32 - sin * off * 8.0, size, 1.0 - off.abs() * 0.75)
    }

    /// Everyone is always in the same place, and those around the one in the
    /// middle have a face. Where there's nobody, it's `other`.
    fn draw_edge<'a>(&self, l: &mut List, c: &Carousel, of: usize, who: impl Fn(usize) -> Option<&'a Drinker>, other: &str) {
        const FACE: f32 = 0.12;
        let here = c.at.at;
        let place = |k: usize| {
            let d = away(k, here, of);
            let near = (1.15 - d.abs() / 2.9).clamp(0.0, 1.0);
            (at(angle(here / of as f32 + spread(d, of)), lerp(EDGE, NEARBY, near)), d.abs(), near)
        };
        for k in [0, of - 1] {
            let ((x, y), _, near) = place(k);
            if near < FACE && who(k).is_none() {
                l.disc(x, y, 9 * 16, BROWN, 32);
            }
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
            match who(k) {
                Some(d) => stage::face(l, &d.person, x as f32 / 16.0, y as f32 / 16.0, size, part(lerp(0.35, 1.0, near))),
                None => badge(l, x, y, size, other, 1.0),
            }
        }
    }

    fn draw_heroes(&self, l: &mut List, s: &Services) {
        let of = self.ranks();
        let now = self.rank.center(of);
        self.brew.draw(l);
        self.draw_edge(l, &self.rank, of, |k| self.hero(k), assets::PIN);
        let (x, y, size, seen) = self.middle(&self.rank, of, s);
        let Some(who) = self.hero(now) else {
            badge(l, (x * 16.0) as i32, (y * 16.0) as i32, size, assets::PIN, seen);
            return words(l, OFFICES[self.office.unwrap_or(0) as usize].name, "Change office", (seen, seen));
        };
        portrait(l, &who.person, (x, y, size));
        let (mut rank, mut about) = (Str::<8>::new(), Str::<48>::new());
        rank.number(now as u32 + 1);
        let (x, y) = (x as i32 + 42, y as i32 + 42);
        l.disc(x * 16, y * 16, 38 * 16, CREAM, part(seen));
        l.disc(x * 16, y * 16, 32 * 16, if now == 0 { AMBER } else { CREAM }, part(seen));
        stage::icon(l, x, y, TEXT_22, rank.as_str(), BROWN, part(seen));
        let balance = who.tally.map_or(0, |t| t.balance);
        about.push(if balance > 0 { "+" } else { "" });
        about.signed(balance as i32);
        words(l, who.person.name.as_str(), "", (seen, 0.0));
        stage::line(l, LINE_Y + 1, TEXT_22, about.as_str(), AMBER, part(seen));
    }
}

/// On a saucer.
fn portrait(l: &mut List, who: &Person, (x, y, size): (f32, f32, f32)) {
    l.disc((x * 16.0) as i32, (y * 16.0) as i32, ((size + 7.0) * 16.0) as i32, CREAM, 32);
    stage::face(l, who, x, y, size, 32);
}

/// Where there's nobody.
fn badge(l: &mut List, x: i32, y: i32, size: f32, icon: &str, seen: f32) {
    l.disc(x, y, (size * 16.0) as i32, AMBER, part(seen));
    if size > 24.0 {
        stage::icon(l, x >> 4, y >> 4, if size > 60.0 { ICONS_38 } else { ICONS_18 }, icon, BROWN, part(seen));
    }
}
