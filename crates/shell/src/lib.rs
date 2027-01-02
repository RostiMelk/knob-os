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

extern crate alloc;

pub mod alarms;
pub mod anim;
pub mod app;
pub mod assets;
mod boot;
mod color;
mod drawer;
mod faces;
mod ground;
mod hand;
mod host;
mod icons;
mod idle;
pub mod knob;
mod launcher;
mod paint;
mod rest;
mod ringing;
pub mod services;
mod setup;
mod sheet;
pub mod sounds;
mod stage;
pub mod stations;
mod text;
mod timer;
mod touch;
mod weather;

pub use gfx;
use gfx::rgb;

use anim::{Spring, Step};
use color::Tint;
pub use app::{Lineup, MODULES, Module, Modules, lineup};
use app::{Ability, Apps, Role};
pub use assets::{THUMB, TILE};
use ground::{Backdrop, Ground};
use hand::{Grip, Hand};
pub use host::*;
pub use weather::look as of_sky;
use ringing::Ringing;
use services::{Place, Services};
pub use setup::ADDRESS;
use sheet::Page;
use stage::Dial;
pub use sounds::Sound;
pub use stations::Station;
pub use text::{DAYS, Str};

/// How much there is of an app's own color behind it, of 1.
const FAINT: f32 = 0.2;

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
/// A flick this fast counts however short it is, in px per second.
const FLICK: f32 = 300.0;

/// Why an app comes to the front.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// Someone chose it.
    Asked,
    /// It's the one for what goes on.
    Fits,
    /// Something else was in front for a moment, so it's still as they left it.
    Back,
}

/// What they saw when the app in front came up.
#[derive(Clone, Copy)]
enum From {
    App,
    /// All apps.
    Home,
    /// The clock, and `home` was this.
    Rest { home: bool },
}

pub struct Shell {
    pub services: Services,
    apps: Apps,
    icons: icons::Icons,
    front: Module,
    /// Where the assistant goes back to.
    before: Option<Module>,
    /// Fades the app in when it opens some other way than the launcher.
    rise: Spring,
    press: Spring,
    dial: Dial,
    backdrop: Backdrop,
    /// Whether the bar at the bottom shows, and when someone last did something.
    bar: Spring,
    used_at: u32,
    /// When there was last something to see that they wait for.
    seen_at: u32,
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
    boot: boot::Boot,
    idle: idle::Idle,
    /// Someone asked for that, so what plays doesn't take it away.
    wanted: bool,
    /// They were in all apps before that.
    home: bool,
    from: From,
    /// Back to the clock, and `home` was this.
    to_rest: Option<bool>,
    light: Spring,
    /// It restarted with nobody there, and stays dark until the clock is up.
    dark: bool,
    /// What the host was last told about that.
    unattended: bool,
    ringing: Ringing,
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
            icons: icons::Icons::new(),
            front: modules.first(),
            before: None,
            rise: Spring::new(1.0, 36.0),
            press: Spring::bouncy(0.0, 36.0, 0.4),
            dial: Dial::new(),
            backdrop: Backdrop::new(stage::PLAIN),
            bar: Spring::new(1.0, 14.0),
            used_at: 0,
            seen_at: 0,
            hinted: false,
            met: false,
            called: false,
            launcher: launcher::Launcher::new(),
            sheet: sheet::Sheet::new(),
            timer: timer::TimerSheet::new(),
            setup: setup::Setup::new(),
            boot: boot::Boot::new(),
            idle: idle::Idle::new(),
            wanted: false,
            home: false,
            from: From::App,
            to_rest: None,
            light: Spring::new(Preferences::DEFAULT.light as f32, 5.0),
            dark: false,
            unattended: false,
            ringing: Ringing::new(),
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

    /// It has just been switched on, and waits for the rest to come in.
    pub fn boot(&mut self) {
        self.boot.start();
    }

    /// For a picture of it: whichever of the clock and the weather shows, stays.
    pub fn stay(&mut self) {
        self.idle.stay();
    }

    pub fn set_modules(&mut self, modules: Modules) {
        self.services.modules = modules;
        self.timer.close();
        if !modules.has(self.front) {
            let first = self.services.apps().next().unwrap_or(modules.first());
            self.go(first, Why::Fits);
        }
    }

    pub fn open(&mut self, to: Module) {
        self.met = true;
        self.used_at = self.now;
        self.go(to, Why::Asked);
    }

