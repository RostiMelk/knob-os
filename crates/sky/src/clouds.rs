//! Clouds from noise: smooth bumps of many sizes on top of each other, cut off
//! at some height.

use gfx::BAYER;
use gfx::sky::{ACROSS, AROUND, Clouds, DOWN};

#[derive(Clone, Copy)]
pub struct Layer {
    /// How many large bumps go around.
    pub cells: u32,
    /// How much wider than high they are.
    pub squash: f32,
    /// How much of the sky they cover: none at -0.6, all of it at 0.6.
    pub cover: f32,
    /// How much more that is at the bottom than at the top.
    pub low: f32,
    /// How much of a bump is its edge.
    pub soft: f32,
    /// The least one can see through them.
    pub most: f32,
    /// Heaped, and not smooth.
    pub puff: f32,
    /// How much light and shade there is.
    pub relief: f32,
    pub seed: u32,
}

pub const NONE: Layer = Layer { cells: 0, squash: 1.0, cover: 0.0, low: 0.0, soft: 1.0, most: 0.0, puff: 0.0, relief: 0.0, seed: 0 };

pub fn unit(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn ease(v: f32) -> f32 {
    let v = unit(v);
    v * v * (3.0 - 2.0 * v)
}

pub fn root(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut r = f32::from_bits((v.to_bits() >> 1) + 0x1fc0_0000);
    for _ in 0..2 {
        r = 0.5 * (r + v / r);
    }
    r
}

/// Which way the ground slopes at a corner, as a number that's always the same.
fn slope(x: u32, y: u32, seed: u32, dx: f32, dy: f32) -> f32 {
    let h = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d)).wrapping_mul(0x27d4_eb2f);
    let h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    // One of eight ways.
    let (a, b) = if h & 1 << 20 == 0 { (dx, dy) } else { (dy, dx) };
    let (a, b) = (if h & 1 << 21 == 0 { a } else { -a }, if h & 1 << 22 == 0 { b } else { -b });
    a + b * 0.42
}

/// Perlin's, about -0.7..0.7, which starts over after `around` across.
fn noise(x: f32, y: f32, around: u32, seed: u32) -> f32 {
    let (xi, yi) = (x as u32, y as u32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (x0, x1) = (xi % around, (xi + 1) % around);
    let bend = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (bend(fx), bend(fy));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let above = mix(slope(x0, yi, seed, fx, fy), slope(x1, yi, seed, fx - 1.0, fy), u);
    let below = mix(slope(x0, yi + 1, seed, fx, fy - 1.0), slope(x1, yi + 1, seed, fx - 1.0, fy - 1.0), u);
    mix(above, below, v)
}

impl Layer {
    /// How high the bumps are at a place, about -0.6..0.6.
    fn height(&self, u: usize, v: usize) -> f32 {
        let (mut sum, mut size, mut around) = (0.0, 0.62, self.cells);
        for octave in 0..6 {
            let each = around as f32 / AROUND as f32;
            let n = noise(u as f32 * each, v as f32 * each * self.squash + 7.0, around, self.seed + octave);
            // Turned inside out at the crease, smooth bumps become heaps.
            let heap = 0.28 - n.abs();
            let puff = if octave == 0 { 0.0 } else { self.puff };
            sum += (n + (heap - n) * puff) * size;
            size *= if octave == 0 { 0.62 } else { 0.55 };
            around *= 2;
            if around > AROUND as u32 / 4 {
                break;
            }
        }
        sum
    }

    pub fn paint(&self, on: &mut Clouds) {
        if self.cells == 0 {
            return on.0.as_flattened_mut().fill(0);
        }
        // The light comes from above, so it needs the heights a few rows up.
        const UP: usize = 9;
        let mut heights = [[0.0; AROUND]; UP];
        for v in 0..DOWN {
            for u in 0..AROUND {
                heights[v % UP][u] = self.height(u, v);
            }
            let cover = self.cover + self.low * (v as f32 / DOWN as f32 * 2.0 - 1.0);
            // White words go over the lower half, so there they're in shade.
            let shade = 1.0 - 0.6 * ease((v as f32 - 72.0) / 26.0) * ease((174.0 - v as f32) / 20.0);
            for u in 0..AROUND {
                let h = heights[v % UP][u];
                let toward = |d: usize| heights[v.saturating_sub(d) % UP][(u + d / 2) % AROUND];
                let facing = h - toward(3) + (h - toward(8)) * 0.6;
                let thick = ease((h + cover) / self.soft) * self.most;
                // Deep inside it's darker than near the edge.
                let deep = unit((h + cover) / (self.soft + 0.5));
                let light = unit(0.72 + facing * self.relief - deep * 0.35) * shade;
                // 16 steps look like more if neighbors round differently.
                let steps = |v: f32, order: u8| (v * 15.0 + order as f32 / 16.0 + 0.03) as u8;
                on.0[v][u] = steps(thick, BAYER[v % 4][u % 4]) << 4 | steps(thick * light, BAYER[(v + 1) % 4][(u + 2) % 4]);
            }
            on.0[v].copy_within(..ACROSS - AROUND, AROUND);
        }
    }
}
