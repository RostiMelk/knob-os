use gfx::{List, Rect, W};

use crate::anim::Step;
use crate::drawer::Drawer;
use crate::host::Order;
use crate::services::Services;
use crate::stage::{self, Row, Rows, Waits};
use crate::text::Str;
use crate::WHITE;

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
    pub drawer: Drawer,
    page: Page,
    rows: Rows,
    /// How far the list was scrolled when a finger took hold of it.
    scrolled: f32,
    /// They tried to take away the only speaker.
    refused: bool,
    /// For songs, and their covers.
    waits: Waits,
}

impl Sheet {
    pub const fn new() -> Sheet {
        Sheet { drawer: Drawer::from_bottom(), page: Page::Speakers, rows: Rows::new(122, 3), scrolled: 0.0, refused: false, waits: Waits::new() }
    }

    /// What's on it, while it's open.
    pub fn page(&self) -> Option<Page> {
        self.drawer.is_open().then_some(self.page)
    }

    pub fn open(&mut self, page: Page, s: &mut Services) {
        self.page = page;
        self.refused = false;
        let first = match page {
            Page::Speakers => s.playback.group.trailing_zeros() as usize,
            Page::Songs => s.queue.at,
        };
        self.rows.jump(first.min(page.count(s).max(1) - 1));
        if page == Page::Songs {
            s.show_songs(first, true);
        }
        self.drawer.open();
    }

    pub fn grab(&mut self, s: &Services) {
        self.drawer.grab();
        self.scrolled = self.rows.scroll(self.page.count(s));
    }

    /// A finger moves the list while it's open and there's more of it.
    fn scrolls(&self, count: usize) -> bool {
        self.drawer.grabbed_open() && self.rows.longer(count)
    }

    pub fn pull(&mut self, dy: i32, s: &Services) {
        let count = self.page.count(s);
        let dy = if self.scrolls(count) { self.rows.drag(self.scrolled, dy, count) } else { dy };
        self.drawer.pull(dy);
    }

    /// `speed` in px per second, down positive.
    pub fn drop(&mut self, speed: f32, s: &Services) {
        let count = self.page.count(s);
        if self.scrolls(count) && self.drawer.is_out() {
            self.rows.drop(speed, count);
        } else {
            self.drawer.drop(speed);
        }
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        self.rows.turn(by, self.page.count(s), s);
    }

    pub fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let Some(row) = self.rows.tap(y, self.page.count(s)) else {
            if stage::BACK.holds(x, y) {
                self.drawer.close();
            }
            return;
        };
        match self.page {
            Page::Speakers => {
                let group = s.playback.group ^ 1 << row;
                self.refused = group == 0;
                if !self.refused {
                    s.playback.group = group;
                    s.act(Order::Group(group));
                }
            }
            Page::Songs => {
                s.play_song(row);
                self.drawer.close();
            }
        }
    }

    pub fn tick(&mut self, by: Step, glass: bool, s: &mut Services) -> bool {
        if self.page() == Some(Page::Songs) {
            if s.queue.of == 0 {
                // From here on, only someone's phone knows what's next.
                self.drawer.close();
            } else {
                s.show_songs(self.rows.at(), false);
            }
        }
        if !self.drawer.is_visible() {
            return self.drawer.tick(by, glass);
        }
        let bare = |i: &usize| s.queue.song(*i).is_none_or(|song| song.cover.is_none());
        let first = self.rows.scroll(s.queue.of) as usize;
        let on = (first..s.queue.of.min(first + 4)).find(bare).filter(|_| self.page == Page::Songs);
        self.drawer.tick(by, glass) | self.rows.tick(by) | self.waits.tick(on, by, s.now())
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        self.drawer.draw(l, |l| {
            l.round(Rect::sized(W / 2 - 18, 14, 36, 5), 2, WHITE, 11);
            let count = self.page.count(s);
            match self.page {
                Page::Speakers => {
                    stage::heading(l, "Speakers", if self.refused { "Add another one first" } else { "Tap to add or remove" });
                    self.rows.draw(l, count, |i| Row::new(s.playback.rooms[i].as_str()).chosen(s.playback.group >> i & 1 == 1));
                }
                Page::Songs => {
                    stage::heading(l, "Songs", stage::place(self.rows.at(), count).as_str());
                    self.rows.draw(l, count, |i| {
                        let (name, by, cover) = s.queue.song(i).map_or(("", "", None), |x| (x.title.as_str(), x.by.as_str(), x.cover));
                        Row::new(name).about(Str::from(by)).cover(cover.map(|c| c.small).ok_or(self.waits.blank)).playing(i == s.queue.at)
                    });
                }
            }
            stage::back(l);
        });
    }
}
