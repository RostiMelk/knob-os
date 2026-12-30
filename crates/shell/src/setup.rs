//! Getting online, and what comes after that the first time: where to play, and
//! the few gestures there are.
//!
//! Choosing a network is done here, with the ring. Only for a password that
//! the knob doesn't know yet does it take a phone, which joins a network of the
//! knob's own to type it. The host does the actual work and says how far it is.

use gfx::trig::{cos, sin};
use gfx::{Arc, Code, List, Rect, Swarm, W};

use crate::anim::{Spring, lerp};
use crate::services::{Action, Haptic, Services};
use crate::stage::{self, End, Row, Rows};
use crate::text::{Str, fit};
use crate::{HOLD_MS, Input, SWIPE, WHITE, assets};

/// How far the host is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    /// The knob knows no network at all.
    New,
    /// A phone joined; it has the page now.
    Phone,
    Joining,
    /// The network didn't take it.
    Refused,
}

/// What it takes to get on a network.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    /// It's the one the knob is on.
    Here,
    /// The knob knows its password.
    Saved,
    Open,
    Locked,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Network<'a> {
    pub name: &'a str,
    /// 1..=3.
    pub bars: u8,
    pub access: Access,
}

pub const MAX_NETWORKS: usize = 12;

/// The knob's own network, for a phone to join.
#[derive(Clone, Copy)]
pub struct Own<'a> {
    /// Says the other two to a phone's camera.
    pub code: &'static Code,
    pub name: &'a str,
    pub key: &'a str,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Gesture {
    Turn,
    Up,
    Down,
    Hold,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Choose,
    /// The phone's network is coming up.
    Starting,
    Scan,
    /// The same without a camera.
    ByHand,
    Told(Progress),
    Online,
    /// For speakers.
    Looking,
    Speakers,
    Try(Gesture),
}

const ONLINE_MS: u32 = 1400;
const LOOK_MS: u32 = 12_000;
/// One round of a gesture's example.
const ROUND_MS: u32 = 2000;
/// The code: how far apart its dots are, how far down its middle is, and how
/// much white is around it. Phones look for four dots of that, and make do
/// with three.
const CODE_Y: i32 = 158;
const BALL_R: f32 = 64.0;

const SKIP: stage::Button = stage::Button { x: W / 2, y: 303, w: 92 };
/// Under the code.
const LEAVE: stage::Button = stage::Button { x: W / 2 - 51, y: 286, w: 92 };
const OTHER_WAY: stage::Button = stage::Button { x: W / 2 + 51, y: 286, w: 92 };

pub struct Setup {
    page: Option<Page>,
    since: u32,
    seen: Spring,
    /// Whether there's a ball or a code.
    ball: Spring,
    card: Spring,
    /// The knob has never been online, so the rest comes too.
    first: bool,
    all: [(Str<33>, u8, Access); MAX_NETWORKS],
    count: usize,
    /// The network they chose. Empty if it's one with a hidden name.
    chosen: Str<33>,
    /// A phone is typing its password.
    by_phone: bool,
    code: Option<&'static Code>,
    name: Str<33>,
    key: Str<16>,
    rows: Rows,
    down: Option<(i32, i32, u32)>,
    at: (i32, i32),
    now: u32,
}

impl Setup {
    pub const fn new() -> Setup {
        Setup {
            page: None,
            since: 0,
            seen: Spring::new(0.0, 16.0),
            ball: Spring::new(0.0, 16.0),
            card: Spring::new(0.0, 16.0),
            first: false,
            all: [(Str::new(), 0, Access::Locked); MAX_NETWORKS],
            count: 0,
            chosen: Str::new(),
            by_phone: false,
            code: None,
            name: Str::new(),
            key: Str::new(),
            rows: Rows::new(122, 3),
            down: None,
            at: (0, 0),
            now: 0,
        }
    }

    pub fn is_on(&self) -> bool {
        self.page.is_some()
    }

