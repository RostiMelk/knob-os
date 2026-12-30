use gfx::{H, List, Rect, W};

use crate::anim::{Spring, stretch};
use crate::services::{Action, Services};
use crate::stage::{self, End, Row, Rows};
use crate::{FLICK, LIGHT, WHITE};

const HEIGHT: f32 = H as f32;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    /// Which ones play.
    Speakers,
    /// Those lined up, to go straight to one.
    Songs,
}

impl Page {
    fn count(self, s: &Services) -> usize {
        match self {
            Page::Speakers => s.playback.room_count,
            Page::Songs => s.queue.of,
        }
    }
}

/// A list that slides over any app.
pub struct Sheet {
    page: Page,
    shown: Spring,
    rows: Rows,
    /// `shown` when a finger took hold of it.
    grabbed: f32,
    /// How far the list was scrolled then.
    scrolled: f32,
    visible: bool,
}

impl Sheet {
    pub const fn new() -> Sheet {
        Sheet { page: Page::Speakers, shown: Spring::new(0.0, 21.0), rows: Rows::new(122, 3), grabbed: 0.0, scrolled: 0.0, visible: false }
    }

    /// What's on it, while it's open.
    pub fn page(&self) -> Option<Page> {
        (self.shown.to > 0.5).then_some(self.page)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Opening, once its glass is ready.
    pub fn waits(&self) -> bool {
        !self.visible && (self.shown.to > 0.0 || self.shown.at > 0.0)
    }

    pub fn open(&mut self, page: Page, s: &mut Services) {
        self.page = page;
        let first = match page {
            Page::Speakers => s.playback.group.trailing_zeros() as usize,
            Page::Songs => s.queue.at,
        };
        self.rows.jump(first.min(page.count(s).max(1) - 1));
        if page == Page::Songs {
            s.show_songs(first, true);
        }
        self.shown.to = 1.0;
    }

    pub fn close(&mut self) {
        self.shown.to = 0.0;
    }

    pub fn grab(&mut self, s: &Services) {
        self.grabbed = self.shown.at;
        self.scrolled = self.rows.scroll(self.page.count(s));
    }

    /// Moves the list while it's open and there's more of it, else the sheet.
    pub fn pull(&mut self, dy: i32, s: &Services) {
        let count = self.page.count(s);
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
        let count = self.page.count(s);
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
        self.rows.turn(by, self.page.count(s), s);
    }

    pub fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if stage::BACK.holds(x, y) {
            return self.close();
        }
        let Some(row) = self.rows.tap(y, self.page.count(s)) else { return };
        match self.page {
            Page::Speakers => {
                let group = s.playback.group ^ 1 << row;
                // Something has to play; the last room stays.
                if group != 0 {
                    s.playback.group = group;
                    s.act(Action::Group(group));
                }
            }
            Page::Songs => {
                s.play_song(row);
                self.close();
            }
        }
    }

    pub fn tick(&mut self, dt: u32, glass: bool, s: &mut Services) -> bool {
        if self.waits() && !glass {
            return true;
        }
        let busy = self.shown.step(dt) | (self.shown.at > 0.0 && self.rows.tick(dt));
        self.visible = self.shown.at >= 0.004;
        if self.page() == Some(Page::Songs) {
            s.show_songs(self.rows.at(), false);
        }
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
        let count = self.page.count(s);
        match self.page {
            Page::Speakers => {
                stage::heading(l, "Speakers", "Tap to add or remove");
                self.rows.draw(l, count, |i| Row {
                    icon: "",
                    name: s.playback.rooms[i].as_str(),
                    end: End::Chosen(s.playback.group >> i & 1 == 1),
                });
            }
            Page::Songs => {
                stage::heading(l, "Songs", stage::place(self.rows.at(), count).as_str());
                self.rows.draw(l, count, |i| {
                    let (name, by, cover) = s.queue.song(i).map_or(("", "", None), |x| (x.title.as_str(), x.by.as_str(), x.cover));
                    Row { icon: "", name, end: End::Song { by, cover: cover.map(|c| c.small), on: i == s.queue.at } }
                });
            }
        }
        stage::back(l);
        l.offset.1 = 0;
    }
}
