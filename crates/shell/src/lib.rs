#![no_std]
//! Everything the knob does that isn't hardware or network.
//!
//! The shell never does I/O. Input and news go in as `Input` and `Event`,
//! requests come out as `Action`, and each frame it describes the screen as a
//! `gfx::List`. So the same code runs on the chip, in the simulator and in a
//! browser, and a test can replay anything.
//!
//! One app is on screen at a time. What has to outlive its screen (playback, a
//! running timer) lives in `Services`, which every app shares. Apps are the
//! folders in `apps/`.
//!
//! How it moves: turning the knob happens hundreds of times a day, so what it
//! changes is there at once and only positions glide. Whatever a finger drags
//! follows it exactly and leaves at its speed. Things leave faster than they
//! arrive, and two screens are never drawn on top of each other.

pub mod alarms;
pub mod anim;
pub mod app;
pub mod assets;
mod color;
mod drawer;
mod host;
mod faces;
mod idle;
pub mod knob;
mod launcher;
pub mod services;
mod setup;
mod sheet;
pub mod sounds;
mod stage;
pub mod stations;
mod text;
mod timer;
mod touch;

pub use gfx;
use gfx::mix;
use gfx::{List, Rect, W, Zoom, rgb};

use anim::{Spring, Step, fade};
pub use app::{Lineup, MODULES, Module, Modules, lineup};
use app::{Apps, Role, Stays};
pub use assets::{THUMB, TILE};
use drawer::Drawer;
pub use host::*;
use services::{Place, Rings, Services};
pub use setup::ADDRESS;
use sheet::Page;
use stage::Dial;
pub use sounds::Sound;
pub use stations::Station;
pub use text::Str;
use touch::Touch;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// Detents, clockwise positive.
    Turn(i32),
    Down { x: i32, y: i32 },
    Move { x: i32, y: i32 },
    Up,
}

/// What takes the next turn and tap. The page has them in this order too, in
/// `web/src/emulator.ts`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    App,
    Launcher,
    Speakers,
    Songs,
    Timer,
    Setup,
    /// Nothing plays: the clock, the weather or a timer that runs.
    Idle,
}

impl View {
    pub const ALL: [View; 7] =
        [View::App, View::Launcher, View::Speakers, View::Songs, View::Timer, View::Setup, View::Idle];
}

/// Left alone this long after starting, it shows once that the app can be
/// pulled up.
const HINT_MS: u32 = 1500;
/// How long after the last touch or turn the bar at the bottom stays.
const BAR_MS: u32 = 2500;
/// The clock leaves at least this long for something that was paused, which they
/// may be coming back to.
const PAUSED_MS: u32 = 60_000;
/// And while they're busy with their phone because of what the knob shows.
const PATIENT_MS: u32 = 180_000;
/// When music starts elsewhere, they may just be doing something else here.
const START_MS: u32 = 5000;
/// How bright the screen is with nobody there, in percent, and at most how much
/// of what it is otherwise.
const DIM: f32 = 10.0;
const DIM_SHARE: f32 = 0.5;
/// How long after stopping the alarm a tap still belongs to that.
const DEAF_MS: u32 = 500;
/// A flick this fast counts however short it is, in px per second.
const FLICK: f32 = 300.0;

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// Hasn't moved enough to tell.
    Undecided,
    /// Pulling a sheet down.
    Sheet,
    /// Pulling the timer down, or back up.
    Timer,
    /// The app follows it sideways.
    App,
    /// The launcher does.
    Launcher,
    /// Nobody follows it; it may still be a swipe.
    Loose,
    /// Pulling the app up into the launcher, or back down.
    Home,
    /// Held long enough for the assistant.
    Held,
    /// Has an app picked up in the launcher.
    Carry,
}

