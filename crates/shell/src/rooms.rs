use gfx::{H, List, Rect, W};

use crate::anim::{Spring, stretch};
use crate::app::Ability;
use crate::services::{Action, Services};
use crate::stage::{self, End, Row, Rows};
use crate::{FLICK, LIGHT, WHITE};

const HEIGHT: f32 = H as f32;

/// Which speakers play. Slides over any app once something installed can
/// play streams.
pub struct Rooms {
    shown: Spring,
    rows: Rows,
    /// `shown` when a finger took hold of it.
    grabbed: f32,
    /// How far the list was scrolled then.
    scrolled: f32,
    visible: bool,
}

impl Rooms {
    pub const fn new() -> Rooms {
        Rooms { shown: Spring::new(0.0, 21.0), rows: Rows::new(122, 3), grabbed: 0.0, scrolled: 0.0, visible: false }
    }

    pub fn is_open(&self) -> bool {
        self.shown.to > 0.5
    }

    pub fn available(&self, s: &Services) -> bool {
        s.playback.room_count > 0 && s.modules.offers(Ability::Streams)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Closed, but a finger could pull it up.
    pub fn could_open(&self, s: &Services) -> bool {
        !self.visible && self.available(s)
    }

    /// Opening, once its glass is ready.
    pub fn waits(&self) -> bool {
        !self.visible && (self.shown.to > 0.0 || self.shown.at > 0.0)
    }

    pub fn open(&mut self, s: &Services) {
        self.grab(s);
        self.shown.to = 1.0;
    }

    pub fn close(&mut self) {
        self.shown.to = 0.0;
    }

    pub fn grab(&mut self, s: &Services) {
        self.grabbed = self.shown.at;
        if self.shown.at < 0.01 {
            let first = s.playback.group.trailing_zeros() as usize;
            self.rows.jump(first.min(s.playback.room_count - 1));
        }
        self.scrolled = self.rows.scroll(s.playback.room_count);
    }

    /// Moves the list while it's open and there's more of it, else the sheet.
    pub fn pull(&mut self, dy: i32, s: &Services) {
        let count = s.playback.room_count;
        let dy = if self.grabbed > 0.5 && self.rows.longer(count) {
            self.rows.drag(self.scrolled, dy, count)
        } else {
            dy
        };
        let at = self.grabbed - dy as f32 / HEIGHT;
        self.shown.jump(if at > 1.0 { 1.0 + stretch(at - 1.0, 0.2) } else { at.max(0.0) });
    }

    /// `speed` in px per second, down positive.
    pub fn drop(&mut self, speed: f32, s: &Services) {
        let count = s.playback.room_count;
        if self.grabbed > 0.5 && self.rows.longer(count) && self.shown.at >= 1.0 {
            return self.rows.drop(speed, count);
        }
        let was_open = self.grabbed > 0.5;
        // A flick decides by itself. Let go gently, it has to have come a third
        // of the way, about as far as a thumb gets on this screen.
        let open = if speed.abs() > FLICK {
            speed < 0.0
        } else {
            was_open != ((self.shown.at - self.grabbed).abs() > 0.33)
        };
        self.shown.to = open as i32 as f32;
        self.shown.speed = -speed / HEIGHT;
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        self.rows.turn(by, s.playback.room_count, s);
    }

    pub fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if stage::BACK.holds(x, y) {
            return self.close();
        }
        let Some(room) = self.rows.tap(y, s.playback.room_count) else { return };
        let group = s.playback.group ^ 1 << room;
        // Something has to play; the last room stays.
        if group != 0 {
            s.playback.group = group;
            s.act(Action::Group(group));
        }
    }

    pub fn tick(&mut self, dt: u32, glass: bool) -> bool {
        if self.waits() && !glass {
            return true;
        }
        let busy = self.shown.step(dt) | (self.shown.at > 0.0 && self.rows.tick(dt));
        self.visible = self.shown.at >= 0.004;
        busy
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        if !self.visible {
            return;
        }
        let top = ((1.0 - self.shown.at) * HEIGHT) as i32;
        l.frost(top, stage::SHEET_RADIUS, LIGHT);
        l.offset.1 = top;
        l.round(Rect::sized(W / 2 - 18, 14, 36, 5), 2, WHITE, 11);
        stage::heading(l, "Speakers", "Tap to add or remove");
        self.rows.draw(l, s.playback.room_count, |i| Row {
            icon: "",
            name: s.playback.rooms[i].as_str(),
            end: End::Chosen(s.playback.group >> i & 1 == 1),
        });
        stage::back(l);
        l.offset.1 = 0;
    }
}
