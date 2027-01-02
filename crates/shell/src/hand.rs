//! What a finger and the knob do, and to which part of the screen.

use crate::app::Role;
use crate::host::Haptic;
use crate::services::{Place, Rings};
use crate::sheet::Page;
use crate::stage::{self, Button};
use crate::touch::{Swipe, Touch};
use crate::{Input, Module, Shell, View};

/// How long after stopping the alarm a tap still belongs to that.
const DEAF_MS: u32 = 500;
/// How far a finger that holds the knob slides to call that off. Whoever talks
/// meanwhile doesn't keep it all that still.
const AWAY: i32 = 80;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Grip {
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
    /// The list of the app in front does, up and down.
    List,
    /// Nobody follows it; it may still be a swipe.
    Loose,
    /// Pulling the app up into the launcher, or back down.
    Home,
    /// Held long enough for the assistant.
    Held,
    /// Held on something the app in front has for that.
    Kept,
    /// Has an app picked up in the launcher.
    Carry,
}

/// A finger and what it has hold of.
#[derive(Clone, Copy)]
pub(crate) struct Hand {
    pub touch: Touch,
    pub grip: Grip,
    /// Where what it moves is counted from.
    pub from: (i32, i32),
    /// It's a second tap at the alarm, not one for the app.
    pub late: bool,
    /// Turned while holding: letting go opens the app in the middle.
    pub turned: bool,
    /// How far down the list was that it moves.
    pub scrolled: f32,
}

