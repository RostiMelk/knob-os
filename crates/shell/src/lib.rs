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

pub mod anim;
pub mod app;
pub mod assets;
mod idle;
mod launcher;
pub mod services;
mod setup;
mod sheet;
mod stage;
mod text;
mod timer;

pub use gfx;
use gfx::kernels::mix;
use gfx::{H, List, Rect, W, Zoom, rgb};

use anim::{SETTLE, Spring, fade};
use app::Apps;
pub use app::{MODULES, Module, Modules};
use services::Place;
pub use services::{Action, Event, Haptic, Services};
pub use setup::{ADDRESS, Access, MAX_NETWORKS, Network, Own, Progress};
use sheet::Page;
use stage::Dial;
pub use assets::{THUMB, TILE};
pub use text::Str;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// Detents, clockwise positive.
    Turn(i32),
    Down { x: i32, y: i32 },
    Move { x: i32, y: i32 },
    Up,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Swipe {
    Up,
    Down,
    Left,
    Right,
}

/// What takes the next turn and tap.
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

/// Left alone this long after starting, it shows once that the app can be
/// pulled up.
const HINT_MS: u32 = 1500;
const HOLD_MS: u32 = 420;
const SLOP: i32 = 12;
const SWIPE: i32 = 44;
/// How much of the screen shows through a sheet.
const LIGHT: i32 = 20;
const SNOOZE_MS: u32 = 5 * 60_000;
/// How long after the last touch or turn the bar at the bottom stays.
const BAR_MS: u32 = 2500;
/// With nothing on, the clock comes up this long after someone was last there.
const IDLE_MS: u32 = 20_000;
/// And after something was paused, which they may be coming back to.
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
/// How long the assistant's answer stays up, and how long it can take.
const ANSWER_MS: u32 = 4000;
const THINK_MS: u32 = 20_000;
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
}

#[derive(Clone, Copy)]
struct Touch {
    /// Where it went down, and where what it moves is counted from.
    start: (i32, i32),
    from: (i32, i32),
    at: (i32, i32),
    since: u32,
    grip: Grip,
    /// It's a second tap at the alarm, not one for the app.
    late: bool,
    /// Turned while holding: letting go opens the app in the middle.
    turned: bool,
    /// The last few places it was, to tell its speed.
    trail: [(u32, i32, i32); 4],
}

