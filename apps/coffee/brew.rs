//! The coffee everything else floats on, which shows what someone has made:
//! black when they owe the others, with rings in the foam once they don't, and
//! a flower of milk for heroes. It's stirred on the way from one to the next.

use gfx::cup::{self, Cup, ease};
use gfx::{Arc, List, Rect, rgb};

use crate::anim::{Spring, Step, sine};
use crate::assets;

/// Until the milk comes once nobody stirs.
const QUIET_MS: u32 = 160;
/// How long a ripple takes to the edge.
const RIPPLE_MS: f32 = 900.0;
const TAU: f32 = core::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
pub enum Milk {
    None,
    Rings,
    Flower,
}

/// How much foam there is, and what's in it.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub foam: f32,
    pub milk: Milk,
}

pub const BLACK: Look = Look { foam: 0.0, milk: Milk::None };
/// Foam that's only here and there.
pub const PLAIN: Look = Look { foam: 0.45, milk: Milk::None };
pub const HERO: Look = Look { foam: 1.0, milk: Milk::Flower };

/// What someone gets who's that far ahead, or behind.
pub fn earned(balance: i16) -> Look {
    match balance {
        6.. => HERO,
        1.. => Look { foam: 1.0, milk: Milk::Rings },
        0 => PLAIN,
        -5.. => Look { foam: 0.3, milk: Milk::None },
        _ => Look { foam: 0.12, milk: Milk::None },
    }
}

pub struct Brew {
    to: Look,
    /// What's poured, which changes once none of it can be seen.
    milk: Milk,
    foam: Spring,
    /// How far the milk has spread, and how much of it is left.
    spread: Spring,
    left: Spring,
    /// To and fro.
    slosh: Spring,
    /// How long ago each started, in ms. They start later if that's less than 0.
    ripples: [f32; 3],
    quiet: u32,
}

impl Brew {
    pub const fn new() -> Brew {
        Brew {
            to: BLACK,
            milk: Milk::None,
            foam: Spring::new(0.0, 6.5),
            spread: Spring::new(0.0, 5.2),
            left: Spring::new(0.0, 13.0),
            slosh: Spring::bouncy(0.0, 6.0, 0.6),
            ripples: [RIPPLE_MS; 3],
            quiet: 0,
        }
    }

    /// Black, for someone who just came.
    pub fn empty(&mut self) {
        *self = Brew::new();
    }

    pub fn push(&mut self, by: i32) {
        self.slosh.speed += by.clamp(-3, 3) as f32 * 0.5;
    }

    /// So many, one after the other.
    pub fn ripple(&mut self, count: usize) {
        for i in 0..count {
            self.ripples.rotate_right(1);
            self.ripples[0] = i as f32 * -170.0;
        }
    }

    /// `stirs` is whether they're on their way to someone else.
    pub fn step(&mut self, by: Step, to: Look, stirs: bool) -> bool {
        self.to = to;
        self.quiet = if stirs { 0 } else { self.quiet.saturating_add(by.ms) };
        let rests = self.quiet >= QUIET_MS || by.calm;
        self.foam.to = if rests { to.foam } else { PLAIN.foam };
        self.left.to = (rests && to.milk == self.milk) as u32 as f32;
        if rests && to.milk != self.milk && self.left.at < 0.03 {
            self.milk = to.milk;
            self.spread.jump(0.0);
            self.left.jump(1.0);
        }
        self.spread.to = 1.0;
        let mut moving = !rests;
        for ms in self.ripples.iter_mut().filter(|ms| **ms < RIPPLE_MS) {
            *ms = if by.calm { RIPPLE_MS } else { *ms + by.ms as f32 };
            moving = true;
        }
        for spring in [&mut self.foam, &mut self.spread, &mut self.left, &mut self.slosh] {
            moving |= spring.step(by);
        }
        moving || self.milk != to.milk
    }

    /// How light foam is where there's that much of it.
    fn foam(&self, much: f32) -> f32 {
        // Below this, there's none.
        let foam = self.foam.at;
        let edge = if foam < PLAIN.foam { 1.11 - foam * 1.22 } else { 0.56 - (foam - PLAIN.foam) * 0.82 } + self.slosh.at;
        let light = ease(edge - 0.19, edge + 0.19, much);
        // Its rim is the thickest of it.
        let rim = 1.0 - (ease(edge - 0.03, edge + 0.12, much) * 2.0 - 1.0).abs();
        0.115 + light * (0.33 + (much - 0.5) * 0.14) + rim * 0.07
    }

    /// How much lighter it is `far` from where the milk comes in.
    fn milk(&self, far: f32) -> f32 {
        let (spread, left) = (self.spread.at, self.left.at.clamp(0.0, 1.0));
        let poured = match self.milk {
            Milk::None => 0.0,
            Milk::Rings => {
                let wave = sine((far - (1.0 - spread) * 30.0) * (TAU / 13.5)) * 0.5 + 0.5;
                let front = ease(0.0, 26.0, 56.0 + spread * 150.0 - far);
                (wave * wave * 0.19 - 0.045) * ease(60.0, 70.0, far) * front * left
            }
            Milk::Flower => {
                // Each comes out from under the picture, and gets thinner on its
                // way. What's stirred gets thinner too.
                let wave = sine((far - 50.0 - (1.0 - spread) * 50.0) * (TAU / 24.0) - 1.3);
                let thin = ease(50.0, 125.0, far) * 0.85 - 0.55 + (1.0 - left) * 1.5;
                let front = ease(0.0, 16.0, 56.0 + spread * 104.0 - far) * (1.0 - ease(140.0, 158.0, far));
                let milk = ease(thin - 0.55, thin + 0.55, wave) * ease(60.0, 66.0, far);
                (milk * 0.4 * (left * 1.3).min(1.0) - (1.0 - milk) * 0.05 * left * ease(60.0, 90.0, far)) * front
            }
        };
        let ripples = self.ripples.iter().filter(|ms| (0.0..RIPPLE_MS).contains(*ms)).map(|ms| {
            let part = ms / RIPPLE_MS;
            let off = (far - 50.0 - part * 125.0) * (1.0 / 9.0);
            // As good as the slope of a bell.
            let bell = 1.0 / (1.0 + off * off);
            -off * bell * bell * 0.34 * (1.0 - part)
        });
        poured + ripples.sum::<f32>()
    }

    pub fn draw(&self, l: &mut List) {
        let Some(maps) = assets::cups() else {
            // They're still being painted.
            l.fill(Rect::SCREEN, rgb(0x1a0a04), 32);
            return l.arc(Arc { outer: 180 * 16, inner: 168 * 16, start: 0, sweep: 65536 }, rgb(0xeddcc5), 32);
        };
        let map = &maps[if self.milk == Milk::Flower { cup::PETALS } else { cup::RINGS }];
        l.cup(Cup::new(map, |much| self.foam(much), |far| self.milk(far)), 32);
    }
}