impl Shell {
    pub fn input(&mut self, i: Input) {
        self.used_at = self.now;
        self.met = true;
        // They can't see what they'd be doing.
        if core::mem::take(&mut self.dark) {
            return self.say_updated();
        }
        // Whoever won't wait doesn't have to.
        if self.boot.is_visible() && self.services.ring.is_none() {
            return self.boot.end();
        }
        // Another tap at the alarm, probably.
        let late = self.just_stopped() || self.answered();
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
                self.services.finger = (x, y);
                self.hand = Some(Hand {
                    touch: Touch::new(x, y, self.now),
                    grip: Grip::Undecided,
                    from: (x, y),
                    late,
                    turned: false,
                    scrolled: 0.0,
                });
                self.press.to = 1.0;
            }
            Input::Move { x, y } => self.moved(x, y),
            Input::Up => self.up(),
        }
        self.travel();
    }

    fn just_stopped(&self) -> bool {
        self.stopped_at.is_some_and(|t| self.now.wrapping_sub(t) < DEAF_MS)
    }

    /// It shows what they answered.
    fn answered(&self) -> bool {
        self.services.ring.is_none() && self.ringing.drawer.is_open()
    }

    fn turn(&mut self, by: i32) {
        if self.ringing.drawer.is_open() {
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
            if self.idle.turn(by, self.now, &mut self.services) {
                // While something plays, it's the volume they're after.
                match self.playing() {
                    Some(app) => self.open(app),
                    None => self.wake(),
                }
            }
        } else if !self.apps.get(self.front).turn(by, &mut self.services) && self.plays() {
            self.dial.turn(by, &mut self.services);
        }
    }

    fn moved(&mut self, x: i32, y: i32) {
        let (can_time, interrupts) = (self.timer_app().is_some(), self.interrupts());
        let Some(hand) = &mut self.hand else { return };
        hand.touch.moved(x, y, self.now);
        // Never mind, without lifting it first.
        if hand.grip == Grip::Held {
            let (dx, dy) = hand.touch.way();
            if dx.abs().max(dy.abs()) >= AWAY && let Some(swipe) = hand.touch.swipe(self.now) {
                hand.grip = Grip::Kept;
                self.apps.get(self.front).swipe(swipe, &mut self.services);
            }
            return;
        }
        let (dx, dy) = (x - hand.from.0, y - hand.from.1);
        let bare = self.launcher.is_gone() && !self.idle.is_on() && self.sheet.page().is_none() && !self.timer.drawer.is_open();
        if hand.grip == Grip::Undecided && !hand.touch.still {
            let sideways = dx.abs() > dy.abs();
            hand.grip = if self.services.ring.is_some() || hand.late {
                Grip::Loose
            } else if self.launcher.carries() {
                Grip::Carry
            } else if self.sheet.page().is_some() {
                if sideways { Grip::Loose } else { Grip::Sheet }
            } else if !sideways && bare && let Some((rows, count)) = self.apps.get(self.front).list(&self.services) && rows.gives(hand.from.1, dy, count) {
                hand.scrolled = rows.scroll(count);
                Grip::List
            } else if self.timer.drawer.is_open() || !sideways && dy > 0 && self.launcher.is_gone() && can_time {
                if sideways { Grip::Loose } else { Grip::Timer }
            } else if !sideways && bare && interrupts {
                Grip::Loose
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
            Grip::List => {
                if let Some((rows, count)) = self.apps.get(self.front).list(&self.services) {
                    rows.drag(hand.scrolled, dy, count);
                }
            }
            Grip::Home => self.launcher.pull(dx, dy),
            _ => {}
        }
    }

    /// The finger has been there for long enough to mean something else.
    pub(crate) fn held(&mut self) {
        if let Some(mut hand) = self.hand
            && hand.grip == Grip::Undecided
            && hand.touch.held(self.now)
            && !self.services.ring.is_some()
            && !self.launcher.carries()
        {
            if self.launcher.is_open() {
                hand.grip = Grip::Carry;
                hand.from = hand.touch.at;
                self.hand = Some(hand);
                self.press.to = 0.0;
                let (x, y) = hand.from;
                self.launcher.pick_up(x, y, &mut self.services);
            } else if self.view() == View::App && !hand.late && self.apps.get(self.front).keeps(hand.from.0, hand.from.1, &self.services) {
                hand.grip = Grip::Kept;
                self.hand = Some(hand);
            } else if let Some(app) = self.services.modules.acting_as(Role::Assistant) {
                hand.grip = Grip::Held;
                self.hand = Some(hand);
                self.ask(app);
            }
        }
    }

    #[inline(never)]
    fn ask(&mut self, app: Module) {
        self.press.to = 0.0;
        self.services.act(Haptic::Bump);
        self.ringing.close();
        if self.front != app || self.view() != View::App {
            self.open(app);
        }
        self.apps.get(app).hold(true, &mut self.services);
    }

    fn up(&mut self) {
        let Some(Hand { touch, grip, late, turned, .. }) = self.hand.take() else { return };
        self.press.to = 0.0;
        let (x, y) = touch.at;
        match grip {
            Grip::Home if turned => self.open(self.launcher.selected(&self.services)),
            Grip::Undecided if self.services.ring.is_some() => {
                self.stopped_at = Some(self.now);
                self.answer(stage::on_button(x, y, &stage::ANSWERS));
            }
            Grip::Undecided if late => {
                if self.answered() && !self.just_stopped() {
                    self.ringing.close();
                }
            }
            Grip::Undecided => self.tap(x, y),
            Grip::Loose if late || self.services.ring.is_some() || self.idle.is_on() => {}
            Grip::Loose => {
                let Some(swipe) = touch.swipe(self.now) else { return };
                if self.sheet.page().is_some() || self.timer.drawer.is_open() {
                    if swipe == Swipe::Right {
                        self.sheet.drawer.close();
                        self.timer.close();
                    }
                } else {
                    self.apps.get(self.front).swipe(swipe, &mut self.services);
                }
            }
            Grip::Held => self.apps.get(self.front).hold(false, &mut self.services),
            Grip::Kept => {}
            // Only just picked up, it waits for a turn or a finger.
            Grip::Carry if touch.still && !turned => self.launcher.leave(),
            _ => {
                let (vx, vy) = touch.speed(self.now);
                self.let_go(grip, vx, vy);
            }
        }
    }

    /// Someone tapped what rings. Whoever's still asleep doesn't aim: next to the
    /// buttons an alarm only snoozes, while a timer is done.
    fn answer(&mut self, button: Option<Button>) {
        let loud = self.services.is_loud();
        let wakes = loud && self.ringing.what == Rings::Alarm;
        let snoozes = if wakes { button != Some(stage::RIGHT) } else { loud && button == Some(stage::LEFT) };
        if loud {
            self.ringing.answered(snoozes);
        }
        if !snoozes {
            return self.services.hush();
        }
        self.services.snooze();
        if let Some(app) = self.services.modules.acting_as(Role::Alarm).filter(|_| wakes && !self.setup.is_on()) {
            // It says until when.
            self.open(app);
            self.apps.get(app).enter(true, &mut self.services);
        }
    }

    pub(crate) fn let_go(&mut self, grip: Grip, vx: f32, vy: f32) {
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
            Grip::List => {
                if let Some((rows, count)) = self.apps.get(self.front).list(&self.services) {
                    rows.drop(vy, count);
                }
            }
            Grip::Launcher => self.launcher.drop(vx, &self.services),
            Grip::Carry => self.launcher.put_down(),
            _ => {}
        }
    }

    fn tap(&mut self, x: i32, y: i32) {
        let bar = self.apps.get(self.front).bar_at(&self.services);
        if self.launcher.carries() {
            self.launcher.put_down();
        } else if self.launcher.is_open() && stage::on_pill(x, y) {
            match self.playing() {
                Some(app) => self.open(app),
                None => self.services.go = Some(Place::Networks),
            }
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
        } else if self.services.offline().is_some() && self.front.manifest().shows.is_some() && !self.services.playback.shows() && stage::beside(x, y).is_none() {
            self.services.go = Some(Place::Networks);
        } else {
            self.apps.get(self.front).tap(x, y, &mut self.services);
        }
        self.services.act(Haptic::Click);
    }
}