    fn go(&mut self, to: Module, why: Why) {
        self.from = if self.launcher.is_open() {
            From::Home
        } else if self.idle.is_on() {
            From::Rest { home: self.home }
        } else {
            From::App
        };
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
        if why == Why::Asked && to == self.front && from_icon {
            self.apps.get(to).enter(true, &mut self.services);
        } else if self.swap(to, why) && !from_icon {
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
        self.say_updated();
    }

    /// Says whether that changed anything.
    fn swap(&mut self, to: Module, why: Why) -> bool {
        if to == self.front || !self.services.modules.shown().has(to) {
            return false;
        }
        self.apps.get(self.front).leave(&mut self.services);
        let asked = why == Why::Asked;
        self.before = asked.then_some(self.front);
        self.front = to;
        let app = self.apps.get(to);
        if why == Why::Back { app.resume() } else { app.enter(asked, &mut self.services) }
        true
    }

    /// The app for what plays.
    fn playing(&self) -> Option<Module> {
        self.services.music_app().filter(|_| self.services.playback.shows())
    }

    pub fn event(&mut self, e: Event) {
        let before = self.playing();
        // They're at their phone, and look here to see it.
        match e {
            Event::Trial(_) if self.view() != View::App || self.front != Module::Settings => self.open(Module::Settings),
            Event::Trial(_) => self.look(),
            Event::Photo(_) if self.services.trial.is_some() => self.look(),
            _ => {}
        }
        self.services.event(e);
        self.apps.event(&e, &mut self.services);
        self.boot.event(&e);
        let now = self.playing();
        self.called = now.is_some() && (self.called || now != before);
        let was_on = self.setup.is_on();
        match e {
            Event::Alone { .. } => self.stay_dark(),
            Event::Networks(all) => self.setup.networks(all),
            Event::Welcome(own) => self.setup.welcome(own),
            Event::Setup(progress) => self.setup.progress(progress),
            Event::Wifi { bars: 1.., .. } => self.setup.online(),
            Event::Preferences(Preferences { app, home, .. }) if !self.met => {
                if let Some(app) = app {
                    self.go(app, Why::Fits);
                }
                self.home = home && self.dark;
            }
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

    /// The app that was in front before this one came up over it.
    fn behind(&self) -> Option<Module> {
        self.before.filter(|app| self.services.modules.has(*app))
    }

    /// Whether the assistant came up over something, rather than out of its icon.
    fn interrupts(&self) -> bool {
        self.services.modules.acting_as(Role::Assistant) == Some(self.front) && self.behind().is_some() && !matches!(self.from, From::Home)
    }

    /// To where an app wants to go. Says whether it did.
    fn travel(&mut self) -> bool {
        let Some(place) = self.services.go.take() else { return false };
        match place {
            Place::Back => {
                let asked = self.services.modules.acting_as(Role::Assistant) == Some(self.front);
                // Music they asked for comes before where they were.
                let plays = self.playing().filter(|_| asked && core::mem::take(&mut self.called));
                match core::mem::replace(&mut self.from, From::App) {
                    From::Home if plays.is_none() => {
                        self.used_at = self.now;
                        self.apps.get(self.front).leave(&mut self.services);
                        self.launcher.shrink(self.front, &self.services);
                        return true;
                    }
                    From::Rest { home } => self.to_rest = Some(home),
                    _ => {}
                }
                if let Some(to) = plays {
                    self.open(to);
                } else if let Some(to) = self.behind() {
                    self.used_at = self.now;
                    self.go(to, Why::Back);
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

    /// Whether what's in front shows the music, and has the color of its cover.
    fn shows_music(&self) -> bool {
        let s = &self.services;
        s.playback.tint != Tint::PLAIN && (s.music_app() == Some(self.front) || self.front.manifest().gives.contains(&Ability::Speakers))
    }

    /// The color of what's in front.
    #[inline(never)]
    fn tint(&self) -> Tint {
        if self.shows_music() { self.services.playback.tint } else { self.front.tint() }
    }

    /// They were there before the restart, and nothing's on.
    fn starts_at_home(&self) -> bool {
        self.services.preferences.home && self.playing().is_none() && !self.setup.is_on()
    }

    /// What's behind everything now. It belongs to what they look at: music has
    /// the color of its cover, but only where it's shown.
    fn settle(&mut self, by: Step) -> bool {
        let s = &self.services;
        let own = |app: Module| {
            let tint = app.tint();
            // Gray light is hardly there, and takes as long to draw.
            if tint.vivid() < 0.25 { Ground::Plain(rgb(tint.dark)) } else { Ground::Lit(tint.ground(FAINT)) }
        };
        let music = self.shows_music();
        if self.boot.is_on() || self.boot.is_visible() && self.starts_at_home() {
            self.backdrop.jump(Ground::Plain(BLACK));
            return true;
        }
        let to = if self.setup.is_on() {
            Ground::Plain(setup::PAPER.around)
        } else if let Some(clock) = self.idle.ground(s) {
            clock
        } else if let Some(app) = self.apps.get(self.front).ground(s) {
            app
        } else if music {
            s.playback.ground()
        } else {
            own(self.front)
        };
        if self.launcher.is_all() {
            self.backdrop.jump(Ground::Plain(to.color()));
        }
        // First the app, then the light behind it. Both are too much at once.
        if !self.idle.is_on() && (!self.launcher.is_gone() || self.idle.app().0 < 0.6) {
            return self.backdrop.tick(self.backdrop.to, None, by);
        }
        // The color of what starts comes out of its cover.
        let with = (music && to == s.playback.ground() && s.playback.state.is_on() && self.launcher.is_gone() && self.rise.at == 1.0).then_some(s.playback.tint);
        self.backdrop.tick(to, with, by)
    }

    /// Moves time on to `now` ms. Says whether anything is still moving; if
    /// not, the caller can sleep until the next input, event or second.
    pub fn tick(&mut self, now: u32) -> bool {
        let by = Step { ms: now.wrapping_sub(self.now).min(100), calm: self.services.preferences.calm };
        self.now = now;
        self.held();
        self.services.held = self.hand.is_some_and(|hand| hand.touch.still && !hand.late && matches!(hand.grip, Grip::Undecided | Grip::Kept));

        let rang = self.services.ring.is_some();
        self.services.tick(now);
        let ringing = self.services.ring.is_some();
        let mut busy = false;
        if ringing {
            self.timer.close();
        }
        busy |= self.ringing.tick(by, self.glass, self.services.ring.as_ref());
        // A finger that was already down isn't an answer to the alarm.
        if ringing && !rang && let Some(hand) = self.hand.take() {
            self.press.to = 0.0;
            self.let_go(hand.grip, 0.0, 0.0);
        }
        self.watch();
        self.follow();
        if self.boot.is_visible() {
            busy = true;
            self.used_at = now;
            self.boot.tick(by);
            self.rise.jump(0.0);
            self.rise.to = 1.0;
            if !self.boot.is_visible() && self.starts_at_home() {
                self.launcher.land(self.front, &self.services);
            }
        }
        let left = self.left();
        busy |= self.press.step(by);
        busy |= self.rest(by);
        self.services.press = self.press.at;
        let settling = self.settle(by);
        self.services.covered = self.boot.is_visible() || self.view() != View::App || self.covered() || self.ringing.drawer.is_open();
        busy |= self.apps.get(self.front).tick(by, &mut self.services) | settling;
        busy |= self.hand.is_none() && self.travel();
        busy |= self.launcher.tick(by, &mut self.services);
        if self.launcher.is_open() {
            for app in self.services.modules.shown().iter() {
                self.apps.get(app).on_icon(&mut self.services);
            }
        }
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
        let around = self.plays() && self.launcher.away() < 0.95 && self.rise.at == 1.0;
        let watched = self.hand.is_none() && (!left || !matches!(self.services.system.power, Power::Battery(_)));
        busy |= self.dial.tick(by, around, self.launcher.is_gone(), watched, &self.services);
        self.services.beat = self.dial.bop();
        self.services.playback.turning = self.dial.turned;
        if !busy && !self.hinted && !by.calm && now.wrapping_sub(self.used_at) > HINT_MS && self.view() == View::App {
            self.hinted = true;
            self.launcher.hop(self.front, &self.services);
            busy = true;
        }
        self.may_update();
        self.remember();
        busy | self.services.is_loud() | self.hand.is_some()
    }
}

/// Of the release it's from, or the last one before it.
pub const VERSION: &str = env!("KNOB_VERSION");

pub(crate) const WHITE: u16 = rgb(0xffffff);
pub(crate) const BLACK: u16 = 0;
