//! The screen: the app in front, and what goes around and over it.

use gfx::{List, Rect, W, Zoom, mix};

use crate::anim::fade;
use crate::hand::Grip;
use crate::services::{Ring, Rings};
use crate::{BLACK, Shell, WHITE, assets, stage};

impl Shell {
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
            if let Some(ring) = s.ring.as_ref().filter(|r| r.missed) {
                return draw_missed(l, ring);
            }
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

/// It rang, and nobody came.
fn draw_missed(l: &mut List, ring: &Ring) {
    stage::ticks(l, 0.0, stage::ORANGE, 32);
    stage::line(l, 108, assets::TEXT_16, if ring.what == Rings::Alarm { "Missed alarm" } else { "Timer ended" }, stage::ORANGE, 32);
    match ring.at {
        Some(at) => stage::hours(l, stage::CLOCK_Y, at, [32, 32]),
        None => stage::clock(l, stage::CLOCK_Y, 0),
    }
    stage::MIDDLE.draw(l, "", "OK", None);
}
