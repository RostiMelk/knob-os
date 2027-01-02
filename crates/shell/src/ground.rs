//! What's behind everything, and how it turns into something else.

use gfx::glow::{COLORS, blend};
use gfx::{Glow, List, Rect, W, Zoom, rgb};

use crate::anim::{Spring, Step, fade, out, smooth};
use crate::color::Tint;

#[derive(Clone, Copy, PartialEq)]
pub enum Ground {
    Plain(u16),
    Lit(Glow),
    /// That too, but whoever asks for it has it change little by little.
    Live(Glow),
}

/// As fine as the screen has it.
pub fn whole(color: u16) -> u32 {
    let (r, g, b) = (color as u32 >> 11, color as u32 >> 5 & 63, color as u32 & 31);
    (r * 255 / 31) << 16 | (g * 255 / 63) << 8 | b * 255 / 31
}

impl Ground {
    fn glow(&self) -> Glow {
        match self {
            Ground::Plain(color) => Glow::plain(whole(*color)),
            Ground::Lit(glow) | Ground::Live(glow) => *glow,
        }
    }

    /// How many steps to another one are fine enough to look like none, for each
    /// has the whole screen drawn again.
    fn steps(&self, to: &Ground) -> f32 {
        const FINE: i32 = 8;
        let (a, b) = (self.glow(), to.glow());
        let apart = |a: u32, b: u32| [16, 8, 0].map(|shift| ((a >> shift & 255) as i32 - (b >> shift & 255) as i32).abs());
        let most = a.colors.iter().zip(&b.colors).flat_map(|(a, b)| apart(*a, *b)).max().unwrap_or(0);
        (most / FINE).max(1) as f32
    }

    fn toward(&self, to: &Ground, t: f32) -> Ground {
        match (self, to) {
            _ if t >= 1.0 => *to,
            _ if t <= 0.0 => *self,
            (Ground::Plain(a), Ground::Plain(b)) => Ground::Plain(fade(*a, *b, t)),
            (a, b) => Ground::Lit(a.glow().toward(&b.glow(), t)),
        }
    }

    /// One color for all of it.
    pub fn color(&self) -> u16 {
        match self {
            Ground::Plain(color) => *color,
            Ground::Lit(glow) | Ground::Live(glow) => rgb(glow.colors[COLORS * 2 / 3]),
        }
    }

    /// With less light, the nearer `t` is to 1.
    pub fn dimmed(&self, t: f32) -> Ground {
        self.toward(&Ground::Plain(self.color()), t)
    }

    pub fn draw(&self, l: &mut List) {
        match self {
            Ground::Plain(color) => l.fill(Rect::SCREEN, *color, 32),
            Ground::Lit(glow) | Ground::Live(glow) => match glow.is_plain() {
                Some(color) => l.fill(Rect::SCREEN, rgb(color), 32),
                None => l.glow(*glow, 32),
            },
        }
    }

    /// As round as the screen, on its way to an icon. All in 1/16 px.
    pub fn draw_icon(&self, l: &mut List, cx: i32, cy: i32, size: i32) {
        match self {
            Ground::Plain(color) => l.disc(cx, cy, size, *color, 32),
            Ground::Lit(glow) | Ground::Live(glow) => l.zoomed(Zoom { size: size / (W / 16), x: cx, y: cy }, |l| l.glow(*glow, 32)),
        }
    }
}

/// How long a wave takes, and until it has left the glass.
const WAVE_S: f32 = 1.25;
const GONE: f32 = 0.66;
/// Until whatever brought it is in place.
const DELAY: f32 = 0.1;
const FAR: f32 = 440.0;

pub struct Backdrop {
    pub to: Ground,
    from: Ground,
    share: Spring,
    steps: f32,
    /// What color runs out to the edge, and for how long it has, in seconds.
    wave: Option<(Tint, f32)>,
}

impl Backdrop {
    pub const fn new(color: u16) -> Backdrop {
        Backdrop { to: Ground::Plain(color), from: Ground::Plain(color), share: Spring::new(1.0, 15.0), steps: 1.0, wave: None }
    }

    pub fn jump(&mut self, to: Ground) {
        (self.to, self.from, self.wave) = (to, to, None);
        self.share.jump(1.0);
    }

    /// If it changes `with` a color, that takes it along to the edge.
    pub fn tick(&mut self, to: Ground, with: Option<Tint>, by: Step) -> bool {
        match (&self.to, &to) {
            (a, b) if a == b => {}
            (Ground::Live(_), Ground::Live(_)) => self.to = to,
            _ => {
                self.from = self.now();
                self.to = to;
                self.steps = self.from.steps(&to);
                self.share.jump(0.0);
                self.share.to = 1.0;
                self.wave = with.filter(|_| !by.calm).map(|tint| (tint, -DELAY));
            }
        }
        if let Some((_, t)) = &mut self.wave {
            *t += by.ms as f32 / 1000.0;
            if *t < WAVE_S * GONE {
                return true;
            }
            self.wave = None;
            self.share.jump(1.0);
        }
        self.share.step(by)
    }

    pub fn now(&self) -> Ground {
        let Some((tint, t)) = self.wave else {
            // A little after the rest, or one frame would have to do it all.
            let t = (self.share.at * 3.0 - 2.0).max(0.0);
            return self.from.toward(&self.to, (t * self.steps + 0.5) as i32 as f32 / self.steps);
        };
        if t <= 0.0 {
            return self.from;
        }
        let (from, to) = (self.from.glow(), self.to.glow());
        let center = if to.is_plain().is_some() { from } else { to };
        let edge = out(t / WAVE_S) * FAR;
        let strong = 1.0 - smooth((t - 0.3) / 0.7);
        let apart = center.r as f32 / (COLORS as f32 - 1.0) / edge.max(1.0);
        let vivid = 0.25 + 0.75 * tint.vivid();
        let colors = core::array::from_fn(|i| {
            let at = i as f32 * apart;
            let (inner, outer) = (to.colors[i], from.colors[i]);
            // What comes along, from the inside out.
            let band = [
                (0.34, inner), (0.54, blend(tint.dark, tint.light, 0.45)), (0.7, tint.light), (0.77, tint.pale),
                (0.84, tint.light), (0.92, blend(tint.dark, tint.light, 0.3)), (1.0, outer),
            ];
            if at <= band[0].0 {
                return inner;
            }
            let Some(two) = band.array_windows::<2>().find(|two| at < two[1].0) else { return outer };
            let color = blend(two[0].1, two[1].1, (at - two[0].0) / (two[1].0 - two[0].0));
            blend(if at < 0.77 { inner } else { outer }, color, strong * vivid)
        });
        Ground::Lit(Glow { colors, ..center })
    }
}
