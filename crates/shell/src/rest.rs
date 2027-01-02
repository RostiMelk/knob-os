//! What happens when nobody does anything: which app comes to the front, when
//! the clock comes up, and how bright the screen is.

use crate::{Shell, Why};
use crate::anim::Step;
use crate::app::Stays;
use crate::app::{Module, Role};
use crate::host::{Action, Power, Preferences, Setback, State, Watch};
use crate::services::Talk;

/// The clock leaves at least this long for something that was paused, which they
/// may be coming back to.
const PAUSED_MS: u32 = 60_000;
/// A phone takes both hands, and a while.
const PATIENT_MS: u32 = 180_000;
/// Whoever has been gone for this long isn't about to come back.
const GONE_MS: u32 = 600_000;
/// An update takes a minute or two, and the network has to be back after it.
const ALARM_MS: u32 = 900_000;
/// In percent: it takes its time with the radio on.
const CHARGED: u8 = 50;
/// When music starts elsewhere, they may just be doing something else here.
const START_MS: u32 = 5000;
/// How much of its light the screen keeps with nobody there, and the least that
/// can be, in percent: below that there's nothing to read.
const DIM_SHARE: f32 = 0.3;
const DIMMEST: f32 = 5.0;

impl Shell {
    /// For as long as there's something to see, nobody has left. That's counted
    /// from when it's over, so they also see how it went.
    pub(crate) fn watch(&mut self) {
        let stays = if self.services.covered { Stays::Briefly } else { self.apps.get(self.front).stays(&self.services) };
        let patient = stays == Stays::Long && self.now.wrapping_sub(self.used_at) < PATIENT_MS;
        if patient || stays == Stays::On || self.services.system.progress.is_some() {
            self.seen_at = self.now;
        }
    }

    /// Someone looks at it, without a hand on it.
    pub fn look(&mut self) {
        self.used_at = self.now;
    }

    /// Nobody has touched it for so long that they're done with it.
    pub(crate) fn left(&self) -> bool {
        let rest = self.services.rest_ms();
        self.hand.is_none() && self.now.wrapping_sub(self.used_at) > rest && self.now.wrapping_sub(self.seen_at) > rest
    }

    pub(crate) fn covered(&self) -> bool {
        !self.launcher.is_gone() || self.sheet.drawer.is_visible() || self.timer.drawer.is_visible() || self.ringing.drawer.is_visible()
    }

    /// What plays decides which app is in front, unless someone is using
    /// another one.
    pub(crate) fn follow(&mut self) {
        let s = &self.services;
        let resting = self.idle.is_on();
        let Some(app) = self.playing() else { return };
        if self.wanted && resting && !self.called {
            return;
        }
        // Started without it, and it turns out to be on.
        let late = !self.met && self.launcher.is_open();
        if app == self.front && !resting && !late {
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
        self.go(app, Why::Fits);
    }

    /// As if they had left long ago.
    #[inline(never)]
    pub(crate) fn stay_dark(&mut self) {
        self.used_at = self.now.wrapping_sub(GONE_MS);
        self.seen_at = self.used_at;
        self.services.playback.quiet_since = self.used_at;
        (self.dark, self.hinted) = (true, true);
        self.light.jump(0.0);
    }

    /// Once, to whoever comes back first.
    pub(crate) fn say_updated(&mut self) {
        if self.services.system.updated {
            self.open(Module::Settings);
            self.services.system.updated = false;
        }
    }

    /// Where they are, for after a restart. Settings are for something else each
    /// time, and the assistant is only there for a moment.
    #[inline(never)]
    pub(crate) fn remember(&mut self) {
        let away = self.launcher.is_open() || self.home;
        let starts = self.boot.is_visible() || self.setup.is_on() || self.dark;
        let moment = !away && self.services.modules.acting_as(Role::Assistant) == Some(self.front);
        if starts || moment || self.hand.is_some() {
            return;
        }
        let here = Some(self.front).filter(|app| *app != Module::Settings && app.manifest().role != Some(Role::Assistant));
        let was = &self.services.preferences;
        let (app, home) = (here.or(was.app), away || here.is_none());
        if (app, home) != (was.app, was.home) {
            self.services.prefer(Preferences { app, home, ..*was });
        }
    }

    /// Lets a newer version install itself for as long as nobody would notice.
    #[inline(never)]
    pub(crate) fn may_update(&mut self) {
        let s = &self.services;
        let wanted = s.preferences.updates && !s.system.update.is_empty() && s.system.progress.is_none() && s.system.setback != Some(Setback::Undone);
        let gone = self.idle.is_on() && self.hand.is_none() && self.now.wrapping_sub(self.used_at) >= GONE_MS;
        let quiet = !s.playback.state.is_on() && !s.timer.running && s.ring.is_none() && s.assistant.talk == Talk::Idle;
        let lasts = !matches!(s.system.power, Power::Battery(left) if left < CHARGED);
        let may = wanted && gone && quiet && lasts && s.next_alarm().is_none_or(|ms| ms > ALARM_MS);
        if may != self.unattended {
            self.unattended = may;
            self.services.act(Action::Unattended(may));
        }
    }

    /// Puts the clock up when nobody has been there for a while, and takes it
    /// away again.
    pub(crate) fn rest(&mut self, by: Step) -> bool {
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
        let covered = self.covered();
        self.wanted &= self.idle.is_on();
        let may = s.clock.is_some() && !self.setup.is_on() && (self.wanted || !s.playback.shows() && stays != Stays::On);
        let quiet = s.rest_ms().max(if s.playback.state == State::Paused { PAUSED_MS } else { 0 });
        let back = self.to_rest.take();
        let rests = may && (self.idle.is_on() || back.is_some() || left && !covered && !s.ring.is_some() && self.now.wrapping_sub(s.playback.quiet_since) > quiet);
        let covered = covered || self.hand.is_some();
        if rests && let Some(home) = back {
            self.home = home;
        }
        // A launcher that's all there has taken its place.
        if self.launcher.is_open() && self.hand.is_none() && self.launcher.away() > 0.95 {
            self.idle.vanish();
        }
        if rests && s.preferences.watch == Watch::Glance {
            for app in s.modules.shown().iter() {
                self.apps.get(app).glance(&mut self.services);
            }
        }
        let s = &self.services;
        self.dark &= left && !self.idle.is_on() && s.ring.is_none() && !s.playback.shows();
        let lit = !left || s.timer.running || s.is_loud() || self.setup.is_on();
        let bright = s.preferences.light as f32;
        self.light.to = if self.dark { 0.0 } else if lit { bright } else { (bright * DIM_SHARE).max(DIMMEST) };
        // There at once for a hand, and off again unnoticed.
        self.light.rate = if lit { 30.0 } else { 5.0 };
        self.light.step(by) | self.idle.tick(by, rests, covered, &self.services)
    }
}
