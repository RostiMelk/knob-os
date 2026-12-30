#![no_std]
//! What the sky looks like in each kind of weather. `gfx` draws it, moving;
//! this paints the clouds it's made of, and picks the colors.

mod clouds;

use gfx::sky::{Clouds, Color, Falls, Glow, Look, color};
use gfx::H;

use clouds::{Layer, NONE, unit};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sky {
    Clear,
    Fair,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Showers,
    Thunder,
    Snow,
    SnowShowers,
    Sleet,
}

struct Scene {
    /// The top, halfway down and the bottom.
    ground: [u32; 3],
    layers: [Layer; 2],
    dark: u32,
    lit: u32,
    shine: Option<Shine>,
    falls: Falls,
}

/// The sun or the moon, in px.
#[derive(Clone, Copy)]
struct Shine {
    x: f32,
    y: f32,
    r: f32,
    /// How far around it it's still lighter, and how much of 1.
    halo: f32,
    faint: f32,
    color: u32,
}

const SUN: Shine = Shine { x: 288.0, y: 74.0, r: 24.0, halo: 170.0, faint: 0.60, color: 0xffb454 };
const MOON: Shine = Shine { x: 288.0, y: 80.0, r: 15.0, halo: 110.0, faint: 0.34, color: 0xdfe6ff };

const DRY: Falls = Falls { rain: 0, snow: 0, stars: 0, storm: false };
const WISPS: Layer = Layer { cells: 3, squash: 3.4, cover: -0.12, low: 0.10, soft: 0.42, most: 0.62, puff: 0.2, relief: 1.2, seed: 11 };
const HEAPS: Layer = Layer { cells: 4, squash: 1.25, cover: -0.30, low: 0.46, soft: 0.13, most: 1.0, puff: 1.0, relief: 2.6, seed: 5 };
const BLANKET: Layer = Layer { cells: 4, squash: 1.7, cover: 0.12, low: 0.06, soft: 0.40, most: 0.95, puff: 0.7, relief: 2.0, seed: 23 };
const SCUD: Layer = Layer { cells: 3, squash: 1.6, cover: -0.06, low: -0.08, soft: 0.30, most: 0.85, puff: 0.9, relief: 2.4, seed: 41 };
const HAZE: Layer = Layer { seed: 71, cells: 3, ..MIST };
const MIST: Layer = Layer { cells: 2, squash: 7.0, cover: 0.05, low: 0.15, soft: 0.60, most: 0.70, puff: 0.0, relief: 1.0, seed: 61 };

const fn falls(like: Sky, night: bool) -> Falls {
    match (like, night) {
        (Sky::Drizzle, _) => Falls { rain: 34, ..DRY },
        (Sky::Rain, _) => Falls { rain: 90, ..DRY },
        (Sky::Showers, _) => Falls { rain: 64, ..DRY },
        (Sky::Thunder, _) => Falls { rain: 90, storm: true, ..DRY },
        (Sky::Snow, _) => Falls { snow: 90, ..DRY },
        (Sky::SnowShowers, _) => Falls { snow: 64, ..DRY },
        (Sky::Sleet, _) => Falls { rain: 40, snow: 40, ..DRY },
        (Sky::Clear, true) => Falls { stars: 110, ..DRY },
        (Sky::Fair | Sky::Partly, true) => Falls { stars: 90, ..DRY },
        (Sky::Cloudy, true) => Falls { stars: 50, ..DRY },
        _ => DRY,
    }
}

