use gfx::{List, MARKS, Ring, Tick};

use crate::alarms::DAY;
use crate::anim::{Spring, Step, lerp};
use crate::app::{App, Stays};
use crate::host::{Haptic, Preferences};
use crate::services::Services;
use crate::stage::{self, MID, ORANGE, Roll, live};
use crate::text::Str;
use crate::{WHITE, assets};

const MINUTE: u32 = 60_000;
const MAX_MINUTES: i32 = 60;

pub struct AppMain {
    /// As long as last time, until someone turns it.
    minutes: Option<i32>,
    /// Which minute is under the pin: the one being set, then what's left.
    pin: Spring,
    roll: Roll,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { minutes: None, pin: Spring::bouncy(0.0, 20.0, 0.12), roll: Roll::new() }
    }

    fn minutes(&self, s: &Services) -> i32 {
        self.minutes.unwrap_or(s.preferences.minutes as i32).clamp(1, MAX_MINUTES)
    }

    /// What's on the clock.
    fn seconds(&self, s: &Services) -> u32 {
        if s.timer.left > 0 { s.timer.seconds_left() } else { self.minutes(s) as u32 * 60 }
    }

    /// A mark for every minute passes under a pin at the top, which bends with
    /// them. Those before it are what it's set to.
    fn draw_ruler(&self, l: &mut List) {
        // How far around the last ones can be seen, in minutes.
        const FAR: f32 = 27.0;
        let at = self.pin.at;
        let mut ring = Ring { turn: (-at / 60.0 * 65536.0) as i32 as u16, width: 80, ..Ring::NONE };
        for (i, tick) in ring.ticks.iter_mut().enumerate() {
            // They come around again.
            let i = i as i32 + if at > 30.0 && (i as f32) < at - 30.0 { 60 } else { 0 };
            let away = (i as f32 - at).abs();
            if away > FAR || i > MAX_MINUTES {
                continue;
            }
            let (near, fifth) = (1.0 - away / FAR, i % 5 == 0);
            // None where the pin is.
            let clear = (away * 0.45).min(1.0);
            let long = lerp(3.0, if fifth { 25.0 } else { 17.0 }, near * near);
            let alpha = near * if fifth { 32.0 } else { 21.0 } * clear;
            *tick = Tick { out: 84, long: (long * 8.0) as u16, color: if (i as f32) < at { ORANGE } else { WHITE }, alpha: alpha as u8 };
        }
        l.ring(&ring, 32);
        let lean = ((at - self.pin.to) * 3.0).clamp(-7.0, 7.0);
        l.bar((MID * 16, 11 * 16), (MID * 16 + (lean * 16.0) as i32, 48 * 16), 7 * 16, ORANGE, 32);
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

    fn pictured(&self, _s: &Services) -> bool {
        false
    }

    /// Its ruler again, with fewer marks and heavier ones.
    fn live(&self, l: &mut List, s: &Services) {
        // How many marks there'd be all around, and how many are seen either way.
        const AROUND: i32 = 30;
        const FAR: i32 = 9;
        let t = &s.timer;
        // What's left, or how long it would be.
        let minutes = if t.left > 0 { t.left.div_ceil(MINUTE) as i32 } else { self.minutes(s) };
        live::light(l, 0xff8a14, if t.running { 0.9 } else { 0.5 });
        let mut ring = Ring { turn: (-minutes * 65536 / AROUND) as u16, width: 9 * 16, ..Ring::NONE };
        for i in (minutes - FAR).max(0)..=(minutes + FAR).min(MAX_MINUTES) {
            let (color, most) = if i < minutes { (ORANGE, 32) } else { (WHITE, 20) };
            let alpha = most * (FAR + 1 - (i - minutes).abs()) / (FAR + 1);
            if i != minutes {
                ring.ticks[i as usize * MARKS / AROUND as usize % MARKS] = Tick { out: 112, long: 240, color, alpha: alpha as u8 };
            }
        }
        l.ring(&ring, 32);
        l.bar((MID * 16, 18 * 16), (MID * 16, 62 * 16), 12 * 16, WHITE, 32);
        let mut text = Str::<8>::new();
        text.number(minutes as u32);
        live::says_low(l, text.as_str(), WHITE);
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let seconds = self.seconds(s);
        // In steps too small to see, so it can rest in between.
        self.pin.to = seconds.div_ceil(3) as f32 / 20.0;
        if (self.pin.to - self.pin.at).abs() < 0.06 && self.pin.speed.abs() < 0.5 {
            self.pin.jump(self.pin.to);
        }
        // While it counts, the seconds just change.
        let calm = by.calm || s.timer.running;
        self.roll.clock(seconds, Step { calm, ..by }) | self.pin.step(by)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        self.draw_ruler(l);
        let idle = s.timer.left == 0;
        stage::clock(l, stage::CLOCK_Y, self.seconds(s), &self.roll);
        if !idle && !s.timer.running {
            stage::line(l, 108, assets::TEXT_16, "Paused", WHITE, stage::QUIET);
            stage::LEFT.draw(l, s, "", "Cancel", None);
            return stage::RIGHT.draw(l, s, "", "Resume", Some(ORANGE));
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