/// A finger and what it has hold of.
#[derive(Clone, Copy)]
struct Hand {
    touch: Touch,
    grip: Grip,
    /// Where what it moves is counted from.
    from: (i32, i32),
    /// It's a second tap at the alarm, not one for the app.
    late: bool,
    /// Turned while holding: letting go opens the app in the middle.
    turned: bool,
}

pub struct Shell {
    pub services: Services,
    apps: Apps,
    front: Module,
    /// Where the assistant goes back to.
    before: Option<Module>,
    /// Fades the app in when it opens some other way than the launcher.
    rise: Spring,
    press: Spring,
    dial: Dial,
    /// Behind everything: the color it's turning into, the one it was, and how
    /// far it's come.
    backdrop: (u16, u16, Spring),
    /// Whether the bar at the bottom shows, and when someone last did something.
    bar: Spring,
    used_at: u32,
    /// Someone has been shown that apps can be pulled up, or knew.
    hinted: bool,
    /// Someone has used it since it was switched on.
    met: bool,
    /// Music has started that its app hasn't shown yet.
    called: bool,
    launcher: launcher::Launcher,
    sheet: sheet::Sheet,
    timer: timer::TimerSheet,
    setup: setup::Setup,
    idle: idle::Idle,
    /// Someone asked for that, so what plays doesn't take it away.
    wanted: bool,
    /// They were in all apps before that.
    home: bool,
    light: Spring,
    /// What rings, over everything.
    alarm: Drawer,
    /// What rang last.
    rang: Rings,
    stopped_at: Option<u32>,
    hand: Option<Hand>,
    /// Set before `tick`: frosted glass can be shown without a delay. Sheets
    /// wait for it, which takes a few frames if it wasn't already prepared.
    pub glass: bool,
    now: u32,
}

impl Shell {
    pub const fn new(modules: Modules) -> Shell {
        Shell {
            services: Services::new(modules),
            apps: Apps::new(),
            front: modules.first(),
            before: None,
            rise: Spring::new(1.0, 36.0),
            press: Spring::new(0.0, 50.0),
            dial: Dial::new(),
            backdrop: (stage::PLAIN, stage::PLAIN, Spring::new(1.0, 16.0)),
            bar: Spring::new(1.0, 14.0),
            used_at: 0,
            hinted: false,
            met: false,
            called: false,
            launcher: launcher::Launcher::new(),
            sheet: sheet::Sheet::new(),
            timer: timer::TimerSheet::new(),
            setup: setup::Setup::new(),
            idle: idle::Idle::new(),
            wanted: false,
            home: false,
            light: Spring::new(Preferences::DEFAULT.light as f32, 5.0),
            alarm: Drawer::from_bottom(),
            rang: Rings::Timer,
            stopped_at: None,
            hand: None,
            glass: true,
            now: 0,
        }
    }

    pub fn front(&self) -> Module {
        self.front
    }

    pub fn view(&self) -> View {
        if self.setup.is_on() {
            View::Setup
        } else if self.launcher.is_open() {
            View::Launcher
        } else if let Some(page) = self.sheet.page() {
            match page {
                Page::Speakers => View::Speakers,
                Page::Songs => View::Songs,
            }
        } else if self.timer.drawer.is_open() {
            View::Timer
        } else if self.idle.is_on() {
            View::Idle
        } else {
            View::App
        }
    }

    pub fn set_modules(&mut self, modules: Modules) {
        self.services.modules = modules;
        self.timer.close();
        if !modules.has(self.front) {
            let first = self.services.apps().next().unwrap_or(modules.first());
            self.go(first, false);
        }
    }

    pub fn open(&mut self, to: Module) {
        self.met = true;
        self.used_at = self.now;
        self.go(to, true);
    }

