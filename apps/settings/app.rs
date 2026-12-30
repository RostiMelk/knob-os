use gfx::{List, W};

use crate::app::App;
use crate::services::{Action, Place, Services};
use crate::stage::{self, End, Row, Rows};
use crate::text::Str;
use crate::{Swipe, WHITE, assets};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const ROWS: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    List,
    /// There's an update; it asks first.
    Offer,
    Update,
}

pub struct AppMain {
    page: Page,
    rows: Rows,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { page: Page::List, rows: Rows::new(102, ROWS) }
    }

    fn row(i: usize, s: &Services) -> Row<'static> {
        let (icon, name, line) = match i {
            0 => {
                let name = s.system.wifi.as_str();
                (assets::WIFI, "Wi-Fi", Str::from(if name.is_empty() { "Not connected" } else { name }))
            }
            1 if s.system.update.is_empty() => (assets::DOWNLOAD, "Software", Str::from("Up to date")),
            1 => {
                let mut value = Str::from(s.system.update.as_str());
                if let Some(percent) = s.system.progress {
                    value.clear();
                    value.number(percent as u32);
                    value.push("%");
                }
                (assets::DOWNLOAD, "Update", value)
            }
            2 => (assets::MOTION, "Motion", Str::from(if s.system.calm { "Reduced" } else { "Full" })),
            _ => {
                (assets::HOUSE, "Version", Str::from(VERSION))
            }
        };
        Row { icon, name, end: End::Value(line) }
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.page = Page::List;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if self.page == Page::List {
            self.rows.turn(by, ROWS, s);
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let row = match self.page {
            Page::List => match self.rows.tap(y, ROWS) {
                Some(row) => row,
                None => return,
            },
            _ => 0,
        };
        self.page = match (self.page, row) {
            (Page::List, 0) => {
                s.go = Some(Place::Networks);
                Page::List
            }
            (Page::List, 1) if s.system.progress.is_some() => Page::Update,
            (Page::List, 1) if !s.system.update.is_empty() => Page::Offer,
            (Page::Offer, _) if !stage::LEFT.holds(x, y) && !stage::RIGHT.holds(x, y) => Page::Offer,
            (Page::Offer, _) if stage::RIGHT.holds(x, y) => {
                s.system.progress = Some(0);
                s.act(Action::Update);
                Page::Update
            }
            (Page::List, 2) => {
                s.system.calm ^= true;
                Page::List
            }
            (Page::Update, _) => Page::Update,
            _ => Page::List,
        };
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if self.page == Page::Update { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn swipe(&mut self, to: Swipe, _s: &mut Services) -> bool {
        let back = self.page == Page::Offer && to == Swipe::Right;
        if back {
            self.page = Page::List;
        }
        back || self.page == Page::Update
    }

    fn status(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        match s.system.progress {
            Some(100) => out.push("Restarting"),
            Some(percent) => {
                out.push("Updating, ");
                out.number(percent as u32);
                out.push("%");
            }
            None if !s.system.update.is_empty() => out.push("Update ready"),
            None => {}
        }
        out
    }

    fn tick(&mut self, dt: u32, _s: &mut Services) -> bool {
        self.rows.tick(dt)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        match self.page {
            Page::List => {
                stage::line(l, 46, assets::TEXT_22, "Settings", WHITE, 32);
                self.rows.draw(l, ROWS, |i| AppMain::row(i, s));
            }
            Page::Offer => {
                stage::icon(l, W / 2, 84, assets::ICONS_38, assets::DOWNLOAD, WHITE, 32);
                let mut title = Str::<32>::from("Version ");
                title.push(s.system.update.as_str());
                stage::note(l, 132, title.as_str(), ["Keep the knob plugged in", "until it has restarted"]);
                stage::LEFT.draw(l, "", "Later", None);
                stage::RIGHT.draw(l, "", "Update", Some(stage::GREEN));
            }
            Page::Update => {
                let percent = s.system.progress.unwrap_or(0) as u32;
                stage::ticks(l, percent as f32 * 0.6, stage::GREEN, 32);
                let mut n = Str::<8>::new();
                n.number(percent);
                n.push("%");
                stage::line(l, stage::CLOCK_Y, assets::DIGITS_84, n.as_str(), WHITE, 32);
                let line = if percent < 100 { "Updating, keep it plugged in" } else { "Restarting" };
                stage::line(l, 231, assets::TEXT_16, line, WHITE, stage::QUIET);
            }
        }
    }
}
