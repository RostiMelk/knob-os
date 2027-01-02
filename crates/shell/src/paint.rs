//! The screen: the app in front, and what goes around and over it.

use gfx::{List, Rect, W, Zoom, mix, rgb};

use crate::ground::Ground;
use crate::hand::Grip;
use crate::launcher::icon;
use crate::{BLACK, Shell, assets, stage};

impl Shell {
    pub fn draw(&mut self, l: &mut List) {
        if self.boot.is_visible() {
            self.backdrop.now().draw(l);
            self.boot.draw(l);
            return self.ringing.draw(l, &self.services);
        }
        if self.setup.is_on() {
            self.backdrop.now().draw(l);
            self.setup.draw(l, &self.services);
            if self.ringing.drawer.waits() {
                l.prepare_glass(true);
            }
            return self.ringing.draw(l, &self.services);
        }
        let ground = self.backdrop.now();
        let color = ground.color();
        let card = self.launcher.card(self.front, &self.services);
        if self.launcher.is_gone() {
            ground.draw(l);
            self.draw_app(l, self.rise.at);
        } else {
            let around = mix(color, BLACK, (self.launcher.dark() * 32.0) as u32);
            l.fill(Rect::SCREEN, around, 32);
            if let Some(light) = self.launcher.light(around, &self.services) {
                l.spot(light);
            }
            if card.is_none() && self.idle.app().0 < 1.0 {
                // The clock they woke it from.
                self.draw_idle(l, 1.0);
            }
            let selected = self.launcher.selected(&self.services);
            let status = self.apps.get(selected).status(&self.services);
            let (apps, services) = (&mut self.apps, &self.services);
            self.launcher.draw(l, services, self.front, status.as_str(), around, &mut |app, l| apps.get(app).live(l, services));
            if let Some(card) = card {
                let size = card.zoom.size * W / 16;
                if card.icon < 1.0 {
                    let away = self.launcher.away();
                    // Lighter as soon as it's off the glass.
                    let ground = match ground {
                        Ground::Plain(color) => Ground::Plain(mix(color, rgb(self.front.tint().light), (away * 16.0).min(3.0) as u32)),
                        lit => lit,
                    };
                    ground.draw_icon(l, card.zoom.x, card.zoom.y, size);
                    l.zoom = card.zoom;
                    self.draw_app(l, card.app);
                    l.zoom = Zoom::NONE;
                }
                if card.icon > 0.0 {
                    let (apps, services) = (&mut self.apps, &self.services);
                    let live = &mut |app, l: &mut List| apps.get(app).live(l, services);
                    l.alpha = (card.icon * 32.0) as u8;
                    icon(l, (card.zoom.x, card.zoom.y), size as f32 / 16.0, self.front, live);
                    l.alpha = 32;
                }
            }
        }

        self.sheet.draw(l, &self.services);
        if let Some(timer) = self.timer_app() {
            let app = self.apps.get(timer);
            self.timer.draw(l, |l| app.draw(l, &self.services));
        }
        let can_time = self.timer_app().is_some();
        let timer = &self.services.timer;
        let waits = self.ringing.drawer.waits() || self.sheet.drawer.waits() || self.timer.drawer.waits();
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
        self.ringing.draw(l, &self.services);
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
        let bar = app.bar_at(&self.services);
        if app.plays(&self.services) {
            if self.services.has_rooms() {
                let label = self.services.group_label(stage::PILL_TEXT);
                stage::pill(l, assets::SPEAKER, label.as_str());
            }
            self.dial.draw(l, self.tint());
        }
        stage::bar(l, bar, self.bar.at, self.launcher.pulled());
        l.alpha = 32;
        l.offset.1 = 0;
    }
}
