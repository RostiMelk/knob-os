use gfx::List;

use crate::anim::Step;
use crate::drawer::Drawer;
use crate::services::Services;
use crate::stage;

/// How long it stays after starting, for its marks to fill up.
const WIND_UP_MS: u32 = 450;

/// The timer app, pulled down over any other.
pub struct TimerSheet {
    pub drawer: Drawer,
    /// Until it goes away by itself, with nothing left to do here.
    leaves_in: Option<u32>,
}

impl TimerSheet {
    pub const fn new() -> TimerSheet {
        TimerSheet { drawer: Drawer::from_top(), leaves_in: None }
    }

    pub fn close(&mut self) {
        self.drawer.close();
        self.leaves_in = None;
    }

    pub fn grab(&mut self) {
        self.drawer.grab();
        self.leaves_in = None;
    }

    /// Someone tapped the timer on it, which had `before` ms left. Starting and
    /// cancelling are what people come for, so then it's done.
    pub fn tapped(&mut self, before: u32, s: &Services) {
        if s.timer.running {
            self.leaves_in = Some(WIND_UP_MS);
        } else if before > 0 && s.timer.left == 0 {
            self.close();
        }
    }

    pub fn tick(&mut self, by: Step, glass: bool) -> bool {
        match self.leaves_in {
            Some(ms) if ms <= by.ms => self.close(),
            Some(ms) => self.leaves_in = Some(ms - by.ms),
            None => {}
        }
        self.drawer.tick(by, glass) | self.leaves_in.is_some()
    }

    /// `content` draws what's on it.
    pub fn draw(&self, l: &mut List, content: impl FnOnce(&mut List)) {
        self.drawer.draw(l, |l| {
            content(l);
            // What to push it back up by.
            stage::bar(l, stage::BAR_IN_TICKS_R, 1.0, 0.0);
        });
    }
}
