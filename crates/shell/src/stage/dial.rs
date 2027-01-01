//! The volume, as marks around the edge that dance to what plays.

use gfx::glow::blend;
use gfx::{List, MARKS, Ring, Tick, rgb};

use crate::anim::{Spring, Step, lerp, sine};
use crate::app::Ability;
use crate::host::{Source, State};
use crate::services::Services;

/// From lower left to lower right, as many as are lit at full volume; the gap
/// is at the bottom.
const ALL: usize = 46;
const START: u16 = 40960;
const REST_MS: u32 = 1100;
/// Long enough for a look at the number while the knob rests in a hand.
const WIDTH: i32 = 83;
/// From the edge of the glass, in px.
const OUT: f32 = 8.0;
/// How much later than the top the ends stand up, or lie down.
const SPREAD_MS: f32 = 330.0;
/// What a new song does runs through them this fast.
const PER_MARK_MS: f32 = 9.0;
const PUSH: f32 = 210.0;

pub struct Dial {
    /// Sweeps in once the app it's around has arrived.
    open: Spring,
    value: Spring,
    bold: Spring,
    seen: Spring,
    turned_at: u32,
    /// The number is worth showing.
    pub turned: bool,
    /// How long each is, in px.
    long: [Spring; ALL],
    /// They dance, and since when that's been so, in ms.
    dances: bool,
    since: f32,
    /// How long they've danced, in seconds.
    t: f32,
    /// The song they were told about, and how far its push has come.
    start: u32,
    push: Option<(f32, bool)>,
    /// How much the cover moves with them, of 1.
    lively: Spring,
}

/// What they know of the one they dance to: nothing. It only has to look like
/// it, for the sound never comes through here.
fn beat(t: f32) -> f32 {
    sine(t * 3.1).abs()
}

impl Dial {
    pub const fn new() -> Dial {
        Dial {
            open: Spring::new(0.0, 18.0),
            value: Spring::new(-1.0, 50.0),
            bold: Spring::new(0.0, 30.0),
            seen: Spring::new(1.0, 24.0),
            turned_at: 0,
            turned: false,
            long: [Spring::bouncy(0.0, 15.0, 0.36); ALL],
            dances: false,
            since: 1e4,
            t: 0.0,
            start: 0,
            push: None,
            lively: Spring::new(0.0, 12.0),
        }
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        s.volume_by(by);
        self.turned_at = s.now();
        self.turned = s.modules.offers(Ability::Speakers);
    }

    /// `still` while the app fills the screen. The volume belongs to the edge of
    /// the glass, so it goes as the app leaves that and returns when it's back.
    /// `watched` is whether there's a point in dancing.
    pub fn tick(&mut self, by: Step, around: bool, still: bool, watched: bool, s: &Services) -> bool {
        if !around {
            self.open.jump(0.0);
        }
        self.open.to = around as i32 as f32;
        let volume = s.playback.volume as f32 / 100.0;
        if self.value.to < 0.0 {
            self.value.jump(volume);
        }
        self.value.to = volume;
        self.turned &= s.now().wrapping_sub(self.turned_at) < REST_MS;
        self.bold.to = self.turned as i32 as f32;
        // Slower down than up.
        self.bold.rate = if self.turned { 40.0 } else { 16.0 };
        // Ticks on while the timeout runs, or it would never end.
        self.seen.to = still as i32 as f32;
        if !still {
            self.seen.jump(0.0);
        }
        let settling = self.seen.step(by) | self.open.step(by) | self.value.step(by) | self.bold.step(by) | self.turned;
        // Nothing of it moves under something else.
        let moves = around && still && !s.covered;
        settling | moves && self.dance(by, watched && !by.calm, s)
    }

    fn dance(&mut self, by: Step, watched: bool, s: &Services) -> bool {
        let p = &s.playback;
        let dances = watched && p.state == State::Playing && p.volume > 0;
        if dances != self.dances {
            (self.dances, self.since) = (dances, 0.0);
        }
        if core::mem::replace(&mut self.start, p.starts) != p.starts {
            self.push = Some((0.0, p.back));
        }
        let ms = by.ms as f32;
        self.since += ms;
        // To fall asleep to, they only breathe.
        let slow = matches!(p.source, Source::Sound(_));
        self.t += ms / 1000.0 * if slow { 0.22 } else { 1.0 };
        let (t, beat) = (self.t, beat(self.t));
        let before = self.push.map(|(at, _)| at / PER_MARK_MS);
        if let Some((at, _)) = &mut self.push {
            *at += ms;
        }
        let bold = self.bold.at.clamp(0.0, 1.0);
        let lit = self.value.at * ALL as f32;
        let mut busy = self.since < SPREAD_MS || dances;
        // The chip takes long to divide.
        const ACROSS: f32 = 2.0 / (ALL - 1) as f32;
        const TURN: f32 = core::f32::consts::TAU / MARKS as f32;
        for (i, long) in self.long.iter_mut().enumerate() {
            let side = (i as f32 * ACROSS - 1.0).abs();
            let up = if self.since > side * SPREAD_MS { self.dances } else { !self.dances };
            // Less towards the ends, where the words are.
            let room = ((1.0 - side) * 2.4).clamp(0.16, 1.0);
            let wave = |around: f32, speed: f32| 0.5 + 0.5 * sine(i as f32 * around * TURN + t * speed);
            let dance = if up { 5.3 + (wave(5.0, -3.3) * 11.0 + wave(3.0, 2.1) * 7.5) * (0.55 + 0.45 * beat) * (0.85 + 0.4 * self.value.at) } else { 0.0 };
            let dance = if slow { dance * 0.4 } else { dance };
            let told = if (i as f32) < lit { 15.0 } else { 3.0 };
            long.to = lerp(2.0 + dance * room, told, bold);
            if let (Some((at, back)), Some(before)) = (self.push, before) {
                let place = if back { ALL - 1 - i } else { i } as f32;
                if !by.calm && (before..at / PER_MARK_MS).contains(&place) {
                    long.speed += PUSH * (0.4 + 0.6 * room);
                }
            }
            busy |= long.step(by);
        }
        if self.push.is_some_and(|(at, _)| at > PER_MARK_MS * ALL as f32) {
            self.push = None;
        }
        self.lively.to = (dances && !slow) as i32 as f32;
        busy | self.lively.step(by) | self.push.is_some()
    }

    /// How much larger the cover is right now, of 1.
    pub fn bop(&self) -> f32 {
        self.lively.at * beat(self.t)
    }

    pub fn draw(&self, l: &mut List, s: &Services) {
        let (open, seen) = (self.open.at, self.seen.at);
        if open < 0.01 || seen < 0.02 {
            return;
        }
        let tint = s.playback.tint;
        let lit = self.value.at * ALL as f32;
        let mut ring = Ring { turn: START, width: WIDTH, ..Ring::NONE };
        for (i, (to, long)) in ring.ticks.iter_mut().zip(&self.long).enumerate() {
            let there = (open * (ALL + 6) as f32 - i as f32).clamp(0.0, 1.0);
            let on = (lit - i as f32).clamp(0.0, 1.0);
            let long = long.at.max(0.5);
            *to = Tick {
                out: (OUT * 8.0) as u16,
                long: (long * there * 8.0) as u16,
                color: rgb(blend(tint.light, tint.pale, (long - 2.0) * 0.05)),
                alpha: (lerp(11.0, 32.0, on) * there * seen) as u8,
            };
        }
        l.ring(&ring, 32);
    }
}
