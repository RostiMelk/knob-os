//! The timer, the alarms and what happens when they go off.

use super::Services;
use crate::alarms;
use crate::app::{Ability, Role};
use crate::host::*;

const BUZZ_MS: u32 = 2000;
/// Then nobody is there.
const GIVE_UP_MS: u32 = 10 * 60_000;
/// How long a timer that was snoozed gets.
const SNOOZE_MS: u32 = 5 * 60_000;

pub struct Timer {
    /// Milliseconds.
    pub total: u32,
    pub left: u32,
    pub running: bool,
}

impl Timer {
    pub fn dismiss(&mut self) {
        self.running = false;
        self.left = 0;
    }

    /// Rounded up, so it starts on the number you set and rings at zero.
    pub fn seconds_left(&self) -> u32 {
        self.left.div_ceil(1000)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rings {
    Timer,
    Alarm,
}

/// Something is ringing, over whatever else there is.
pub struct Ring {
    pub what: Rings,
    pub since: u32,
    /// It rings here only: no speaker does.
    pub unheard: bool,
    /// The minute of the day it began, if anyone knew.
    pub at: Option<u16>,
    /// Nobody answered. It's quiet now, and only says so.
    pub missed: bool,
    buzzed_at: u32,
    sounded_at: u32,
}

impl Services {
    /// How long until an alarm rings, or rings again.
    pub fn next_alarm(&self) -> Option<u32> {
        self.modules.acting_as(Role::Alarm)?;
        self.alarms.snoozed(self.now).or_else(|| alarms::next(&self.preferences.alarms, self.week()?))
    }

    /// The timer, the alarms, and what rings already.
    pub(super) fn count_down(&mut self, now: u32, dt: u32) {
        let t = &mut self.timer;
        if t.running {
            t.left = t.left.saturating_sub(dt);
            if t.left == 0 {
                t.running = false;
                self.rings(Rings::Timer);
            }
        }
        if self.modules.acting_as(Role::Alarm).is_some() {
            let mut preferences = self.preferences;
            if self.alarms.due(self.week(), now, &mut preferences.alarms) {
                self.prefer(preferences);
                self.rings(Rings::Alarm);
            }
        }
        if let Some(ring) = self.ring.as_mut().filter(|r| !r.missed) {
            let again = now.wrapping_sub(ring.sounded_at) >= RING_MS && !ring.unheard;
            if now.wrapping_sub(ring.since) >= GIVE_UP_MS {
                ring.missed = true;
                self.act(Order::Hush);
            } else if now.wrapping_sub(ring.buzzed_at) >= BUZZ_MS {
                ring.buzzed_at = now;
                if again {
                    ring.sounded_at = now;
                    self.act(Order::Ring);
                }
                self.act(Haptic::Alarm);
            }
        }
    }

    /// Whether a speaker would.
    pub fn can_ring(&self) -> bool {
        self.modules.offers(Ability::Speakers) && self.playback.group != 0
    }

    fn rings(&mut self, what: Rings) {
        let (now, unheard) = (self.now, !self.can_ring());
        let at = self.time().map(|t| (t / 60_000) as u16);
        self.ring = Some(Ring { what, since: now, unheard, at, missed: false, buzzed_at: now, sounded_at: now });
        self.act(Haptic::Alarm);
        if !unheard {
            self.act(Order::Ring);
        }
    }

    pub fn start_timer(&mut self, ms: u32) {
        if self.ring.is_some() {
            self.hush();
        }
        (self.timer.total, self.timer.left, self.timer.running) = (ms, ms, true);
    }

    /// Someone answered what rings.
    pub fn hush(&mut self) {
        if self.ring.take().is_none_or(|r| !r.missed) {
            self.act(Order::Hush);
        }
    }

    /// Something rings, and can be heard.
    pub fn is_loud(&self) -> bool {
        self.ring.as_ref().is_some_and(|r| !r.missed)
    }

    /// They want to hear it again in a while.
    pub fn snooze(&mut self) {
        match self.ring.as_ref().map(|r| r.what) {
            Some(Rings::Timer) => self.start_timer(SNOOZE_MS),
            Some(Rings::Alarm) => {
                self.hush();
                self.alarms.snooze(self.now);
            }
            None => {}
        }
    }
}
