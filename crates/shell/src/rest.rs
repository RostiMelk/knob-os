//! What happens when nobody does anything: which app comes to the front, when
//! the clock comes up, and how bright the screen is.

use crate::Shell;
use crate::anim::Step;
use crate::app::Stays;
use crate::host::{State, Watch};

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

impl Shell {
    /// Nobody has touched it for so long that they're done with it.
    pub(crate) fn left(&mut self) -> bool {
        let stays = self.apps.get(self.front).stays(&self.services);
        // A phone takes both hands, and a while.
        let patience = self.services.rest_ms().max(if stays == Stays::Long { PATIENT_MS } else { 0 });
        self.hand.is_none() && self.now.wrapping_sub(self.used_at) > patience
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
        let rests = may && (self.idle.is_on() || left && !covered && !s.ring.is_some() && self.now.wrapping_sub(s.playback.quiet_since) > quiet);
        let covered = covered || self.hand.is_some();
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
        let lit = !left || s.timer.running || s.is_loud() || self.setup.is_on();
        let bright = s.preferences.light as f32;
        self.light.to = if lit { bright } else { DIM.min(bright * DIM_SHARE) };
        // There at once for a hand, and off again unnoticed.
        self.light.rate = if lit { 30.0 } else { 5.0 };
        self.light.step(by) | self.idle.tick(by, rests, covered, &self.services)
    }
}