const fn scene(like: Sky, night: bool) -> Scene {
    let base = Scene { ground: [0; 3], layers: [NONE; 2], dark: 0, lit: 0, shine: None, falls: falls(like, night) };
    let blue = Scene { ground: [0x1558c0, 0x3a82d8, 0x74aee0], shine: Some(SUN), dark: 0x7893b6, lit: 0xd6e3f1, ..base };
    let stars = Scene { ground: [0x030612, 0x0a1534, 0x1a2a52], shine: Some(MOON), dark: 0x1c2744, lit: 0x74829f, ..base };
    match (like, night) {
        (Sky::Clear, false) => Scene { layers: [Layer { cover: -0.30, ..WISPS }, NONE], ..blue },
        (Sky::Fair, false) => Scene { layers: [WISPS, Layer { cover: -0.42, ..HEAPS }], ..blue },
        (Sky::Partly, false) => Scene { layers: [Layer { cover: -0.02, ..WISPS }, HEAPS], dark: 0x6f8cb0, lit: 0xcfdeee, ..blue },
        (Sky::Cloudy, false) => Scene { ground: [0x4a6076, 0x6d8194, 0x7f8d9a], dark: 0x64758a, lit: 0xc3cedb, layers: [BLANKET, SCUD], ..base },
        (Sky::Clear, true) => Scene { ground: [0x02040f, 0x08123a, 0x182a5c], ..stars },
        (Sky::Fair, true) => Scene { layers: [Layer { cover: -0.10, ..WISPS }, Layer { cover: -0.42, ..HEAPS }], ..stars },
        (Sky::Partly, true) => Scene { layers: [Layer { cover: -0.10, ..WISPS }, Layer { cover: -0.32, ..HEAPS }], ..stars },
        (Sky::Cloudy, true) => Scene {
            ground: [0x050812, 0x0e1626, 0x1c2638], dark: 0x1a2232, lit: 0x59667c, layers: [Layer { cover: -0.02, ..BLANKET }, SCUD], ..base
        },
        (Sky::Fog, false) => Scene { ground: [0x737e85, 0x838c91, 0x74797d], dark: 0x959da1, lit: 0xb9c0c4, layers: [MIST, HAZE], ..base },
        (Sky::Fog, true) => Scene { ground: [0x1b2026, 0x272d33, 0x23282d], dark: 0x3c444b, lit: 0x5b646c, layers: [MIST, HAZE], ..base },
        (Sky::Thunder, _) => Scene { ground: [0x1d1a30, 0x36304e, 0x4a4260], dark: 0x2c2741, lit: 0x847aa3, layers: [BLANKET, SCUD], ..base },
        (Sky::Snow | Sky::SnowShowers, false) => Scene {
            ground: [0x64778e, 0x7d8fa4, 0x8e9cac], dark: 0x77889c, lit: 0xbcc8d5, layers: [BLANKET, SCUD], ..base
        },
        (Sky::Snow | Sky::SnowShowers, true) => Scene {
            ground: [0x111827, 0x1f2a3f, 0x34405a], dark: 0x28334a, lit: 0x66738f, layers: [BLANKET, SCUD], ..base
        },
        (Sky::Drizzle | Sky::Rain | Sky::Showers | Sky::Sleet, false) => Scene {
            ground: [0x36485a, 0x51657a, 0x67788a], dark: 0x47586b, lit: 0x9aa9b8, layers: [BLANKET, SCUD], ..base
        },
        (Sky::Drizzle | Sky::Rain | Sky::Showers | Sky::Sleet, true) => Scene {
            ground: [0x070b13, 0x121b28, 0x202b3a], dark: 0x18212e, lit: 0x4d5a6b, layers: [BLANKET, SCUD], ..base
        },
    }
}

/// Paints what stays the same while it moves. That takes a moment.
pub fn paint(like: Sky, night: bool, clouds: [&mut Clouds; 2], glow: &mut Glow) {
    let scene = scene(like, night);
    clouds.into_iter().zip(&scene.layers).for_each(|(on, layer)| layer.paint(on));
    for (v, row) in glow.0.iter_mut().enumerate() {
        for (u, to) in row.iter_mut().enumerate() {
            *to = scene.shine.map_or(0, |s| s.at(u as f32 * 2.0, v as f32 * 2.0));
        }
    }
}

/// The rest, with what `paint` made for the same weather. `wind` is in meters
/// per second.
pub const fn look(like: Sky, night: bool, wind: u8, clouds: [&'static Clouds; 2], glow: &'static Glow) -> Look {
    const HALF: usize = H as usize / 2;
    let scene = scene(like, night);
    let mut ground = [[0; 3]; H as usize];
    let mut y = 0;
    while y < ground.len() {
        let from = color(scene.ground[y / HALF]);
        let to = color(scene.ground[y / HALF + 1]);
        ground[y] = between(from, to, (y % HALF) as i32, HALF as i32);
        y += 1;
    }
    let wind = if wind > 20 { 20 } else { wind as i32 };
    let speed = 14 + wind * 5;
    let (light, shining) = match scene.shine {
        Some(shine) => (color(shine.color), (shine.y + shine.r + shine.halo) as usize / 2 + 1),
        None => ([0; 3], 0),
    };
    Look {
        ground, clouds, glow, shining, light, speeds: [speed, speed * 2], dark: color(scene.dark), lit: color(scene.lit), falls: scene.falls, slant: 24 + wind * 6,
    }
}

const fn between(a: Color, b: Color, part: i32, of: i32) -> Color {
    let mut out = a;
    let mut c = 0;
    while c < 3 {
        out[c] += ((b[c] as i32 - a[c] as i32) * part / of) as i16;
        c += 1;
    }
    out
}

impl Shine {
    fn at(&self, x: f32, y: f32) -> u8 {
        let (dx, dy) = (x - self.x, y - self.y);
        let far = clouds::root(dx * dx + dy * dy);
        let disc = unit((self.r - far) / 3.0 + 0.5);
        let halo = unit(1.0 - (far - self.r) / self.halo);
        let light = disc + (1.0 - disc) * halo * halo * halo * self.faint;
        (light * 255.0 + 0.5) as u8
    }
}