    /// `asked` is whether someone chose this app.
    fn go(&mut self, to: Module, asked: bool) {
        self.home = false;
        // Out of its icon, if that's where it was chosen.
        if self.launcher.is_gone() {
            self.idle.wake();
        } else {
            self.idle.vanish();
        }
        let from_icon = self.launcher.is_open() && self.launcher.selected(&self.services) == to;
        if from_icon {
            self.launcher.close();
        } else {
            self.launcher.vanish();
        }
        self.sheet.drawer.close();
        self.timer.close();
        if asked && to == self.front && from_icon {
            self.apps.get(to).enter(true, &mut self.services);
        } else if self.swap(to, asked) && !from_icon {
            self.rise.jump(0.0);
            self.rise.to = 1.0;
        }
    }

    /// Back to where they were. All apps start at the one they used last.
    fn wake(&mut self) {
        if core::mem::take(&mut self.home) {
            self.launcher.land(self.front, &self.services);
        }
        self.idle.wake();
    }

    /// Says whether that changed anything.
    fn swap(&mut self, to: Module, asked: bool) -> bool {
        if to == self.front || !self.services.modules.shown().has(to) {
            return false;
        }
        self.apps.get(self.front).leave(&mut self.services);
        self.before = asked.then_some(self.front);
        self.front = to;
        self.apps.get(to).enter(asked, &mut self.services);
        if asked && to.manifest().shows.is_some() {
            self.services.prefer(Preferences { app: Some(to), ..self.services.preferences });
        }
        true
    }

    pub fn event(&mut self, e: Event) {
        let playing = |s: &Services| s.playback.shows().then(|| s.music_app()).flatten();
        let before = playing(&self.services);
        if matches!(e, Event::Trial(_)) {
            // They're at their phone, and look here to see it.
            if self.view() != View::App || self.front != Module::Settings {
                self.open(Module::Settings);
            }
            self.used_at = self.now;
        }
        self.services.event(e);
        self.apps.event(&e, &mut self.services);
        let now = playing(&self.services);
        self.called = now.is_some() && (self.called || now != before);
        if now.is_some() {
            self.services.prefer(Preferences { app: now, ..self.services.preferences });
        }
        let was_on = self.setup.is_on();
        match e {
            Event::Networks(all) => self.setup.networks(all),
            Event::Welcome(own) => self.setup.welcome(own),
            Event::Setup(progress) => self.setup.progress(progress),
            Event::Wifi { bars: 1.., .. } => self.setup.online(),
            Event::Preferences(Preferences { app: Some(app), .. }) if !self.met => self.go(app, false),
            _ => {}
        }
        if self.setup.is_on() && !was_on {
            self.clear_away();
        }
    }

    /// How bright the screen should be, in percent.
    pub fn light(&self) -> u8 {
        (self.light.at + 0.5) as u8
    }

    fn clear_away(&mut self) {
        self.idle.vanish();
        self.launcher.vanish();
        self.sheet.drawer.close();
        self.timer.close();
        self.hand = None;
        self.press.to = 0.0;
    }

    pub fn input(&mut self, i: Input) {
        self.used_at = self.now;
        self.met = true;
        // Another tap at the alarm, probably.
        let late = self.stopped_at.is_some_and(|t| self.now.wrapping_sub(t) < DEAF_MS);
        if self.setup.is_on() && !self.services.ring.is_some() {
            if late && matches!(i, Input::Down { .. }) {
                return;
            }
            self.setup.input(i, &mut self.services);
            self.set_up();
            return;
        }
        match i {
            Input::Turn(by) => self.turn(by),
            Input::Down { x, y } => {
                self.hand = Some(Hand {
                    touch: Touch::new(x, y, self.now),
                    grip: Grip::Undecided,
                    from: (x, y),
                    late,
                    turned: false,
                });
                self.press.to = 1.0;
            }
            Input::Move { x, y } => self.moved(x, y),
            Input::Up => self.up(),
        }
        self.travel();
    }

