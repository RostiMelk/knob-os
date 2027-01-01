use gfx::{List, Rect, W};

use crate::anim::{Spring, Step};
use crate::drawer::Drawer;
use crate::host::{MAX_ROOMS, Order};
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
    /// The checks of the speakers.
    checks: [Spring; MAX_ROOMS],
    /// The one that changed last pushes the others away, and light runs through
    /// it, 0..=1.
    last: usize,
    push: Spring,
    wave: f32,
    /// For songs, and their covers.
    waits: Waits,
}

impl Sheet {
    pub const fn new() -> Sheet {
        Sheet { drawer: Drawer::from_bottom(), page: Page::Speakers, rows: Rows::new(122, 3), scrolled: 0.0, refused: false, checks: [Spring::bouncy(0.0, 15.0, 0.42); MAX_ROOMS], last: 0, push: Spring::bouncy(0.0, 16.0, 0.5), wave: 1.0, waits: Waits::new() }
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
        for (i, check) in self.checks.iter_mut().enumerate() {
            check.jump((s.playback.group >> i & 1) as f32);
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
                    let joins = group >> row & 1 == 1;
                    self.last = row;
                    self.push.speed = if joins { 230.0 } else { -160.0 };
                    if joins {
                        self.wave = 0.0;
                    }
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
        let mut busy = self.push.step(by) | (self.wave < 1.0);
        self.wave = if by.calm { 1.0 } else { (self.wave + by.ms as f32 / 620.0).min(1.0) };
        for (i, check) in self.checks.iter_mut().enumerate() {
            check.to = (s.playback.group >> i & 1) as f32;
            busy |= check.step(by);
        }
        busy | self.drawer.tick(by, glass) | self.rows.tick(by) | self.waits.tick(on, by, s.now())
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        self.drawer.draw(l, |l| {
            l.round(Rect::sized(W / 2 - 18, 14, 36, 5), 2, WHITE, 11);
            let count = self.page.count(s);
            match self.page {
                Page::Speakers => {
                    stage::heading(l, "Speakers", if self.refused { "Add another one first" } else { "Tap to add or remove" });
                    self.rows.draw(l, count, |i| {
                        let aside = (i as i32 - self.last as i32).signum() as f32 * self.push.at;
                        Row::new(s.playback.rooms[i].as_str()).choosing(self.checks[i].at).aside(aside as i32).wave(if i == self.last { self.wave } else { 1.0 })
                    });
                }
                Page::Songs => {
                    stage::heading(l, "Songs", stage::place(self.rows.at(), count).as_str());
                    self.rows.draw(l, count, |i| {
                        let (name, by, cover) = s.queue.song(i).map_or(("", "", None), |x| (x.title.as_str(), x.by.as_str(), x.cover));
                        Row::new(name).about(Str::from(by)).cover(cover.map(|c| c.small).ok_or(self.waits.blank)).playing(i == s.queue.at)
                    });
                }
            }
            stage::back(l, s);
        });
    }
}
