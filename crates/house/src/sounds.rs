//! Rain, waves and the like, made up as they go: nothing repeats, there's no
//! gap, and nobody has to host them. A speaker gets one as a WAV of the length
//! someone chose. It fades out by itself, so nothing here has to stop it.

use alloc::format;
use alloc::string::String;
use core::net::Ipv4Addr;

use shell::Sound;
use shell::gfx::trig::sin;

use crate::chime;

const FOLDER: &str = "/ambiance/";
const RATE: u32 = 22_050;
const HEAD: usize = 44;
/// The most a speaker can be asked to play. A WAV can't be over 4 GB.
const MOST_MINUTES: u16 = 12 * 60;

/// Where a speaker gets it from a knob at that address.
pub fn address(knob: Ipv4Addr, sound: Sound, minutes: u16) -> String {
    format!("http://{knob}{FOLDER}{}-{minutes}.wav", sound.id())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Piece {
    pub sound: Sound,
    minutes: u16,
}

impl Piece {
    /// From what `address` gives, or just the end of it.
    pub fn parse(url: &str) -> Option<Piece> {
        let (id, minutes) = url.split_once(FOLDER)?.1.strip_suffix(".wav")?.split_once('-')?;
        let sound = Sound::ALL.into_iter().find(|s| s.id() == id)?;
        let minutes = minutes.parse().ok().filter(|m| (1..=MOST_MINUTES).contains(m))?;
        Some(Piece { sound, minutes })
    }

    /// In bytes, head and all.
    pub fn length(&self) -> usize {
        HEAD + self.samples() as usize * 2
    }

    fn samples(&self) -> u32 {
        self.minutes as u32 * 60 * RATE
    }

    pub fn head(&self) -> [u8; HEAD] {
        chime::wav(RATE as usize, self.length())
    }

    /// The sound itself, from this byte of the file on.
    pub fn from(&self, byte: usize) -> Play {
        let of = self.samples();
        Play::new(self.sound, (byte.saturating_sub(HEAD) / 2) as u32, of)
    }
}

/// How far a filter that lets through what's below `hz` goes with each sample.
const fn pole(hz: f32) -> f32 {
    let w = hz * core::f32::consts::TAU / RATE as f32;
    w / (1.0 + w)
}

/// Lets through what's low.
#[derive(Clone, Copy, Default)]
struct Low(f32);

impl Low {
    #[inline(always)]
    fn go(&mut self, x: f32, pole: f32) -> f32 {
        self.0 += (x - self.0) * pole;
        self.0
    }
}

/// Lets through what's around one pitch.
#[derive(Clone, Copy, Default)]
struct Band {
    low: f32,
    band: f32,
}

impl Band {
    #[inline(always)]
    fn go(&mut self, x: f32, hz: f32, damp: f32) -> f32 {
        let f = hz * core::f32::consts::TAU / RATE as f32;
        self.low += f * self.band;
        self.band += f * (x - self.low - damp * self.band);
        self.band
    }
}

/// A drop or a bubble: a note that's gone at once.
#[derive(Clone, Copy, Default)]
struct Drop {
    turn: u32,
    step: u32,
    /// It gets higher as it shrinks.
    rise: u32,
    loud: f32,
    fades: f32,
}

/// The sea comes in and goes out.
#[derive(Clone, Copy, Default)]
struct Wave {
    /// 0..1, and by how much it goes on in a sample.
    at: f32,
    step: f32,
    height: f32,
    water: Low,
    foam: Low,
}

const DROPS: usize = 10;
/// Whatever changes slowly does so this often.
const SLOW: u32 = 64;

pub struct Play {
    sound: Sound,
    at: u32,
    from: u32,
    of: u32,
    seed: u32,
    lows: [Low; 5],
    bands: [Band; 2],
    drops: [Drop; DROPS],
    waves: [Wave; 2],
    /// Wander between 0 and 1, and where they're on their way to.
    drift: [f32; 3],
    toward: [f32; 3],
    loud: f32,
    crackle: f32,
    dies: f32,
}

impl Play {
    fn new(sound: Sound, at: u32, of: u32) -> Play {
        let mut play = Play {
            sound,
            at,
            from: at,
            of,
            seed: 0x2545_f491 ^ at.wrapping_mul(0x9e37_79b9) | 1,
            lows: Default::default(),
            bands: Default::default(),
            drops: Default::default(),
            waves: Default::default(),
            drift: [0.5; 3],
            toward: [0.5; 3],
            loud: 0.0,
            crackle: 0.0,
            dies: 0.0,
        };
        for (i, wave) in play.waves.iter_mut().enumerate() {
            (wave.at, wave.step, wave.height) = (i as f32 * 0.55, 1.0 / (10.0 * RATE as f32), 0.8);
        }
        play
    }

    /// -1..1, and all that's in between is as likely.
    #[inline(always)]
    fn noise(&mut self) -> f32 {
        self.bits() as i32 as f32 * (1.0 / 2_147_483_648.0)
    }

    #[inline(always)]
    fn bits(&mut self) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed
    }

    fn chance(&mut self) -> f32 {
        self.bits() as f32 * (1.0 / 4_294_967_296.0)
    }

    /// The next of it, as 16-bit samples. Says how many bytes that is: none
    /// once it's over.
    pub fn fill(&mut self, out: &mut [u8]) -> usize {
        let n = ((out.len() / 2) as u32).min(self.of.saturating_sub(self.at));
        for to in out.as_chunks_mut::<2>().0.iter_mut().take(n as usize) {
            if self.at.is_multiple_of(SLOW) || self.at == self.from {
                self.slowly();
            }
            let v = match self.sound {
                Sound::Rain => self.rain(),
                Sound::Waves => self.sea(),
                Sound::Stream => self.stream(),
                Sound::Wind => self.wind(),
                Sound::Fire => self.fire(),
                Sound::Noise => self.brown(),
            };
            *to = (((v * self.loud).clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes();
            self.at += 1;
        }
        n as usize * 2
    }

    fn slowly(&mut self) {
        const HERE: f32 = SLOW as f32 / RATE as f32;
        // In over two seconds, and out over the last quarter.
        let since = (self.at - self.from) as f32 / (2 * RATE) as f32;
        let left = (self.of - self.at) as f32 / (self.of / 4).min(10 * 60 * RATE) as f32;
        let part = since.min(left).clamp(0.0, 1.0);
        self.loud = part * part;
        for i in 0..self.drift.len() {
            // Somewhere else every few seconds, and never in a hurry.
            if self.chance() < HERE / 4.0 {
                self.toward[i] = self.chance();
            }
            self.drift[i] += (self.toward[i] - self.drift[i]) * HERE * 0.7;
        }
        // How many of them fall in a second.
        let drops = match self.sound {
            Sound::Rain => 70.0 + 50.0 * self.drift[0],
            Sound::Stream => 26.0 + 22.0 * self.drift[0],
            _ => 0.0,
        };
        if self.chance() < drops * HERE {
            self.drip();
        }
        if self.sound == Sound::Fire {
            // They come in flurries.
            let many = 2.0 + 26.0 * self.drift[1] * self.drift[1] * self.drift[1];
            if self.chance() < many * HERE {
                let hard = self.chance();
                self.crackle = 0.10 + 1.5 * hard * hard * hard * hard;
                self.dies = 1.0 - pole(90.0 + 500.0 * self.chance());
            }
        }
    }

    /// Another one falls, in the place of one that's gone.
    fn drip(&mut self) {
        let (pitch, size, long) = (self.chance(), self.chance(), self.chance());
        let step = |hz: f32| (hz * (4_294_967_296.0 / RATE as f32)) as u32;
        let new = match self.sound {
            Sound::Rain => Drop {
                turn: 0,
                step: step(900.0 + 4200.0 * pitch * pitch),
                rise: 0,
                loud: 0.015 + 0.11 * size * size * size,
                fades: 1.0 - pole(35.0 + 90.0 * long),
            },
            _ => Drop {
                turn: 0,
                step: step(330.0 + 1100.0 * pitch * pitch),
                rise: step(0.05 + 0.22 * long),
                loud: 0.02 + 0.12 * size * size,
                fades: 1.0 - pole(4.0 + 12.0 * long),
            },
        };
        if let Some(drop) = self.drops.iter_mut().find(|d| d.loud < 0.002) {
            *drop = new;
        }
    }

    #[inline(always)]
    fn drops(&mut self) -> f32 {
        let mut sum = 0.0;
        for d in &mut self.drops {
            if d.loud >= 0.002 {
                sum += sin((d.turn >> 16) as u16) as f32 * (1.0 / 16_384.0) * d.loud;
                d.turn = d.turn.wrapping_add(d.step);
                d.step = d.step.wrapping_add(d.rise);
                d.loud *= d.fades;
            }
        }
        sum
    }

    #[inline(always)]
    fn rain(&mut self) -> f32 {
        let x = self.noise();
        let [a, b, c, d, _] = &mut self.lows;
        let top = d.go(a.go(x, const { pole(6500.0) }), const { pole(6500.0) });
        let hiss = top - b.go(top, const { pole(700.0) });
        let body = c.go(x, const { pole(420.0) });
        hiss * (0.24 + 0.08 * self.drift[1]) + body * 0.42 + self.drops()
    }

    #[inline(always)]
    fn sea(&mut self) -> f32 {
        let x = self.noise();
        let mut sum = self.lows[0].go(x, const { pole(130.0) }) * 0.85;
        for i in 0..self.waves.len() {
            let mut w = self.waves[i];
            w.at += w.step;
            if w.at >= 1.0 {
                // No two of them are the same.
                (w.at, w.step) = (0.0, 1.0 / ((8.0 + 6.0 * self.chance()) * RATE as f32));
                w.height = 0.55 + 0.45 * self.chance();
            }
            // It takes a third of the time to come in.
            let up = if w.at < 0.34 { w.at / 0.34 } else { (1.0 - w.at) / 0.66 };
            let up = if w.at < 0.34 { up * up * (3.0 - 2.0 * up) } else { up * up };
            let swell = up * w.height;
            let y = self.noise();
            let water = w.water.go(y, 0.03 + 0.10 * swell);
            let foam = w.foam.go(y, 0.72) - water;
            sum += (water * 1.15 + foam * 0.20 * swell) * swell;
            self.waves[i] = w;
        }
        sum
    }

    #[inline(always)]
    fn stream(&mut self) -> f32 {
        let x = self.noise();
        let [a, b, c, ..] = &mut self.lows;
        let top = a.go(x, const { pole(2200.0) });
        let bed = top - b.go(top, const { pole(500.0) });
        bed * (0.20 + 0.08 * self.drift[1]) + c.go(x, const { pole(260.0) }) * 0.30 + self.drops()
    }

    #[inline(always)]
    fn wind(&mut self) -> f32 {
        let x = self.noise();
        let [gust, high, whistle] = self.drift;
        let low = self.lows[0].go(x, const { pole(170.0) });
        let main = self.bands[0].go(x, 210.0 + 420.0 * gust, 0.45);
        let thin = self.bands[1].go(x, 560.0 + 620.0 * high, 0.16);
        low * (0.35 + 0.5 * gust) + main * (0.05 + 0.32 * gust * gust) + thin * 0.045 * whistle * gust
    }

    #[inline(always)]
    fn fire(&mut self) -> f32 {
        let x = self.noise();
        let [a, b, c, d, _] = &mut self.lows;
        let roar = a.go(x, const { pole(110.0) }) * (0.9 + 0.7 * self.drift[0]);
        let mid = b.go(x, const { pole(900.0) });
        let breath = (mid - c.go(mid, const { pole(250.0) })) * (0.10 + 0.14 * self.drift[2]);
        self.crackle *= self.dies;
        let snap = d.go(x * self.crackle, const { pole(5200.0) });
        roar + breath + snap
    }

    #[inline(always)]
    fn brown(&mut self) -> f32 {
        let x = self.noise();
        let [a, b, ..] = &mut self.lows;
        a.go(x, const { pole(55.0) }) * 1.9 + b.go(x, const { pole(420.0) }) * 0.30
    }
}