    /// To where an app wants to go. Says whether it did.
    fn travel(&mut self) -> bool {
        let Some(place) = self.services.go.take() else { return false };
        match place {
            Place::Back => {
                if let Some(back) = self.before.filter(|app| self.services.modules.has(*app)) {
                    self.open(back);
                }
            }
            Place::Networks => {
                self.clear_away();
                self.setup.choose(&mut self.services);
            }
            Place::Speakers => self.sheet.open(Page::Speakers, &mut self.services),
            Place::Songs => self.sheet.open(Page::Songs, &mut self.services),
        }
        true
    }

    /// Shows the app, if that was the last of it.
    fn set_up(&mut self) {
        if !self.setup.is_on() {
            self.hinted = true;
            self.rise.jump(0.0);
            self.rise.to = 1.0;
        }
    }

    fn timer(&self) -> Option<Module> {
        self.services.modules.acting_as(Role::Timer)
    }

    /// If it can be pulled down now. The assistant is left the way it was opened.
    fn timer_app(&self) -> Option<Module> {
        self.timer().filter(|_| self.front.manifest().role.is_none())
    }

    fn plays(&mut self) -> bool {
        self.apps.get(self.front).plays(&self.services)
    }

    fn turn(&mut self, by: i32) {
        if self.services.ring.is_some() {
            return;
        }
        if self.launcher.is_open() {
            if let Some(hand) = &mut self.hand {
                hand.turned = true;
            }
            self.launcher.turn(by, &mut self.services);
        } else if self.sheet.page().is_some() {
            self.sheet.turn(by, &mut self.services);
        } else if self.timer.drawer.is_open() && let Some(timer) = self.timer_app() {
            self.apps.get(timer).turn(by, &mut self.services);
        } else if self.idle.is_on() {
            if self.idle.turn(by, self.now) {
                self.wake();
            }
        } else if !self.apps.get(self.front).turn(by, &mut self.services) && self.plays() {
            self.dial.turn(by, &mut self.services);
        }
    }

    fn moved(&mut self, x: i32, y: i32) {
        let can_time = self.timer_app().is_some();
        let Some(hand) = &mut self.hand else { return };
        hand.touch.moved(x, y, self.now);
        let (dx, dy) = (x - hand.from.0, y - hand.from.1);
        if hand.grip == Grip::Undecided && !hand.touch.still {
            let sideways = dx.abs() > dy.abs();
            hand.grip = if self.services.ring.is_some() {
                Grip::Loose
            } else if self.launcher.carries() {
                Grip::Carry
            } else if self.sheet.page().is_some() {
                if sideways { Grip::Loose } else { Grip::Sheet }
            } else if self.timer.drawer.is_open() || !sideways && dy > 0 && self.launcher.is_gone() && can_time {
                if sideways { Grip::Loose } else { Grip::Timer }
            } else if !sideways && (dy < 0 || !self.launcher.is_gone()) {
                Grip::Home
            } else if self.launcher.is_open() {
                Grip::Launcher
            } else if self.idle.is_on() {
                self.idle.swipe(dx.signum(), &self.services);
                Grip::Loose
            } else if sideways && self.apps.get(self.front).drag(dx, &mut self.services) {
                Grip::App
            } else {
                Grip::Loose
            };
            match hand.grip {
                Grip::Sheet => self.sheet.grab(&self.services),
                Grip::Timer => self.timer.grab(),
                Grip::Home => {
                    self.launcher.grab(self.front, &self.services);
                    self.hinted = true;
                }
                _ => {}
            }
            if !matches!(hand.grip, Grip::Loose) {
                // Follow from here, or it would start with a hop.
                hand.from = (x, y);
            }
            self.press.to = 0.0;
            return;
        }
        match hand.grip {
            Grip::Sheet => self.sheet.pull(dy, &self.services),
            Grip::Timer => self.timer.drawer.pull(dy),
            Grip::Launcher => self.launcher.drag(dx),
            Grip::Carry => self.launcher.carry(dx, &mut self.services),
            Grip::App => {
                self.apps.get(self.front).drag(dx, &mut self.services);
            }
            Grip::Home => self.launcher.pull(dx, dy),
            _ => {}
        }
    }

