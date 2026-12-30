use gfx::{H, List, Rect, W};

use crate::anim::{Spring, Step, stretch};
use crate::{FLICK, stage};

const HEIGHT: f32 = H as f32;
/// Let go gently, it has to have come a third of the way, about as far as a
/// thumb gets on this screen.
const FAR: f32 = 0.33;

/// Glass as large as the screen that slides over an app. Whatever was there is
/// still there under it.
pub struct Drawer {
    /// 0 out of sight, 1 all the way.
    shown: Spring,
    /// `shown` when a finger took hold of it.
    grabbed: f32,
    visible: bool,
    from_top: bool,
}

impl Drawer {
    pub const fn from_top() -> Drawer {
        Drawer { shown: Spring::new(0.0, 21.0), grabbed: 0.0, visible: false, from_top: true }
    }

    pub const fn from_bottom() -> Drawer {
        Drawer { from_top: false, ..Drawer::from_top() }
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

    pub fn open(&mut self) {
        self.shown.to = 1.0;
    }

    pub fn close(&mut self) {
        self.shown.to = 0.0;
    }

    /// Everything that's on it is in reach.
    pub fn is_out(&self) -> bool {
        self.shown.at >= 1.0
    }

    pub fn grab(&mut self) {
        self.grabbed = self.shown.at;
    }

    /// It was open when a finger took hold of it.
    pub fn grabbed_open(&self) -> bool {
        self.grabbed > 0.5
    }

    fn opening(&self, down: f32) -> f32 {
        if self.from_top { down / HEIGHT } else { -down / HEIGHT }
    }

    pub fn pull(&mut self, dy: i32) {
        let at = self.grabbed + self.opening(dy as f32);
        self.shown.jump(if at > 1.0 { 1.0 + stretch(at - 1.0, 0.2) } else { at.max(0.0) });
    }

    /// `speed` in px per second, down positive. A flick decides by itself.
    pub fn drop(&mut self, speed: f32) {
        let opening = self.opening(speed);
        let open = if speed.abs() > FLICK {
            opening > 0.0
        } else {
            self.grabbed_open() != ((self.shown.at - self.grabbed).abs() > FAR)
        };
        self.shown.to = open as i32 as f32;
        self.shown.speed = opening;
    }

    /// `glass` is whether there is any yet.
    pub fn tick(&mut self, by: Step, glass: bool) -> bool {
        if self.waits() && !glass {
            return true;
        }
        let busy = self.shown.step(by);
        self.visible = self.shown.at >= 0.004;
        busy
    }

    pub fn draw(&self, l: &mut List, content: impl FnOnce(&mut List)) {
        if !self.visible {
            return;
        }
        const RADIUS: i32 = stage::SHEET_RADIUS;
        // Its other end is off the screen, corners and all.
        if self.from_top {
            let bottom = (self.shown.at * HEIGHT) as i32;
            l.frost(Rect { x0: 0, y0: -RADIUS, x1: W, y1: bottom }, RADIUS);
            l.offset.1 = bottom - H;
        } else {
            let top = ((1.0 - self.shown.at) * HEIGHT) as i32;
            l.frost(Rect { x0: 0, y0: top, x1: W, y1: H + RADIUS }, RADIUS);
            l.offset.1 = top;
        }
        content(l);
        l.offset.1 = 0;
    }
}
