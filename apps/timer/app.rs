use gfx::List;

use crate::app::App;
use crate::anim::Spring;
use crate::services::{Action, Haptic, Services};
use crate::stage::{self, ORANGE};
use crate::text::Str;
use crate::{WHITE, assets};

const MINUTE: u32 = 60_000;
const MAX_MINUTES: i32 = 60;

pub struct AppMain {
    minutes: i32,
    /// How many of the sixty marks are lit: the minutes being set, then the
    /// share that's left.
    lit: Spring,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { minutes: 5, lit: Spring::new(0.0, 24.0) }
    }
}

impl App for AppMain {
    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        let t = &mut s.timer;
        if t.left > 0 {
            // Give it more or less time. It keeps its last minute: a careless
            // click must not cost anyone the alarm.
            let left = t.left as i32 + by * MINUTE as i32;
            t.left = if left > 0 {
                left.min(MAX_MINUTES * MINUTE as i32) as u32
            } else {
                (t.left - 1) % MINUTE + 1
            };
            t.total = t.total.max(t.left);
        } else {
            self.minutes = (self.minutes + by).clamp(1, MAX_MINUTES);
        }
        s.act(Action::Haptic(Haptic::Tick));
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if s.timer.left == 0 {
            s.timer.start(self.minutes as u32 * MINUTE);
        } else if !s.timer.running && stage::LEFT.holds(x, y) {
            s.timer.dismiss();
        } else {
            s.timer.running ^= true;
        }
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        stage::BAR_IN_TICKS_R
    }

    fn status(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if s.timer.left > 0 {
            out.clock(s.timer.seconds_left());
            out.push(if s.timer.running { " left" } else { " paused" });
        }
        out
    }

    fn tick(&mut self, dt: u32, s: &mut Services) -> bool {
        self.lit.to = if s.timer.left > 0 {
            // In steps, so it can rest in between.
            (s.timer.left as f32 / s.timer.total as f32 * 480.0) as u32 as f32 / 8.0
        } else {
            self.minutes as f32
        };
        // A step that small needs no gliding, which would keep the chip awake.
        if (self.lit.to - self.lit.at).abs() <= 0.25 {
            self.lit.jump(self.lit.to);
        }
        self.lit.step(dt)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        stage::ticks(l, self.lit.at, ORANGE, 32);
        let idle = s.timer.left == 0;
        stage::clock(l, stage::CLOCK_Y, if idle { self.minutes as u32 * 60 } else { s.timer.seconds_left() });
        if !idle && !s.timer.running {
            stage::line(l, 108, assets::TEXT_16, "Paused", WHITE, stage::QUIET);
            stage::LEFT.draw(l, "", "Cancel", None);
            return stage::RIGHT.draw(l, "", "Resume", Some(ORANGE));
        }
        let mut total = Str::<16>::new();
        total.number(s.timer.total.div_ceil(MINUTE));
        total.push(" MIN");
        let (word, color, alpha) =
            if idle { ("Tap to start", WHITE, stage::QUIET) } else { (total.as_str(), ORANGE, 32) };
        stage::line(l, 231, assets::TEXT_16, word, color, alpha);
    }
}