    fn up(&mut self) {
        let Some(Hand { touch, grip, late, turned, .. }) = self.hand.take() else { return };
        self.press.to = 0.0;
        let (x, y) = touch.at;
        match grip {
            Grip::Home if turned => self.open(self.launcher.selected(&self.services)),
            Grip::Undecided if self.services.ring.is_some() => {
                self.stopped_at = Some(self.now);
                if stage::on_button(x, y, &stage::ANSWERS) == Some(stage::LEFT) {
                    self.services.snooze();
                } else {
                    self.services.hush();
                }
            }
            Grip::Undecided if late => {}
            Grip::Undecided => self.tap(x, y),
            Grip::Loose if self.services.ring.is_some() || self.idle.is_on() => {}
            Grip::Loose => {
                if let Some(swipe) = touch.swipe(self.now) {
                    self.apps.get(self.front).swipe(swipe, &mut self.services);
                }
            }
            Grip::Held => {}
            // Only just picked up, it waits for a turn or a finger.
            Grip::Carry if touch.still && !turned => self.launcher.leave(),
            _ => {
                let (vx, vy) = touch.speed(self.now);
                self.let_go(grip, vx, vy);
            }
        }
    }

    fn let_go(&mut self, grip: Grip, vx: f32, vy: f32) {
        match grip {
            Grip::Sheet => self.sheet.drop(vy, &self.services),
            Grip::Timer => self.timer.drawer.drop(vy),
            Grip::Home => {
                let was_open = self.launcher.grabbed_open();
                if self.launcher.let_go(vy, self.services.clock.is_some()) {
                    self.idle.show(&self.services);
                    (self.wanted, self.home, self.called) = (true, true, false);
                    self.services.act(Haptic::Bump);
                } else if self.launcher.is_open() && !was_open {
                    self.apps.get(self.front).leave(&mut self.services);
                    self.services.act(Haptic::Bump);
                }
            }
            Grip::App => self.apps.get(self.front).drop(vx, &mut self.services),
            Grip::Launcher => self.launcher.drop(vx, &self.services),
            Grip::Carry => self.launcher.put_down(),
            _ => {}
        }
    }

    fn tap(&mut self, x: i32, y: i32) {
        let bar = self.apps.get(self.front).bar_at(&self.services);
        if self.launcher.carries() {
            self.launcher.put_down();
        } else if self.launcher.is_open() {
            if let Some(app) = self.launcher.tap(x, y, &mut self.services) {
                self.open(app);
            }
        } else if self.sheet.page().is_some() {
            self.sheet.tap(x, y, &mut self.services);
        } else if self.timer.drawer.is_open() && let Some(timer) = self.timer_app() {
            let before = self.services.timer.left;
            self.apps.get(timer).tap(x, y, &mut self.services);
            self.timer.tapped(before, &self.services);
        } else if self.idle.is_on() {
            self.wake();
        } else if self.plays() && self.services.has_rooms() && stage::on_pill(x, y) {
            self.sheet.open(Page::Speakers, &mut self.services);
        } else if stage::on_bar(x, y, bar) {
            self.launcher.hop(self.front, &self.services);
        } else {
            self.apps.get(self.front).tap(x, y, &mut self.services);
        }
        self.services.act(Haptic::Click);
    }

