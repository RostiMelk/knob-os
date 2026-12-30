//! How long frames take, told the same way by the simulator and a knob.

/// 60 frames a second.
pub const BUDGET_US: f32 = 16_667.0;

pub const HEAD: &str = "ms per frame           n  median     p95   worst      cpu  screen  late";

pub struct Times<const N: usize> {
    us: [f32; N],
    n: usize,
    cpu_us: f32,
    pixels: f32,
}

impl<const N: usize> Times<N> {
    pub const fn new() -> Self {
        Times { us: [0.0; N], n: 0, cpu_us: 0.0, pixels: 0.0 }
    }

    /// A frame: until its last byte is on the panel, and what the processor
    /// worked of that. One that changes nothing takes no time worth knowing.
    pub fn add(&mut self, us: f32, cpu_us: f32, pixels: i32) {
        if pixels == 0 {
            return;
        }
        self.us[self.n] = us;
        self.n += 1;
        self.cpu_us += cpu_us;
        self.pixels += pixels as f32;
    }

    pub fn late(&self) -> usize {
        self.us[..self.n].iter().filter(|us| **us > BUDGET_US).count()
    }

    /// Its row under `HEAD`.
    pub fn row(&mut self, name: &str, mut out: impl core::fmt::Write) -> core::fmt::Result {
        self.us[..self.n].sort_unstable_by(f32::total_cmp);
        let n = self.n.max(1);
        let at = |percent: usize| self.us[(n - 1) * percent / 100] / 1000.0;
        write!(
            out,
            "{name:<18} {:>5} {:>7.1} {:>7.1} {:>7.1} {:>8.1} {:>6.0}% {:>5}",
            self.n, at(50), at(95), at(100), self.cpu_us / n as f32 / 1000.0,
            self.pixels / n as f32 * 100.0 / (gfx::W * gfx::H) as f32, self.late(),
        )
    }
}

impl<const N: usize> Default for Times<N> {
    fn default() -> Self {
        Times::new()
    }
}
