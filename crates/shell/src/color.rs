//! One color for a whole picture, and what the screen makes of it. All are
//! `0xRRGGBB`.

use gfx::glow::blend;
use gfx::{Glow, Image};

/// Its strongest part at most `to`.
fn scaled(color: u32, to: u32) -> u32 {
    let parts = [16, 8, 0].map(|shift| color >> shift & 255);
    let most = parts.into_iter().max().unwrap_or(0).max(1);
    parts.into_iter().fold(0, |all, v| all << 8 | v * to / most)
}

/// The shades of one color.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tint {
    /// As bright as it gets.
    pub light: u32,
    /// For behind everything.
    pub dark: u32,
    /// Nearly white, for what's in front of it.
    pub pale: u32,
}

impl Tint {
    pub const PLAIN: Tint = Tint { light: 0x8a8a8a, dark: 0x101010, pale: 0xffffff };

    pub fn of(color: u32) -> Tint {
        let light = scaled(color, 255);
        Tint { light, dark: scaled(color, 0x1c), pale: blend(light, 0xffffff, 0.7) }
    }

    pub fn toward(&self, to: &Tint, t: f32) -> Tint {
        Tint { light: blend(self.light, to.light, t), dark: blend(self.dark, to.dark, t), pale: blend(self.pale, to.pale, t) }
    }

    /// Light from behind the cover, `strong` of 1.
    pub fn ground(&self, strong: f32) -> Glow {
        Glow::halo(180, 150, 256, self.dark, self.light, self.soft(strong))
    }

    /// The most there is of that.
    pub fn near(&self, strong: f32) -> u32 {
        blend(self.dark, self.light, self.soft(strong))
    }

    /// Yellow takes less light than blue does, and gray even less.
    fn soft(&self, strong: f32) -> f32 {
        let [r, g, b] = [16, 8, 0].map(|shift| (self.light >> shift & 255) as f32 / 255.0);
        let bright = 0.3 * r + 0.6 * g + 0.1 * b;
        strong * (1.0 - 0.5 * bright) * (0.35 + 0.65 * self.vivid())
    }

    /// Of something the eye would call gray, there's less to see.
    pub fn vivid(&self) -> f32 {
        let parts = [16, 8, 0].map(|shift| self.light >> shift & 255);
        1.0 - parts.into_iter().min().unwrap_or(0) as f32 / 255.0
    }
}

/// The most vivid color there's a good amount of.
pub fn tint(art: &Image) -> Tint {
    let colors = || {
        art.px.iter().step_by(3).filter_map(|px| {
            let c = *px as u32;
            let rgb = [c >> 11, c >> 6 & 31, c & 31];
            let (most, least) = (*rgb.iter().max()?, *rgb.iter().min()?);
            // Nearly black says nothing. A red logo on a white sleeve is red.
            let kind = rgb.iter().fold(0, |k, v| k << 3 | v >> 2) as usize;
            (most >= 3).then_some((kind, rgb, 1 + (most - least) * 8))
        })
    };
    let mut weights = [0u32; 512];
    colors().for_each(|(kind, _, weight)| weights[kind] += weight);
    let best = (0..512).max_by_key(|k| weights[*k]).unwrap_or(0);
    let mut sum = [0; 3];
    colors().filter(|c| c.0 == best).for_each(|(_, rgb, weight)| (0..3).for_each(|i| sum[i] += rgb[i] * weight));
    let most = sum.into_iter().max().unwrap_or(0) / 255;
    if most == 0 {
        return Tint::PLAIN;
    }
    let [r, g, b] = sum.map(|v| (v / most).min(255));
    Tint::of(r << 16 | g << 8 | b)
}