    /// Moves time on to `now` ms. Says whether anything is still moving; if
    /// not, the caller can sleep until the next input, event or second.
    pub fn tick(&mut self, now: u32) -> bool {
        let by = Step { ms: now.wrapping_sub(self.now).min(100), calm: self.services.preferences.calm };
        self.now = now;
        if let Some(hand) = &mut self.hand
            && hand.grip == Grip::Undecided
            && hand.touch.held(now)
            && !self.services.ring.is_some()
            && !self.launcher.carries()
        {
            if self.launcher.is_open() {
                hand.grip = Grip::Carry;
                self.press.to = 0.0;
                let (x, y) = hand.touch.at;
                hand.from = (x, y);
                self.launcher.pick_up(x, y, &mut self.services);
            } else if let Some(app) = self.services.modules.acting_as(Role::Assistant)
                && self.front != app
            {
                hand.grip = Grip::Held;
                self.press.to = 0.0;
                self.services.act(Haptic::Bump);
                self.open(app);
            }
        }

        let rang = self.services.ring.is_some();
        self.services.tick(now);
        let ringing = self.services.ring.is_some();
        if let Some(ring) = &self.services.ring {
            self.rang = ring.what;
            self.timer.close();
            self.alarm.open();
        } else {
            self.alarm.close();
        }
        // A finger that was already down isn't an answer to the alarm.
        if ringing && !rang && let Some(hand) = self.hand.take() {
            self.press.to = 0.0;
            self.let_go(hand.grip, 0.0, 0.0);
        }
        self.follow();
        let mut busy = self.press.step(by);
        busy |= self.rest(by);
        self.services.press = self.press.at;
        let (to, from, share) = &mut self.backdrop;
        let tint = if self.setup.is_on() {
            setup::PAPER.around
        } else {
            let s = &self.services;
            self.idle.ground(s).or_else(|| self.apps.get(self.front).ground(s)).unwrap_or(s.playback.tint)
        };
        if *to != tint {
            *from = fade(*from, *to, share.at * 2.0 - 1.0);
            *to = tint;
            share.jump(0.0);
            share.to = 1.0;
        }
        let settling = share.step(by);
        busy |= self.apps.get(self.front).tick(by, &mut self.services) | settling;
        busy |= self.hand.is_none() && self.travel();
        busy |= self.launcher.tick(by, &mut self.services);
        busy |= self.sheet.tick(by, self.glass, &mut self.services);
        busy |= self.timer.tick(by, self.glass);
        if (self.timer.drawer.is_visible() || self.idle.face() == idle::Face::Timer) && let Some(timer) = self.timer() {
            busy |= self.apps.get(timer).tick(by, &mut self.services);
        }
        if self.setup.is_on() {
            busy |= self.setup.tick(by, &mut self.services);
            self.set_up();
        }
        busy |= self.rise.step(by);
        let used = self.hand.is_some() || now.wrapping_sub(self.used_at) < BAR_MS;
        self.bar.to = used as i32 as f32;
        // It's there at once, and goes slowly.
        self.bar.rate = if used { 30.0 } else { 10.0 };
        busy |= self.bar.step(by);
        busy |= self.alarm.tick(by, self.glass);
        let around = self.plays() && self.launcher.away() < 0.95 && self.rise.at == 1.0;
        busy |= self.dial.tick(by, around, self.launcher.is_gone(), &self.services);
        self.services.playback.turning = self.dial.turned;
        if !busy && !self.hinted && !by.calm && now.wrapping_sub(self.used_at) > HINT_MS && self.view() == View::App {
            self.hinted = true;
            self.launcher.hop(self.front, &self.services);
            busy = true;
        }
        busy | ringing | self.hand.is_some()
    }

    /// Nobody has touched it for so long that they're done with it.
    fn left(&mut self) -> bool {
        let stays = self.apps.get(self.front).stays(&self.services);
        // A phone takes both hands, and a while.
        let patience = self.services.rest_ms().max(if stays == Stays::Long { PATIENT_MS } else { 0 });
        self.hand.is_none() && self.now.wrapping_sub(self.used_at) > patience
    }

