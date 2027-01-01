/// How far time has moved on.
#[derive(Clone, Copy)]
pub struct Step {
    pub ms: u32,
    /// Reduced motion: things are where they're going at once.
    pub calm: bool,
}

/// A spring that gets there fast and takes a new target mid-flight without a
/// jolt. It never overshoots, unless it's told to.
#[derive(Clone, Copy)]
pub struct Spring {
    pub at: f32,
    pub to: f32,
    /// Per second. Set it to carry on at a finger's pace.
    pub speed: f32,
    /// Higher is snappier; it settles in about 6 / `rate` seconds.
    pub rate: f32,
    /// How much it overshoots: 0 not at all, 1 and it never stops.
    bounce: f32,
}

impl Spring {
    pub const fn new(at: f32, rate: f32) -> Spring {
        Spring::bouncy(at, rate, 0.0)
    }

    pub const fn bouncy(at: f32, rate: f32, bounce: f32) -> Spring {
        Spring { at, to: at, speed: 0.0, rate, bounce }
    }

    pub fn jump(&mut self, to: f32) {
        self.at = to;
        self.to = to;
        self.speed = 0.0;
    }

    /// Returns whether it's still moving.
    // There are dozens of these. Inlined, a frame's code no longer fits in the
    // chip's cache.
    #[inline(never)]
    pub fn step(&mut self, by: Step) -> bool {
        if self.at == self.to && self.speed == 0.0 {
            return false;
        }
        if by.calm {
            self.jump(self.to);
            return false;
        }
        let mut left = by.ms;
        // Small fixed steps, so the path doesn't depend on the frame rate.
        while left > 0 {
            let part = left.min(4);
            let dt = part as f32 / 1000.0;
            let pull = self.rate * self.rate * (self.to - self.at) - 2.0 * (1.0 - self.bounce) * self.rate * self.speed;
            self.speed += pull * dt;
            self.at += self.speed * dt;
            left -= part;
        }
        let moving = (self.to - self.at).abs() > 0.002 || self.speed.abs() > 0.02;
        if !moving {
            self.jump(self.to);
        }
        moving
    }
}

/// How far something flicked at `speed` would coast, in the same unit.
pub fn coast(speed: f32) -> f32 {
    // Scrolling that keeps 99.5% of its speed every millisecond.
    speed / 1000.0 * 0.995 / 0.005
}

/// Past an edge things follow the finger less and less.
pub fn stretch(over: f32, size: f32) -> f32 {
    over * size * 0.55 / (size + 0.55 * over.abs())
}

pub fn sine(radians: f32) -> f32 {
    let turn = (radians * (65536.0 / core::f32::consts::TAU)) as i32 as u16;
    gfx::trig::sin(turn) as f32 / 16384.0
}

/// Sets off and arrives slowly, for `t` from 0 to 1.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The same, but it sets off at once.
pub fn out(t: f32) -> f32 {
    let left = 1.0 - t.clamp(0.0, 1.0);
    1.0 - left * left * left
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A dark color on its way to another. RGB565 has so few of those that red,
/// green and blue would step at different times and the hue would flicker, so
/// they step together.
pub fn fade(from: u16, to: u16, t: f32) -> u16 {
    let part = |shift: u16, mask: u16| ((from >> shift & mask) as i32, (to >> shift & mask) as i32);
    let parts = [part(11, 31), part(5, 63), part(0, 31)];
    let far = |(a, b): (i32, i32)| (b - a).abs();
    let steps = far(parts[0]).max(far(parts[1]) / 2).max(far(parts[2])).max(1);
    let step = (t.clamp(0.0, 1.0) * steps as f32 + 0.5) as i32;
    // Rounded, whichever way it goes.
    let at = |(a, b): (i32, i32)| (a + ((b - a) * step * 2 + steps).div_euclid(steps * 2)) as u16;
    at(parts[0]) << 11 | at(parts[1]) << 5 | at(parts[2])
}
