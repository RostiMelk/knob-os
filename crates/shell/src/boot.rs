//! What there is to see from switching it on until the network, the time and
//! what the speakers do are all there. Otherwise each of them would change the
//! screen as it came in.

use gfx::flower::{Flower, LONG, PETALS, Petal};
use gfx::{List, W};

use crate::anim::{Spring, Step, lerp, out, sine, smooth};
use crate::assets::TEXT_16;
use crate::host::Event;
use crate::{WHITE, stage};

/// Any shorter, and it would only flash by.
const LEAST_MS: u32 = 1800;
/// Not every home has speakers. Those that are there have answered by then,
/// counted from when it's online.
const SPEAKERS_MS: u32 = 4000;
/// After this long it says what it waits for.
const SAY_MS: u32 = 7000;
/// And then it goes on without: sooner if no network it knows is around.
const MOST_MS: u32 = 20_000;
const NOWHERE_MS: u32 = 12_000;

/// What it waits for.
#[derive(Clone, Copy)]
enum Part {
    Preferences,
    Network,
    Time,
    Speakers,
}

const PARTS: u32 = 4;
const OPEN: usize = 8;

pub struct Boot {
    on: bool,
    /// In ms: how long it has been on, since something came in, and since it was
    /// online.
    time: u32,
    waited: u32,
    online: u32,
    /// The parts that are there, as bits.
    there: u32,
    /// Which speakers it belongs to is known, and what they do comes next.
    home: bool,
    nowhere: bool,
    calm: bool,
    /// How far the flower has opened, of 1.
    open: Spring,
    seen: Spring,
}

impl Boot {
    pub const fn new() -> Boot {
        Boot {
            on: false,
            time: 0,
            waited: 0,
            online: 0,
            there: 0,
            home: false,
            nowhere: false,
            calm: false,
            open: Spring::bouncy(0.0, 9.0, 0.35),
            seen: Spring::new(0.0, 16.0),
        }
    }

    pub fn start(&mut self) {
        *self = Boot { on: true, ..Boot::new() };
        self.seen.jump(1.0);
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// For a moment longer than that.
    pub fn is_visible(&self) -> bool {
        self.seen.at > 0.0
    }

    pub fn end(&mut self) {
        self.on = false;
        self.seen.to = 0.0;
    }

    fn has(&self, part: Part) -> bool {
        self.there & 1 << part as u32 != 0
    }

    fn came(&mut self, part: Part) {
        if !self.has(part) {
            self.there |= 1 << part as u32;
            self.waited = 0;
        }
    }

    pub fn event(&mut self, e: &Event) {
        match e {
            Event::Preferences(_) => self.came(Part::Preferences),
            Event::Wifi { bars, .. } => {
                self.nowhere = *bars == 0;
                if !self.nowhere {
                    self.came(Part::Network);
                }
            }
            Event::Time(_) => self.came(Part::Time),
            Event::Home(home) => self.home = home.is_some(),
            Event::Track { .. } | Event::State(_) if self.home => self.came(Part::Speakers),
            // Nobody has set it up yet.
            Event::Setup(_) => self.end(),
            _ => {}
        }
    }

    pub fn tick(&mut self, by: Step) {
        self.calm = by.calm;
        self.time += by.ms;
        self.waited += by.ms;
        if self.has(Part::Network) {
            self.online += by.ms;
        }
        if self.online > SPEAKERS_MS {
            self.came(Part::Speakers);
        }
        let count = self.there.count_ones();
        // Always a little on the way to the next one.
        let more = if by.calm || count == PARTS { 0.0 } else { 0.75 * out(self.waited as f32 / 6000.0) };
        self.open.to = self.open.to.max((count as f32 + more) / PARTS as f32);
        self.open.step(by);
        let ready = count == PARTS && self.time > LEAST_MS && self.open.at > 0.985;
        if ready || self.time > if self.nowhere { NOWHERE_MS } else { MOST_MS } {
            self.end();
        }
        self.seen.step(by);
        // The last of it is too faint to wait for.
        if !self.on && self.seen.at < 0.06 {
            self.seen.jump(0.0);
        }
    }

    pub fn draw(&self, l: &mut List) {
        let (seen, gone) = (self.seen.at, 1.0 - self.seen.at);
        let risen = smooth(self.time as f32 / 500.0);
        let time = if self.calm { 0.0 } else { self.time as f32 / 1000.0 };
        let mut petals = [Petal::NONE; PETALS];
        for (i, petal) in petals[..OPEN].iter_mut().enumerate() {
            let nth = i as f32;
            let open = smooth((self.open.at * 9.2 - nth) * 0.77);
            let size = lerp(0.24, 1.0, open) * lerp(0.6, 1.0, risen) * (1.0 - 0.3 * gone) * (1.0 + 0.03 * sine(time * 3.0 + nth * 0.8));
            let turn = nth / OPEN as f32 + time * 0.035 + gone * 0.06;
            *petal = Petal {
                turn: (turn * 65536.0) as u32 as u16,
                long: (size * 108.0 * 16.0) as u16,
                wide: (size * lerp(0.5, 1.0, open) * 30.0 * 16.0) as u16,
                paint: (i % 3) as u8,
                alpha: (risen * seen * lerp(14.0, 27.0, open) + 0.5) as u8,
            };
        }
        let paints = [[0xffb36b, 0xff7a59, 0xff4f8c], [0xffc98a, 0xff8f7a, 0xd05cf0], [0xffb36b, 0xff6a8a, 0x8a6bff]];
        l.flower(W * 8, W * 8, &Flower { leaf: &LONG, petals, paints }, 32);
        if self.time > SAY_MS {
            let what = if self.has(Part::Network) { "Almost there" } else { "Looking for Wi-Fi" };
            let alpha = smooth((self.time - SAY_MS) as f32 / 400.0) * seen * stage::QUIET as f32;
            stage::line(l, 318, TEXT_16, what, WHITE, alpha as u32);
        }
    }
}