    /// Shows the networks. The host is asked for them, unless it was the one to
    /// start this.
    pub fn choose(&mut self, first: bool, s: &mut Services) {
        self.first = first;
        self.count = 0;
        self.look(s);
    }

    fn look(&mut self, s: &mut Services) {
        s.act(Action::Look(true));
        self.by_phone = false;
        self.rows.jump(0);
        self.go(Page::Choose);
    }

    pub fn networks(&mut self, all: &[Network]) {
        self.count = all.len().min(MAX_NETWORKS);
        for (at, n) in self.all.iter_mut().zip(all) {
            *at = (Str::from(n.name), n.bars, n.access);
        }
    }

    pub fn welcome(&mut self, own: Own) {
        self.code = Some(own.code);
        self.name = Str::from(own.name);
        self.key = Str::from(own.key);
        // They may have changed their mind meanwhile.
        if self.page == Some(Page::Starting) {
            self.by_phone = true;
            self.go(Page::Scan);
        }
    }

    pub fn progress(&mut self, p: Progress) {
        let waits = matches!(self.page, Some(Page::Starting | Page::Scan | Page::ByHand | Page::Told(_)));
        if p == Progress::New {
            self.first = true;
            self.count = 0;
            self.by_phone = false;
            self.go(Page::Choose);
        } else if waits && self.page != Some(Page::Told(p)) {
            self.go(Page::Told(p));
        }
    }

    pub fn online(&mut self) {
        if self.page == Some(Page::Told(Progress::Joining)) {
            self.go(Page::Online);
        }
    }

    /// The host gave up on it.
    pub fn end(&mut self) {
        self.page = None;
        self.ball.jump(0.0);
        self.card.jump(0.0);
    }

    fn go(&mut self, page: Page) {
        self.page = Some(page);
        self.since = self.now;
        self.seen.jump(0.0);
        self.seen.to = 1.0;
        self.ball.to = (page == Page::Starting) as u8 as f32;
        self.card.to = (page == Page::Scan) as u8 as f32;
    }

    /// The first gesture from here on that this knob has a use for.
    fn practice(&mut self, from: Gesture, s: &Services) {
        let next = match from {
            Gesture::Down if s.modules.find("timer").is_none() => return self.practice(Gesture::Hold, s),
            Gesture::Hold if s.modules.find("assistant").is_none() => return self.end(),
            g => g,
        };
        self.go(Page::Try(next));
    }

    fn did(&mut self, gesture: Gesture, s: &mut Services) {
        if self.page != Some(Page::Try(gesture)) {
            return;
        }
        s.act(Action::Haptic(Haptic::Bump));
        match gesture {
            Gesture::Turn => self.practice(Gesture::Up, s),
            Gesture::Up => self.practice(Gesture::Down, s),
            Gesture::Down => self.practice(Gesture::Hold, s),
            Gesture::Hold => self.end(),
        }
    }

