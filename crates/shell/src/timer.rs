use gfx::{H, List};

use crate::anim::{Spring, stretch};
use crate::services::Services;
use crate::stage;
use crate::{FLICK, LIGHT};

const HEIGHT: f32 = H as f32;
/// How long it stays after starting, for its marks to fill up.
const WIND_UP_MS: u32 = 450;

/// The timer app on glass, pulled down over any other. Whatever was on screen
/// is still there under it.
pub struct TimerSheet {
    shown: Spring,
    /// `shown` when a finger took hold of it.
    grabbed: f32,
    /// Until it goes away by itself, with nothing left to do here.
    leaves_in: Option<u32>,
    visible: bool,
}

impl TimerSheet {
    pub const fn new() -> TimerSheet {
        TimerSheet { shown: Spring::new(0.0, 21.0), grabbed: 0.0, leaves_in: None, visible: false }
    }

    pub fn is_open(&self) -> bool {
        self.shown.to > 0.5
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Opening, once its glass is ready.
    pub fn waits(&self) -> bool {
        !self.visible && (self.shown.to > 0.0 || self.shown.at > 0.0)
    }

    pub fn close(&mut self) {
        self.shown.to = 0.0;
        self.leaves_in = None;
    }

    pub fn grab(&mut self) {
        self.grabbed = self.shown.at;
        self.leaves_in = None;
    }

    pub fn pull(&mut self, dy: i32) {
        let at = self.grabbed + dy as f32 / HEIGHT;
        self.shown.jump(if at > 1.0 { 1.0 + stretch(at - 1.0, 0.2) } else { at.max(0.0) });
    }

    /// `speed` in px per second, down positive.
    pub fn drop(&mut self, speed: f32) {
        let was_open = self.grabbed > 0.5;
        let open = if speed.abs() > FLICK {
            speed > 0.0
        } else {
            was_open != ((self.shown.at - self.grabbed).abs() > 0.33)
        };
        self.shown.to = open as i32 as f32;
        self.shown.speed = speed / HEIGHT;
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

    pub fn tick(&mut self, dt: u32, glass: bool) -> bool {
        if self.waits() && !glass {
            return true;
        }
        match self.leaves_in {
            Some(ms) if ms <= dt => self.close(),
            Some(ms) => self.leaves_in = Some(ms - dt),
            None => {}
        }
        let busy = self.shown.step(dt) | self.leaves_in.is_some();
        self.visible = self.shown.at >= 0.004;
        busy
    }

    /// `content` draws what's on it.
    pub fn draw(&self, l: &mut List, content: impl FnOnce(&mut List)) {
        if !self.visible {
            return;
        }
        let bottom = (self.shown.at * HEIGHT) as i32;
        l.frost_above(bottom, stage::SHEET_RADIUS, LIGHT);
        l.offset.1 = bottom - H;
        content(l);
        // What to push it back up by.
        stage::bar(l, stage::BAR_IN_TICKS_R, 1.0);
        l.offset.1 = 0;
    }
}