impl Touch {
    /// Pixels per second over the last moments, across and down.
    fn speed(&self, now: u32) -> (f32, f32) {
        let recent = self.trail.iter().filter(|p| now.wrapping_sub(p.0) <= 90);
        let Some(&(t, x, y)) = recent.min_by_key(|p| p.0) else { return (0.0, 0.0) };
        let ms = now.wrapping_sub(t).max(8) as f32;
        ((self.at.0 - x) as f32 * 1000.0 / ms, (self.at.1 - y) as f32 * 1000.0 / ms)
    }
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
    light: Spring,
    alarm: Spring,
    stopped_at: Option<u32>,
    touch: Option<Touch>,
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
            light: Spring::new(services::Preferences::DEFAULT.light as f32, 5.0),
            alarm: Spring::new(0.0, 22.0),
            stopped_at: None,
            touch: None,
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
        } else if self.timer.is_open() {
            View::Timer
        } else if self.idle.is_on() {
            View::Idle
        } else {
            View::App
        }
    }

    /// Changes what's installed. Leaves an app that just went away.
    pub fn set_modules(&mut self, modules: Modules) {
        self.services.modules = modules;
        self.timer.close();
        if !modules.has(self.front) {
            self.go(modules.first(), false);
        }
    }

    pub fn open(&mut self, to: Module) {
        self.met = true;
        self.used_at = self.now;
        self.go(to, true);
    }

    /// `asked` is whether someone chose this app.
    fn go(&mut self, to: Module, asked: bool) {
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
        self.sheet.close();
        self.timer.close();
        if self.swap(to, asked) && !from_icon {
            self.rise.jump(0.0);
            self.rise.to = 1.0;
        }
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
        true
    }

    pub fn event(&mut self, e: Event) {
        let playing = |s: &Services| s.playback.shows().then(|| s.music_app()).flatten();
        let before = playing(&self.services);
        self.services.event(e, self.now);
        let now = playing(&self.services);
        self.called = now.is_some() && (self.called || now != before);
        if now.is_some() {
            self.services.prefer(services::Preferences { app: now, ..self.services.preferences });
        }
        let was_on = self.setup.is_on();
        match e {
            Event::Networks(all) => self.setup.networks(all),
            Event::Welcome(own) => self.setup.welcome(own),
            Event::Setup(progress) => self.setup.progress(progress),
            Event::Wifi { bars: 1.., .. } => self.setup.online(),
            Event::Preferences(services::Preferences { app: Some(app), .. }) if !self.met => self.go(app, false),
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
        self.sheet.close();
        self.timer.close();
        self.touch = None;
        self.press.to = 0.0;
    }

    /// The microphone heard the end of a sentence.
    pub fn finish_listening(&mut self) {
        let a = &mut self.services.assistant;
        a.talk = services::Talk::Thinking;
        a.since = self.now;
    }

    pub fn input(&mut self, i: Input) {
        self.used_at = self.now;
        self.met = true;
        if self.setup.is_on() && !self.services.timer.ringing {
            self.setup.input(i, &mut self.services);
            self.set_up();
            return;
        }
        match i {
            Input::Turn(by) => self.turn(by),
            Input::Down { x, y } => {
                self.touch = Some(Touch {
                    start: (x, y),
                    from: (x, y),
                    at: (x, y),
                    since: self.now,
                    grip: Grip::Undecided,
                    late: self.stopped_at.is_some_and(|t| self.now.wrapping_sub(t) < DEAF_MS),
                    turned: false,
                    trail: [(self.now, x, y); 4],
                });
                self.press.to = 1.0;
            }
            Input::Move { x, y } => self.moved(x, y),
            Input::Up => self.up(),
        }
        match self.services.go.take() {
            Some(Place::Networks) => {
                self.clear_away();
                self.setup.choose(false, &mut self.services);
            }
            Some(Place::Speakers) => self.sheet.open(Page::Speakers, &mut self.services),
            Some(Place::Songs) => self.sheet.open(Page::Songs, &mut self.services),
            None => {}
        }
    }

    /// Shows the app, if that was the last of it.
    fn set_up(&mut self) {
        if !self.setup.is_on() {
            self.hinted = true;
            self.rise.jump(0.0);
            self.rise.to = 1.0;
        }
    }

    /// The assistant is in front.
    fn asking(&self) -> bool {
        self.front.manifest().id == "assistant"
    }

    fn timer(&self) -> Option<Module> {
        self.services.modules.find("timer")
    }

    /// If it can be pulled down over the app in front.
    fn timer_app(&self) -> Option<Module> {
        let timer = self.timer()?;
        (self.front != timer && !self.asking()).then_some(timer)
    }

    fn plays(&mut self) -> bool {
        self.apps.get(self.front).plays(&self.services)
    }

    fn turn(&mut self, by: i32) {
        if self.services.timer.ringing {
            return;
        }
        if self.launcher.is_open() {
            if let Some(t) = &mut self.touch {
                t.turned = true;
            }
            self.launcher.turn(by, &mut self.services);
        } else if self.sheet.page().is_some() {
            self.sheet.turn(by, &mut self.services);
        } else if self.timer.is_open() && let Some(timer) = self.timer_app() {
            self.apps.get(timer).turn(by, &mut self.services);
        } else if self.idle.is_on() {
            if self.idle.turn(by, self.now) {
                self.idle.wake();
            }
        } else if !self.apps.get(self.front).turn(by, &mut self.services) && self.plays() {
            self.dial.turn(by, &mut self.services);
        }
    }

    fn moved(&mut self, x: i32, y: i32) {
        let can_time = self.timer_app().is_some();
        let Some(t) = &mut self.touch else { return };
        t.at = (x, y);
        t.trail.rotate_left(1);
        t.trail[3] = (self.now, x, y);
        let (dx, dy) = (x - t.from.0, y - t.from.1);
        if t.grip == Grip::Undecided && dx.abs().max(dy.abs()) > SLOP {
            let sideways = dx.abs() > dy.abs();
            t.grip = if self.services.timer.ringing {
                Grip::Loose
            } else if self.sheet.page().is_some() {
                if sideways { Grip::Loose } else { Grip::Sheet }
            } else if self.timer.is_open() || !sideways && dy > 0 && self.launcher.is_gone() && can_time {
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
            match t.grip {
                Grip::Sheet => self.sheet.grab(&self.services),
                Grip::Timer => self.timer.grab(),
                Grip::Home => {
                    self.launcher.grab(self.front, &self.services);
                    self.hinted = true;
                }
                _ => {}
            }
            if matches!(t.grip, Grip::Sheet | Grip::Timer | Grip::Home | Grip::App | Grip::Launcher) {
                // Follow from here, or it would start with a hop.
                t.from = (x, y);
            }
            self.press.to = 0.0;
            return;
        }
        match t.grip {
            Grip::Sheet => self.sheet.pull(dy, &self.services),
            Grip::Timer => self.timer.pull(dy),
            Grip::Launcher => self.launcher.drag(dx),
            Grip::App => {
                self.apps.get(self.front).drag(dx, &mut self.services);
            }
            Grip::Home => self.launcher.pull(dx, dy),
            _ => {}
        }
    }

    fn up(&mut self) {
        let Some(t) = self.touch.take() else { return };
        self.press.to = 0.0;
        let (vx, vy) = t.speed(self.now);
        // Brought back to where it started, it means nothing, however fast.
        let back = |from: i32, to: i32| (to - from).abs() < 24;
        let vx = if back(t.start.0, t.at.0) { 0.0 } else { vx };
        let vy = if back(t.start.1, t.at.1) { 0.0 } else { vy };
        match t.grip {
            Grip::Home if t.turned => self.open(self.launcher.selected(&self.services)),
            Grip::Held => {}
            Grip::Undecided if self.services.timer.ringing => {
                self.services.hush();
                self.stopped_at = Some(self.now);
                if stage::LEFT.holds(t.at.0, t.at.1) {
                    self.services.timer.start(SNOOZE_MS);
                }
            }
            Grip::Undecided if t.late => {}
            Grip::Undecided => self.tap(t.at.0, t.at.1),
            Grip::Sheet | Grip::Timer | Grip::Home | Grip::App | Grip::Launcher => self.let_go(t.grip, vx, vy),
            Grip::Loose => {
                let (dx, dy) = (t.at.0 - t.from.0, t.at.1 - t.from.1);
                let fast = vx.abs().max(vy.abs()) > FLICK;
                if fast || dx.abs().max(dy.abs()) >= SWIPE {
                    self.swipe(match (dx.abs() > dy.abs(), dx > 0, dy > 0) {
                        (true, true, _) => Swipe::Right,
                        (true, false, _) => Swipe::Left,
                        (false, _, true) => Swipe::Down,
                        (false, _, false) => Swipe::Up,
                    });
                }
            }
        }
    }

    fn let_go(&mut self, grip: Grip, vx: f32, vy: f32) {
        match grip {
            Grip::Sheet => self.sheet.drop(vy, &self.services),
            Grip::Timer => self.timer.drop(vy),
            Grip::Home => {
                let was_open = self.launcher.grabbed_open();
                self.launcher.let_go(vy);
                if self.launcher.is_open() && !was_open {
                    self.apps.get(self.front).leave(&mut self.services);
                    self.services.act(Action::Haptic(Haptic::Bump));
                }
            }
            Grip::App => self.apps.get(self.front).drop(vx, &mut self.services),
            Grip::Launcher => self.launcher.drop(vx, &self.services),
            _ => {}
        }
    }

    fn tap(&mut self, x: i32, y: i32) {
        let bar = self.apps.get(self.front).bar_at(&self.services);
        if self.launcher.is_open() {
            if let Some(app) = self.launcher.tap(x, &mut self.services) {
                self.open(app);
            }
        } else if self.sheet.page().is_some() {
            self.sheet.tap(x, y, &mut self.services);
        } else if self.timer.is_open() && let Some(timer) = self.timer_app() {
            let before = self.services.timer.left;
            self.apps.get(timer).tap(x, y, &mut self.services);
            self.timer.tapped(before, &self.services);
        } else if self.idle.is_on() {
            self.idle.wake();
        } else if self.plays() && self.services.has_rooms() && stage::on_pill(x, y) {
            self.sheet.open(Page::Speakers, &mut self.services);
        } else if stage::on_bar(x, y, bar) {
            self.launcher.hop(self.front, &self.services);
        } else {
            self.apps.get(self.front).tap(x, y, &mut self.services);
        }
        self.services.act(Action::Haptic(Haptic::Click));
    }

    fn swipe(&mut self, s: Swipe) {
        if self.services.timer.ringing || self.idle.is_on() {
        } else if self.asking()
            && s == Swipe::Down
            && let Some(back) = self.before
        {
            self.open(back);
        } else {
            self.apps.get(self.front).swipe(s, &mut self.services);
        }
    }

    /// Moves time on to `now` ms. Says whether anything is still moving; if
    /// not, the caller can sleep until the next input, event or second.
    pub fn tick(&mut self, now: u32) -> bool {
        let real = now.wrapping_sub(self.now).min(100);
        let dt = if self.services.preferences.calm { SETTLE } else { real };
        self.now = now;
        if let Some(t) = &mut self.touch
            && t.grip == Grip::Undecided
            && now.wrapping_sub(t.since) >= HOLD_MS
            && !self.services.timer.ringing
            && let Some(assistant) = self.services.modules.find("assistant")
            && self.front != assistant
        {
            t.grip = Grip::Held;
            self.press.to = 0.0;
            self.services.act(Action::Haptic(Haptic::Bump));
            self.open(assistant);
        }

        let rang = self.services.timer.ringing;
        self.services.tick(now);
        let ringing = self.services.timer.ringing;
        if ringing {
            self.timer.close();
        }
        // A finger that was already down isn't an answer to the alarm.
        if ringing && !rang && let Some(t) = self.touch.take() {
            self.press.to = 0.0;
                self.let_go(t.grip, 0.0, 0.0);
        }
        let a = &self.services.assistant;
        if a.talk == services::Talk::Thinking && now.wrapping_sub(a.since) > THINK_MS {
            self.services.act(Action::Forget);
            self.services.talk(services::Talk::Failed, "No answer. Try again", now);
        }
        let a = &self.services.assistant;
        if matches!(a.talk, services::Talk::Done | services::Talk::Failed)
            && now.wrapping_sub(a.since) > ANSWER_MS
            && self.touch.is_none()
            && !self.launcher.is_open()
        {
            match self.before {
                Some(back) if self.services.modules.has(back) => self.open(back),
                _ => self.services.talk(services::Talk::Idle, "", now),
            }
        }
        self.follow();
        self.alarm.to = ringing as i32 as f32;
        let mut busy = self.press.step(dt);
        busy |= self.rest(dt, real);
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
        let settling = share.step(dt);
        busy |= self.apps.get(self.front).tick(dt, &mut self.services) | settling;
        busy |= self.launcher.tick(dt, &self.services);
        busy |= self.sheet.tick(dt, self.glass, &mut self.services);
        busy |= self.timer.tick(dt, self.glass);
        if (self.timer.is_visible() || self.idle.face() == idle::Face::Timer) && let Some(timer) = self.timer() {
            busy |= self.apps.get(timer).tick(dt, &mut self.services);
        }
        if self.setup.is_on() {
            busy |= self.setup.tick(dt, now, &mut self.services);
            self.set_up();
        }
        busy |= self.rise.step(dt);
        let used = self.touch.is_some() || now.wrapping_sub(self.used_at) < BAR_MS;
        self.bar.to = used as i32 as f32;
        // It's there at once, and goes slowly.
        self.bar.rate = if used { 30.0 } else { 10.0 };
        busy |= self.bar.step(dt);
        if self.glass || !self.alarm_waits() {
            busy |= self.alarm.step(dt);
        }
        let around = self.plays() && self.launcher.away() < 0.95 && self.rise.at == 1.0;
        busy |= self.dial.tick(dt, around, self.launcher.is_gone(), &self.services);
        self.services.playback.turning = self.dial.turned;
        if !busy && !self.hinted && !self.services.preferences.calm && now.wrapping_sub(self.used_at) > HINT_MS && self.view() == View::App {
            self.hinted = true;
            self.launcher.hop(self.front, &self.services);
            busy = true;
        }
        busy | ringing | self.touch.is_some()
    }

    /// Nobody has touched it for so long that they're done with it.
    fn left(&mut self) -> bool {
        // A phone takes both hands, and a while.
        let patience = if self.apps.get(self.front).waits(&self.services) { PATIENT_MS } else { IDLE_MS };
        self.touch.is_none() && self.now.wrapping_sub(self.used_at) > patience
    }

    /// The timer app has one up to watch.
    fn timing(&self) -> bool {
        self.services.timer.left > 0 && self.front.manifest().id == "timer"
    }

    fn talking(&self) -> bool {
        self.asking() && matches!(self.services.assistant.talk, services::Talk::Listening | services::Talk::Thinking)
    }

    /// What plays decides which app is in front, unless someone is using
    /// another one.
    fn follow(&mut self) {
        let s = &self.services;
        let resting = self.idle.is_on();
        let Some(app) = s.music_app().filter(|_| s.playback.shows()) else {
            // Whoever wakes it isn't back for the settings.
            let last = s.preferences.app.unwrap_or(s.modules.first());
            if self.idle.covers() && !matches!(self.front.manifest().id, "radio" | "spotify") {
                self.swap(last, false);
            }
            return;
        };
        if app == self.front && !resting {
            self.called = false;
            return;
        }
        let busy = self.touch.is_some() || self.setup.is_on() || s.timer.ringing || s.system.progress.is_some();
        if busy || self.timing() || self.talking() {
            return;
        }
        let waits = self.apps.get(self.front).waits(&self.services);
        let started = self.called && !waits && self.now.wrapping_sub(self.used_at) > START_MS;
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
    fn rest(&mut self, dt: u32, real: u32) -> bool {
        let left = self.left();
        let since = |t: u32| self.now.wrapping_sub(t);
        let s = &self.services;
        if left {
            self.launcher.is_open().then(|| self.launcher.close());
            self.sheet.page().is_some().then(|| self.sheet.close());
            self.timer.is_open().then(|| self.timer.close());
        }
        let covered = !self.launcher.is_gone() || self.sheet.is_visible() || self.timer.is_visible() || self.alarm.at > 0.0;
        let may = s.clock.is_some() && !s.playback.shows() && !self.timing() && !self.setup.is_on() && !self.talking();
        let quiet = if s.playback.state == services::State::Paused { PAUSED_MS } else { IDLE_MS };
        let rests = may && (self.idle.is_on() || left && !covered && !s.timer.ringing && since(s.playback.quiet_since) > quiet);
        let covered = covered || self.touch.is_some();
        // A launcher that's all there has taken its place.
        if self.launcher.is_open() && self.touch.is_none() && self.launcher.away() > 0.95 {
            self.idle.vanish();
        }
        let lit = !left || s.timer.running || s.timer.ringing || self.setup.is_on();
        let bright = s.preferences.light as f32;
        self.light.to = if lit { bright } else { DIM.min(bright * DIM_SHARE) };
        // There at once for a hand, and off again unnoticed.
        self.light.rate = if lit { 30.0 } else { 5.0 };
        self.light.step(dt) | self.idle.tick(dt, real, rests, covered, &self.services)
    }

    pub fn draw(&mut self, l: &mut List) {
        if self.setup.is_on() {
            let (to, from, share) = &self.backdrop;
            l.fill(Rect::SCREEN, fade(*from, *to, share.at * 2.0 - 1.0), 32);
            self.setup.draw(l, &self.services);
            if self.alarm_waits() {
                l.glass(LIGHT, true);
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
            l.fill(Rect::SCREEN, mix(color, BLACK, 16), 32);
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
        let waits = self.alarm_waits() || self.sheet.waits() || self.timer.waits();
        let soon = timer.running && timer.left < 300
            || self.launcher.is_gone()
                && self.touch.is_some_and(|t| {
                    t.grip == Grip::Undecided
                        && (can_time && !self.timer.is_visible()
                            || stage::on_pill(t.at.0, t.at.1) && !self.idle.is_on() && !self.sheet.is_visible() && self.services.has_rooms())
                });
        if waits || soon {
            l.glass(LIGHT, waits);
        }
        self.draw_alarm(l);
    }

    /// The app in front and what the shell puts around it.
    fn draw_app(&mut self, l: &mut List, seen: f32) {
        if seen <= 0.02 {
            return;
        }
        let timer = self.timer();
        let (shown, down) = self.idle.app();
        if self.idle.is_on() || shown < 1.0 {
            let (idle, apps, services) = (&self.idle, &mut self.apps, &self.services);
            idle.draw(l, services, seen, |l| {
                if let Some(timer) = timer {
                    apps.get(timer).draw(l, services);
                }
            });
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

    fn alarm_waits(&self) -> bool {
        self.alarm.to > 0.5 && self.alarm.at < 0.01
    }

    fn draw_alarm(&self, l: &mut List) {
        let a = self.alarm.at.clamp(0.0, 1.0);
        if a < 0.01 {
            return;
        }
        // Slides up from where every sheet comes from.
        let top = ((1.0 - a) * H as f32) as i32;
        l.frost(top, stage::SHEET_RADIUS, LIGHT);
        l.offset.1 = top;
        let calm = self.services.preferences.calm;
        let since = if calm { 0 } else { self.now.wrapping_sub(self.services.timer.rang_at) };
        let pulse = (gfx::trig::cos(since.wrapping_mul(65) as u16) + 16384) >> 11;
        stage::ticks(l, 60.0, stage::ORANGE, 16 + pulse as u32);
        let total = self.services.timer.total.div_ceil(60_000);
        let mut s = Str::<24>::new();
        s.number(total);
        s.push(" MIN");
        stage::line(l, 108, assets::TEXT_16, s.as_str(), stage::ORANGE, 32);
        stage::clock(l, stage::CLOCK_Y, 0);
        stage::LEFT.draw(l, "", "Snooze", None);
        stage::RIGHT.draw(l, "", "Stop", Some(stage::ORANGE));
        if self.services.timer.unheard {
            stage::line(l, 290, assets::TEXT_16, "Ringing only here", WHITE, stage::QUIET);
        }
        l.offset.1 = 0;
    }
}

pub(crate) const WHITE: u16 = rgb(0xffffff);
pub(crate) const BLACK: u16 = 0;
