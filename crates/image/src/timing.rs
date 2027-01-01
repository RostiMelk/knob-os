//! How long frames take, told the same way by the simulator and a knob.

use gfx::engine::{FRAME_US, LATEST_US};

use crate::scenarios::{SCENARIOS, STEP_MS};

/// What the longest scenario needs.
const MOST: usize = {
    let (mut most, mut i) = (0, 0);
    while i < SCENARIOS.len() {
        let ms = SCENARIOS[i].ms;
        most = if ms > most { ms } else { most };
        i += 1;
    }
    most.div_ceil(STEP_MS) as usize
};

pub const HEAD: &str = "ms per frame           n  median     p95   worst      cpu  screen  late  missed";

pub struct Times {
    us: [f32; MOST],
    n: usize,
    cpu_us: f32,
    pixels: f32,
    /// How long after its refresh the next one can start.
    behind: f32,
    missed: usize,
}

pub fn late(us: f32) -> bool {
    us > FRAME_US as f32
}

impl Times {
    pub const fn new() -> Self {
        Times { us: [0.0; MOST], n: 0, cpu_us: 0.0, pixels: 0.0, behind: 0.0, missed: 0 }
    }

    /// A frame: until there's time for the next one, and what the processor
    /// worked of that. One that changes nothing takes no time worth knowing.
    /// Says whether a refresh went by with nothing new, which looks like a jolt.
    pub fn add(&mut self, us: f32, cpu_us: f32, pixels: i32) -> bool {
        self.behind = (self.behind + us - FRAME_US as f32).max(0.0);
        let missed = self.behind > LATEST_US as f32;
        if missed {
            self.behind = 0.0;
            self.missed += 1;
        }
        if pixels == 0 {
            return missed;
        }
        self.us[self.n] = us;
        self.n += 1;
        self.cpu_us += cpu_us;
        self.pixels += pixels as f32;
        missed
    }

    pub fn count(&self) -> usize {
        self.n
    }

    pub fn missed(&self) -> usize {
        self.missed
    }

    pub fn late(&self) -> usize {
        self.us[..self.n].iter().filter(|us| late(**us)).count()
    }

    /// Its row under `HEAD`.
    pub fn row(&mut self, name: &str, mut out: impl core::fmt::Write) -> core::fmt::Result {
        self.us[..self.n].sort_unstable_by(f32::total_cmp);
        let n = self.n.max(1);
        let at = |percent: usize| self.us[(n - 1) * percent / 100] / 1000.0;
        write!(
            out,
            "{name:<18} {:>5} {:>7.1} {:>7.1} {:>7.1} {:>8.1} {:>6.0}% {:>5} {:>7}",
            self.n, at(50), at(95), at(100), self.cpu_us / n as f32 / 1000.0,
            self.pixels / n as f32 * 100.0 / (gfx::W * gfx::H) as f32, self.late(), self.missed,
        )
    }
}

impl Default for Times {
    fn default() -> Self {
        Times::new()
    }
}