    pub fn input(&mut self, i: Input, s: &mut Services) {
        match i {
            Input::Turn(by) => {
                match self.page {
                    Some(Page::Speakers) => self.rows.turn(by, s.playback.room_count, s),
                    Some(Page::Choose) if self.count > 0 => self.rows.turn(by, self.count + 1, s),
                    _ => {}
                }
                self.did(Gesture::Turn, s);
            }
            Input::Down { x, y } => {
                self.down = Some((x, y, self.now));
                self.at = (x, y);
            }
            Input::Move { x, y } => self.at = (x, y),
            Input::Up => {
                let Some((x, y, _)) = self.down.take() else { return };
                let (dx, dy) = (self.at.0 - x, self.at.1 - y);
                let scrolls = match self.page {
                    Some(Page::Speakers) => s.playback.room_count,
                    Some(Page::Choose) => self.count + 1,
                    _ => 0,
                };
                if dx.abs().max(dy.abs()) < SWIPE {
                    self.tap(x, y, s);
                } else if dx > dy.abs() {
                    self.back(s);
                } else if scrolls > 0 && dy.abs() > dx.abs() {
                    self.rows.turn(-dy.signum() * 3, scrolls, s);
                } else if dy.abs() > dx.abs() {
                    self.did(if dy < 0 { Gesture::Up } else { Gesture::Down }, s);
                }
            }
        }
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let Some(page) = self.page else { return };
        match page {
            Page::Speakers => {
                let Some(room) = self.rows.tap(y, s.playback.room_count) else { return };
                s.act(Action::Room(room as u8));
                self.practice(Gesture::Turn, s);
            }
            Page::Try(_) if SKIP.holds(x, y) => self.end(),
            Page::Choose if !self.first && stage::BACK.holds(x, y) => self.back(s),
            Page::Choose => {
                if self.count == 0 {
                    return;
                }
                let Some(i) = self.rows.tap(y, self.count + 1) else { return };
                let (name, access) =
                    if i < self.count { (self.all[i].0, self.all[i].2) } else { (Str::new(), Access::Locked) };
                if access == Access::Here {
                    return self.back(s);
                }
                self.chosen = name;
                s.act(Action::Join(i as u8));
                self.go(if access == Access::Locked { Page::Starting } else { Page::Told(Progress::Joining) });
            }
            Page::Scan | Page::ByHand if LEAVE.holds(x, y) => self.back(s),
            Page::Scan if OTHER_WAY.holds(x, y) => self.go(Page::ByHand),
            Page::ByHand if OTHER_WAY.holds(x, y) => self.go(Page::Scan),
            Page::Told(Progress::Phone | Progress::Refused) if stage::BACK.holds(x, y) => self.back(s),
            _ => return,
        }
        s.act(Action::Haptic(Haptic::Click));
    }

    /// One step back, if there is one.
    fn back(&mut self, s: &mut Services) {
        match self.page {
            Some(Page::Choose) if !self.first => {
                s.act(Action::Look(false));
                self.end();
            }
            Some(Page::Scan | Page::ByHand | Page::Told(Progress::Phone | Progress::Refused)) => self.look(s),
            _ => {}
        }
    }

    pub fn tick(&mut self, dt: u32, now: u32, s: &mut Services) -> bool {
        self.now = now;
        let Some(page) = self.page else { return false };
        let since = now.wrapping_sub(self.since);
        match page {
            Page::Online if since > ONLINE_MS => {
                if self.first { self.go(Page::Looking) } else { self.end() }
            }
            // The host should have managed by now.
            Page::Starting if since > LOOK_MS => self.look(s),
            Page::Looking => match s.playback.room_count {
                0 if since < LOOK_MS => {}
                0 => self.practice(Gesture::Turn, s),
                1 => {
                    s.act(Action::Room(0));
                    self.practice(Gesture::Turn, s);
                }
                _ => self.go(Page::Speakers),
            },
            Page::Try(Gesture::Hold) if self.down.is_some_and(|(_, _, t)| now.wrapping_sub(t) > HOLD_MS) => {
                self.did(Gesture::Hold, s);
            }
            _ => {}
        }
        let moves = self.waits() || matches!(self.page, Some(Page::Starting | Page::Try(_)));
        self.ball.step(dt) | self.card.step(dt) | self.seen.step(dt) | self.rows.tick(dt) | (moves && !s.system.calm) | matches!(self.page, Some(Page::Online))
    }