    /// What plays decides which app is in front, unless someone is using
    /// another one.
    fn follow(&mut self) {
        let s = &self.services;
        let resting = self.idle.is_on();
        let Some(app) = s.music_app().filter(|_| s.playback.shows()) else {
            return;
        };
        if self.wanted && resting && !self.called {
            return;
        }
        if app == self.front && !resting {
            self.called = false;
            return;
        }
        let busy = self.hand.is_some() || self.setup.is_on() || s.ring.is_some();
        let stays = self.apps.get(self.front).stays(&self.services);
        if busy || stays == Stays::On {
            return;
        }
        let started = self.called && stays == Stays::Briefly && self.now.wrapping_sub(self.used_at) > START_MS;
        if self.met && !resting && !started && !self.left() {
            return;
        }
        if core::mem::take(&mut self.called) {
            // Worth lighting up for.
            self.used_at = self.now;
        }
        self.go(app, false);
    }

    /// Puts the clock up when nobody has been there for a while, and takes it
    /// away again.
    fn rest(&mut self, by: Step) -> bool {
        let left = self.left();
        if left {
            self.services.trial = None;
        }
        let stays = self.apps.get(self.front).stays(&self.services);
        let s = &self.services;
        if !left {
            self.home &= self.idle.is_on();
        } else {
            if self.launcher.is_open() {
                self.home = true;
                self.launcher.close();
            }
            self.sheet.drawer.close();
            self.timer.close();
        }
        let covered = !self.launcher.is_gone() || self.sheet.drawer.is_visible() || self.timer.drawer.is_visible() || self.alarm.is_visible();
        self.wanted &= self.idle.is_on();
        let may = s.clock.is_some() && !self.setup.is_on() && (self.wanted || !s.playback.shows() && stays != Stays::On);
        let quiet = s.rest_ms().max(if s.playback.state == State::Paused { PAUSED_MS } else { 0 });
        let rests = may && (self.idle.is_on() || left && !covered && !s.ring.is_some() && self.now.wrapping_sub(s.playback.quiet_since) > quiet);
        let covered = covered || self.hand.is_some();
        // A launcher that's all there has taken its place.
        if self.launcher.is_open() && self.hand.is_none() && self.launcher.away() > 0.95 {
            self.idle.vanish();
        }
        let lit = !left || s.timer.running || s.ring.is_some() || self.setup.is_on();
        let bright = s.preferences.light as f32;
        self.light.to = if lit { bright } else { DIM.min(bright * DIM_SHARE) };
        // There at once for a hand, and off again unnoticed.
        self.light.rate = if lit { 30.0 } else { 5.0 };
        self.light.step(by) | self.idle.tick(by, rests, covered, &self.services)
    }

    pub fn draw(&mut self, l: &mut List) {
        if self.setup.is_on() {
            let (to, from, share) = &self.backdrop;
            l.fill(Rect::SCREEN, fade(*from, *to, share.at * 2.0 - 1.0), 32);
            self.setup.draw(l, &self.services);
            if self.alarm.waits() {
                l.prepare_glass(true);
            }
            return self.draw_alarm(l);
        }
        let (to, from, share) = &self.backdrop;
        // A little after the rest, or one frame would have to do it all.
        let color = fade(*from, *to, share.at * 2.0 - 1.0);
        let card = self.launcher.card(self.front, &self.services);
        if self.launcher.is_gone() {
            l.fill(Rect::SCREEN, color, 32);
            self.draw_app(l, self.rise.at);
        } else {
            // Darker, so that the app stands out from it.
            l.fill(Rect::SCREEN, mix(color, BLACK, 16 - (self.launcher.lift() * 16.0) as u32), 32);
            if card.is_none() && self.idle.app().0 < 1.0 {
                // The clock they woke it from.
                self.draw_idle(l, 1.0);
            }
            let selected = self.launcher.selected(&self.services);
            let status = self.apps.get(selected).status(&self.services);
            self.launcher.draw(l, &self.services, self.front, status.as_str());
            if let Some(card) = card {
                let size = card.zoom.size * W / 16;
                if card.icon < 1.0 {
                    // Lighter as soon as it's off the glass.
                    let lifted = mix(color, WHITE, (self.launcher.away() * 16.0).min(3.0) as u32);
                    l.squircle(card.zoom.x, card.zoom.y, size, lifted, 32);
                    l.zoom = card.zoom;
                    self.draw_app(l, card.app);
                    l.zoom = Zoom::NONE;
                }
                let icon = self.front.icon();
                l.scaled(card.zoom.x, card.zoom.y, size, icon, (card.icon * 32.0) as u32);
            }
        }

        self.sheet.draw(l, &self.services);
        if let Some(timer) = self.timer_app() {
            let app = self.apps.get(timer);
            self.timer.draw(l, |l| app.draw(l, &self.services));
        }
        let can_time = self.timer_app().is_some();
        let timer = &self.services.timer;
        let waits = self.alarm.waits() || self.sheet.drawer.waits() || self.timer.drawer.waits();
        let soon = timer.running && timer.left < 300
            || self.launcher.is_gone()
                && self.hand.is_some_and(|hand| {
                    let (x, y) = hand.touch.at;
                    hand.grip == Grip::Undecided
                        && (can_time && !self.timer.drawer.is_visible()
                            || stage::on_pill(x, y) && !self.idle.is_on() && !self.sheet.drawer.is_visible() && self.services.has_rooms())
                });
        if waits || soon {
            l.prepare_glass(waits);
        }
        self.draw_alarm(l);
    }

