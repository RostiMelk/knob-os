use gfx::List;

use crate::alarms::DAY;
use crate::anim::Step;
use crate::app::{App, Stays};
use crate::host::{Haptic, Preferences};
use crate::services::Services;
use crate::stage::{self, Marks, ORANGE};
use crate::text::Str;
use crate::{WHITE, assets};

const MINUTE: u32 = 60_000;
const MAX_MINUTES: i32 = 60;

pub struct AppMain {
    /// As long as last time, until someone turns it.
    minutes: Option<i32>,
    /// The minutes being set, then the share that's left.
    marks: Marks,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { minutes: None, marks: Marks::new() }
    }

    fn minutes(&self, s: &Services) -> i32 {
        self.minutes.unwrap_or(s.preferences.minutes as i32).clamp(1, MAX_MINUTES)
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
            self.minutes = Some((self.minutes(s) + by).clamp(1, MAX_MINUTES));
        }
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if s.timer.left == 0 {
            let minutes = self.minutes(s);
            s.prefer(Preferences { minutes: minutes as u8, ..s.preferences });
            s.start_timer(minutes as u32 * MINUTE);
        } else if !s.timer.running && stage::on_button(x, y, &stage::ANSWERS) == Some(stage::LEFT) {
            s.timer.dismiss();
        } else {
            s.timer.running ^= true;
        }
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        stage::BAR_IN_TICKS_R
    }

    /// With one up, it's there to watch.
    fn stays(&self, s: &Services) -> Stays {
        if s.timer.running {
            Stays::On
        } else if s.timer.left > 0 {
            Stays::Long
        } else {
            Stays::Briefly
        }
    }

    fn status(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if s.timer.left > 0 {
            out.clock(s.timer.seconds_left());
            out.push(if s.timer.running { " left" } else { " paused" });
        }
        out
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let lit = if s.timer.left > 0 {
            // In steps, so it can rest in between.
            (s.timer.left as f32 / s.timer.total as f32 * 480.0) as u32 as f32 / 8.0
        } else {
            self.minutes(s) as f32
        };
        self.marks.tick(lit, by)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        self.marks.draw(l);
        let idle = s.timer.left == 0;
        stage::clock(l, stage::CLOCK_Y, if idle { self.minutes(s) as u32 * 60 } else { s.timer.seconds_left() });
        if !idle && !s.timer.running {
            stage::line(l, 108, assets::TEXT_16, "Paused", WHITE, stage::QUIET);
            stage::LEFT.draw(l, "", "Cancel", None);
            return stage::RIGHT.draw(l, "", "Resume", Some(ORANGE));
        }
        if idle {
            stage::line(l, 108, assets::TEXT_16, "Timer", WHITE, stage::QUIET);
            stage::line(l, 231, assets::TEXT_16, "Tap to start", WHITE, stage::QUIET);
        } else {
            match s.time() {
                Some(now) => {
                    let mut until = Str::<16>::from("Until ");
                    until.hours(((now + s.timer.left) % DAY / MINUTE) as u16);
                    stage::line(l, 231, assets::TEXT_16, until.as_str(), ORANGE, 32);
                }
                None => stage::minutes(l, 231, s.timer.total),
            }
        }
    }
}