    /// Nothing to do but wait.
    fn waits(&self) -> bool {
        match self.page {
            Some(Page::Choose) => self.count == 0,
            Some(page) => matches!(page, Page::Told(Progress::Joining) | Page::Looking),
            None => false,
        }
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        let Some(page) = self.page else { return };
        self.draw_ball(l, s);
        self.draw_card(l);
        l.alpha = (self.seen.at.clamp(0.0, 1.0) * 32.0) as u8;
        if self.waits() {
            self.draw_wait(l, s);
        }
        let chosen = if self.chosen.is_empty() { "your network" } else { self.chosen.as_str() };
        match page {
            Page::Choose if self.count == 0 => {
                about(l, assets::WIFI, "Wi-Fi", ["Looking for networks", ""]);
                if !self.first {
                    stage::back(l);
                }
            }
            Page::Choose => {
                let (title, hint) =
                    if self.first { ("Hello", "Which Wi-Fi is yours?") } else { ("Wi-Fi", "Choose a network") };
                stage::heading(l, title, hint);
                self.rows.draw(l, self.count + 1, |i| self.row(i));
                if !self.first {
                    stage::back(l);
                }
            }
            Page::Starting => {
                stage::line(l, 50, assets::TEXT_16, fit(&assets::TEXT_16, chosen, 200).as_str(), WHITE, 32);
                stage::line(l, 270, assets::TEXT_16, "One moment", WHITE, stage::QUIET);
            }
            Page::Scan => {
                stage::line(l, 50, assets::TEXT_16, "Scan to enter password", WHITE, 32);
                LEAVE.draw(l, assets::BACK, "Back", None);
                OTHER_WAY.draw(l, "", "By hand", None);
            }
            Page::ByHand => {
                stage::line(l, 74, assets::TEXT_16, "Join on your phone", WHITE, stage::QUIET);
                stage::line(l, 104, assets::TITLE_28, self.name.as_str(), WHITE, 32);
                stage::line(l, 162, assets::TEXT_16, "Password", WHITE, stage::QUIET);
                stage::line(l, 192, assets::TITLE_28, self.key.as_str(), WHITE, 32);
                LEAVE.draw(l, assets::BACK, "Back", None);
                OTHER_WAY.draw(l, "", "Code", None);
            }
            Page::Told(Progress::Phone) => {
                let mut open = Str::<48>::from("No page? Open ");
                open.push(ADDRESS);
                about(l, assets::WIFI, "Now on your phone", ["Type the password there", open.as_str()]);
                stage::back(l);
            }
            Page::Told(Progress::Refused) => {
                let lines = if self.by_phone {
                    ["Is the password right?", "Try again on your phone"]
                } else {
                    ["It may be too far away,", "or have a new password"]
                };
                about(l, assets::CROSS, "Couldn\u{2019}t join", lines);
                stage::back(l);
            }
            Page::Told(_) => about(l, assets::WIFI, fit(&assets::TITLE_28, chosen, 260).as_str(), ["Joining", ""]),
            Page::Online => {
                let name = s.system.wifi.as_str();
                about(l, assets::CHECK, fit(&assets::TITLE_28, name, 260).as_str(), ["Your knob is online", ""]);
            }
            Page::Looking => about(l, assets::SPEAKER, "Speakers", ["Looking around", ""]),
            Page::Speakers => {
                stage::heading(l, "Where to play?", "You can add more later");
                self.rows.draw(l, s.playback.room_count, |i| Row {
                    icon: assets::SPEAKER,
                    name: s.playback.rooms[i].as_str(),
                    end: End::Value(Str::new()),
                });
            }
            Page::Try(gesture) => self.draw_try(l, gesture, s),
        }
        l.alpha = 32;
    }