    fn draw_idle(&mut self, l: &mut List, seen: f32) {
        let timer = self.timer();
        let (idle, apps, services) = (&self.idle, &mut self.apps, &self.services);
        idle.draw(l, services, seen, |l| {
            if let Some(timer) = timer {
                apps.get(timer).draw(l, services);
            }
        });
    }

    /// The app in front and what the shell puts around it.
    fn draw_app(&mut self, l: &mut List, seen: f32) {
        if seen <= 0.02 {
            return;
        }
        let (shown, down) = self.idle.app();
        if self.idle.is_on() || shown < 1.0 {
            self.draw_idle(l, seen);
        }
        if shown <= 0.02 {
            return;
        }
        l.alpha = (seen * shown * 32.0) as u8;
        l.offset.1 = down;
        let app = self.apps.get(self.front);
        app.draw(l, &self.services);
        if app.plays(&self.services) {
            if self.services.has_rooms() {
                let label = self.services.group_label(stage::PILL_TEXT);
                stage::pill(l, assets::SPEAKER, label.as_str());
            }
            self.dial.draw(l);
        }
        stage::bar(l, app.bar_at(&self.services), self.bar.at);
        l.alpha = 32;
        l.offset.1 = 0;
    }

    fn draw_alarm(&self, l: &mut List) {
        self.alarm.draw(l, |l| {
            let s = &self.services;
            // On its way out, once someone has answered.
            let (what, since, unheard) = s.ring.as_ref().map_or((self.rang, 0, false), |r| (r.what, self.now.wrapping_sub(r.since), r.unheard));
            let since = if s.preferences.calm { 0 } else { since };
            let pulse = (gfx::trig::cos(since.wrapping_mul(65) as u16) + 16384) >> 11;
            stage::ticks(l, 60.0, stage::ORANGE, 16 + pulse as u32);
            match what {
                Rings::Timer => {
                    stage::minutes(l, 108, s.timer.total);
                    stage::clock(l, stage::CLOCK_Y, 0);
                }
                Rings::Alarm => {
                    stage::line(l, 108, assets::TEXT_16, "ALARM", stage::ORANGE, 32);
                    stage::hours(l, stage::CLOCK_Y, (s.time().unwrap_or(0) / 60_000) as u16, [32, 32]);
                }
            }
            stage::LEFT.draw(l, "", "Snooze", None);
            stage::RIGHT.draw(l, "", "Stop", Some(stage::ORANGE));
            if unheard {
                stage::line(l, 290, assets::TEXT_16, "Ringing only here", WHITE, stage::QUIET);
            }
        });
    }
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) const WHITE: u16 = rgb(0xffffff);
pub(crate) const BLACK: u16 = 0;
