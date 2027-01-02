//! Where the sun or the moon is when an alarm rings, and what that does to the
//! light.

use gfx::glow::blend;
use gfx::trig::direction;
use gfx::{Glow, List, Ring, Tick, rgb};

use crate::WHITE;
use crate::anim::{Spring, Step, lerp, sine};
use crate::stage::MID;

/// Once around in a day, noon on top.
pub struct Heavens {
    hour: Spring,
}

/// How near `hour` is to another, 1 if it's that one.
fn near(hour: f32, other: f32) -> f32 {
    let away = (hour - other) / 1.6;
    1.0 / (1.0 + away * away * away * away)
}

fn turn(hour: f32) -> u16 {
    ((hour - 12.0) / 24.0 * 65536.0) as i32 as u16
}

impl Heavens {
    pub const fn new() -> Heavens {
        Heavens { hour: Spring::bouncy(7.0, 16.0, 0.25) }
    }

    pub fn at(minute: u16) -> Heavens {
        Heavens { hour: Spring::new(minute as f32 / 60.0, 16.0) }
    }

    /// What the sky is lit with in the app's icon.
    pub fn shine(&self) -> u32 {
        blend(0x4a5fb0, 0x3f9bff, self.light().0)
    }

    /// The short way around to `minute` of the day.
    pub fn tick(&mut self, minute: u16, by: Step) -> bool {
        let to = minute as f32 / 60.0;
        let far = to - self.hour.to;
        self.hour.to += if far > 12.0 { far - 24.0 } else if far < -12.0 { far + 24.0 } else { far };
        let moving = self.hour.step(by);
        if !moving {
            self.hour.jump(to);
        }
        moving
    }

    fn hour(&self) -> f32 {
        let at = self.hour.at;
        if at < 0.0 { at + 24.0 } else if at >= 24.0 { at - 24.0 } else { at }
    }

    /// How light it is, and how low the sun.
    fn light(&self) -> (f32, f32) {
        let hour = self.hour();
        let day = (sine((hour - 6.0) / 12.0 * core::f32::consts::PI) * 2.2 + 0.12).clamp(0.0, 1.0);
        (day, (near(hour, 6.3) + near(hour, 18.2)).min(1.0))
    }

    pub fn sky(&self) -> Glow {
        let (day, low) = self.light();
        let ground = blend(blend(0x060a1c, 0x103a63, day), 0x5b2b1c, low * 0.75);
        let light = blend(blend(0x4a5fb0, 0x5fb4ff, day), 0xff8a3c, low);
        let (x, y) = direction(turn(self.hour.at));
        let at = |way: i32| MID + (way * 150 >> 14);
        Glow::halo(at(x), at(y), 300, ground, light, 0.34 + 0.3 * day.max(low))
    }

    pub fn draw(&self, l: &mut List) {
        let hour = self.hour();
        let mut ring = Ring { width: 64, ..Ring::NONE };
        for (i, tick) in ring.ticks.iter_mut().enumerate() {
            let away = (i as f32 - ((hour + 12.0) % 24.0) * 2.5).abs();
            let clear = ((away.min(60.0 - away) - 2.5) / 4.0).clamp(0.0, 1.0);
            let (long, alpha) = if i % 15 == 0 { (72, 13.0) } else { (104, 6.0) };
            *tick = Tick { out: 80, long, color: WHITE, alpha: (alpha * clear) as u8 };
        }
        l.ring(&ring, 32);
        self.draw_body(l, rgb(self.sky().colors[1]));
    }

    /// The sun or the moon, on the color of the `sky` around it.
    pub fn draw_body(&self, l: &mut List, sky: u16) {
        let way = direction(turn(self.hour.at));
        // In 1/16 px.
        let at = |way: i32| MID * 16 + (way * 154 * 16 >> 14);
        let (x, y) = (at(way.0), at(way.1));
        let high = -way.1 as f32 / 16384.0;
        let (sun, moon) = (((high + 0.12) * 9.0).clamp(0.0, 1.0), ((-0.12 - high) * 9.0).clamp(0.0, 1.0));
        let dot = |l: &mut List, x: i32, y: i32, r: f32, color: u16| l.bar((x, y), (x, y), (r * 32.0) as i32, color, 32);
        if sun > 0.05 {
            let color = rgb(blend(0xffd60a, 0xff8a3c, self.light().1));
            dot(l, x, y, 12.5 * sun, color);
            for i in 0..8 {
                // They turn as it goes.
                let way = direction(((self.hour.at * 2730.0) as i32 as u16).wrapping_add(i * 8192));
                let end = |r: f32| (x + (way.0 as f32 * r * sun / 1024.0) as i32, y + (way.1 as f32 * r * sun / 1024.0) as i32);
                l.bar(end(18.5), end(22.0), (64.0 * sun) as i32, color, 32);
            }
        }
        if moon > 0.05 {
            dot(l, x, y, 14.0 * moon, rgb(0xe9ecff));
            // The part that's dark has the color of the sky around it.
            let dark = lerp(0.0, 8.0, moon) * 16.0;
            dot(l, x + dark as i32, y - dark as i32 * 5 / 8, 12.0 * moon, sky);
        }
    }
}