    fn row(&self, i: usize) -> Row<'_> {
        if i >= self.count {
            return Row { icon: assets::WIFI, name: "Other", end: End::Value(Str::from("Hidden")) };
        }
        let (name, bars, access) = &self.all[i];
        let end = match access {
            Access::Here => End::Chosen(true),
            Access::Saved => End::Value(Str::from("Saved")),
            Access::Open => End::Value(Str::from("Open")),
            Access::Locked => End::Value(Str::new()),
        };
        let icon = [assets::WIFI_WEAK, assets::WIFI_FAIR, assets::WIFI][bars.clamp(&1, &3).wrapping_sub(1) as usize];
        Row { icon, name: name.as_str(), end }
    }

    /// Until there's a code.
    fn draw_ball(&self, l: &mut List, s: &Services) {
        let seen = self.ball.at.clamp(0.0, 1.0);
        let t = if s.system.calm { 0 } else { self.now };
        // It gathers where the code will be.
        let r = (BALL_R * (0.85 + 0.15 * seen)) as i32;
        l.swarm(Swarm { x: W / 2, y: CODE_Y, r, t }, WHITE, (seen * 32.0) as u32);
    }

    fn draw_card(&self, l: &mut List) {
        let seen = self.card.at.clamp(0.0, 1.0);
        let Some(code) = self.code.filter(|_| seen > 0.0) else { return };
        let side = code.side as i32 * stage::PITCH;
        // The ball turns solid, and that into a card.
        let half = lerp(BALL_R, (side / 2 + stage::MARGIN) as f32, seen);
        let round = lerp(half, 20.0, seen);
        let half = half as i32;
        l.round(Rect::sized(W / 2 - half, CODE_Y - half, half * 2, half * 2), round as i32, WHITE, (seen * 96.0) as u32);
        let alpha = ((seen - 0.7).max(0.0) * 107.0) as u32;
        stage::code_dots(l, code, CODE_Y, alpha);
    }

    /// Something going round the edge.
    fn draw_wait(&self, l: &mut List, s: &Services) {
        if !s.system.calm {
            let start = self.now.wrapping_sub(self.since).wrapping_mul(52) as u16;
            l.arc(Arc { outer: 172 * 16, inner: 167 * 16, start, sweep: 9000, aside: (0, 0) }, WHITE, stage::SOFT);
        }
    }

    fn draw_try(&self, l: &mut List, gesture: Gesture, s: &Services) {
        let (title, about) = match gesture {
            Gesture::Turn => ("Turn the ring", "to move through everything"),
            Gesture::Up => ("Swipe up", "for all your apps"),
            Gesture::Down => ("Swipe down", "to set a timer"),
            Gesture::Hold => ("Press and hold", "to ask the assistant"),
        };
        stage::line(l, 232, assets::TITLE_28, title, WHITE, 32);
        stage::line(l, 261, assets::TEXT_16, about, WHITE, stage::QUIET);
        SKIP.draw(l, "", "Skip", None);

        // A fingertip shows how, over and over.
        let t = match s.system.calm {
            true => 0.5,
            false => (self.now.wrapping_sub(self.since) % ROUND_MS) as f32 / ROUND_MS as f32,
        };
        let there = ease(((t - 0.2) / 0.45).clamp(0.0, 1.0));
        let shown = (t / 0.15).min((1.0 - t) / 0.2).clamp(0.0, 1.0);
        let (mut x, mut y, mut size) = (W / 2, 124, 40.0);
        match gesture {
            Gesture::Turn => {
                const FROM: f32 = 55_000.0;
                const FAR: f32 = 21_000.0;
                let turn = (FROM + there * FAR) as u32 as u16;
                x += sin(turn) * 152 >> 14;
                y = W / 2 - (cos(turn) * 152 >> 14);
                // The way it has come.
                let way = Arc { outer: 155 * 16, inner: 149 * 16, start: FROM as u16, sweep: (there * FAR) as u32, aside: (0, 0) };
                l.arc(way, WHITE, (shown * 9.0) as u32);
            }
            Gesture::Up => y = 184 - (there * 110.0) as i32,
            Gesture::Down => y = 74 + (there * 110.0) as i32,
            Gesture::Hold => size -= there * 10.0,
        }
        let r = size as i32 / 2;
        l.round(Rect::sized(x - r, y - r, r * 2, r * 2), r, WHITE, (shown * 32.0) as u32);
        if gesture == Gesture::Hold {
            // Until it has been long enough.
            let sweep = (there * 65535.0) as u32;
            if sweep > 0 {
                let at = (0, y - W / 2);
                l.arc(Arc { outer: 34 * 16, inner: 31 * 16, start: 0, sweep, aside: at }, WHITE, (shown * 32.0) as u32);
            }
        }
    }
}

/// The knob, on its own network.
pub const ADDRESS: &str = "192.168.4.1";

fn about(l: &mut List, icon: &str, title: &str, lines: [&str; 2]) {
    stage::icon(l, W / 2, 112, assets::ICONS_38, icon, WHITE, 32);
    stage::note(l, 164, title, lines);
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
