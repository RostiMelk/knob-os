use gfx::trig::direction;
use gfx::web::{RINGS, SIDES as WEB_SIDES};
use gfx::{H, List, W, Web, mix, rgb};

use crate::anim::{Spring, Step, fade, lerp};
use crate::app::{App, Stays};
use crate::assets::{TEXT_16, TEXT_22, TITLE_28};
use crate::ground::Ground;
use crate::host::{Haptic, Preferences};
use crate::services::Services;
use crate::stage::{self, ORANGE, QUIET, SOFT};
use crate::text::Str;
use crate::{BLACK, WHITE};

const SIDES: i32 = WEB_SIDES as i32;
/// One of the sides, in turns.
const SIDE: f32 = 65536.0 / SIDES as f32;

// How far things are from the middle: px to the flat of a side.
/// The one in the middle during a round, and when there's something to read.
const SHUT: f32 = 30.0;
const OPEN: f32 = 112.0;
/// The arrow, from the edge of that.
const TAIL: f32 = 10.0;
const TIP: f32 = 18.0;
const WIDE: f32 = 8.0;
/// Walls hit the arrow from here to here, which is a little less than it is long.
const HIT: f32 = SHUT + TIP;
const PAST: f32 = SHUT + TAIL;
const THICK: f32 = 16.0;
/// What a wall leaves behind on its way in.
const TRAIL: f32 = 24.0;
/// Out of sight.
const FAR: f32 = 184.0;

/// How long everything stands still after a hit.
const HIT_MS: u32 = 500;
/// After a pause it takes this long to be at full speed again.
const RESUME_MS: f32 = 900.0;
const THEME_MS: u32 = 10_000;

/// The ground, the lighter half of it, and the walls.
const THEMES: [[u16; 3]; 6] = [
    [rgb(0x160f30), rgb(0x211845), rgb(0xa58cff)],
    [rgb(0x2a0c26), rgb(0x3c1537), rgb(0xff7fd0)],
    [rgb(0x2c0f10), rgb(0x40191a), rgb(0xff7d6b)],
    [rgb(0x281804), rgb(0x3a2508), rgb(0xffb84a)],
    [rgb(0x06221e), rgb(0x0c332d), rgb(0x52e6c6)],
    [rgb(0x0a1a35), rgb(0x12284c), rgb(0x62b4ff)],
];

/// Walls that come one after another.
struct Pattern {
    /// A bit for each side with a wall.
    walls: u8,
    rows: u8,
    /// How many sides further on the next row is, or any.
    step: Option<i32>,
}

/// The first ones come first; the rest join in as a round goes on.
const PATTERNS: [Pattern; 6] = [
    Pattern { walls: 0b001001, rows: 3, step: None },
    Pattern { walls: 0b000111, rows: 4, step: Some(3) },
    Pattern { walls: 0b011011, rows: 4, step: None },
    Pattern { walls: 0b010101, rows: 5, step: Some(1) },
    Pattern { walls: 0b011111, rows: 4, step: None },
    Pattern { walls: 0b011111, rows: 7, step: Some(1) },
];
const JOIN_MS: u32 = 5000;

#[derive(Clone, Copy)]
struct Ring {
    /// Its inner edge.
    at: f32,
    walls: u8,
}

fn has(walls: u8, side: i32) -> bool {
    walls >> side.rem_euclid(SIDES) & 1 == 1
}

fn turned(walls: u8, by: i32) -> u8 {
    (0..SIDES).filter(|side| has(walls, side - by)).fold(0, |all, side| all | 1 << side)
}

/// The most sides anyone who got past `from` has to turn to get past `to`.
fn way(from: u8, to: u8) -> i32 {
    let nearest = |side: i32| (0..=SIDES / 2).find(|by| !has(to, side + by) || !has(to, side - by)).unwrap_or(0);
    (0..SIDES).filter(|side| !has(from, *side)).map(nearest).max().unwrap_or(0)
}

/// The walls and the arrow between them. It knows nothing of the screen.
struct Round {
    ms: u32,
    /// The nearest first.
    rings: [Ring; RINGS],
    count: usize,
    /// How much further the walls come until the next ones appear.
    until: f32,
    next: u8,
    pattern: usize,
    rows: u8,
    way: i32,
    dice: u32,
    /// The side the arrow is on. It counts on past the last one.
    side: i32,
}

impl Round {
    const fn new() -> Round {
        Round { ms: 0, rings: [Ring { at: 0.0, walls: 0 }; RINGS], count: 0, until: 0.0, next: 0, pattern: 0, rows: 0, way: 1, dice: 1, side: 0 }
    }

    fn start(&mut self, seed: u32) {
        *self = Round { until: 40.0, dice: seed.wrapping_mul(0x9e37_79b9) | 1, side: self.side, ..Round::new() };
        self.next = self.walls();
    }

    fn roll(&mut self, n: u32) -> u32 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        (self.dice >> 8) % n
    }

    fn rings(&self) -> &[Ring] {
        &self.rings[..self.count]
    }

    /// Px per second.
    fn speed(&self) -> f32 {
        let s = self.ms as f32 / 1000.0;
        88.0 + 1.4 * s.min(70.0) + 0.25 * (s - 70.0).max(0.0).min(200.0)
    }

    /// Someone has this long for so many clicks.
    fn time_for(&self, clicks: i32) -> f32 {
        let hard = (self.ms as f32 / 75_000.0).min(1.0);
        lerp(0.46, 0.24, hard) + clicks as f32 * lerp(0.13, 0.08, hard)
    }

    fn walls(&mut self) -> u8 {
        if self.rows == 0 {
            // Not what it just was, unless that's all there is.
            let joined = (2 + self.ms / JOIN_MS).min(PATTERNS.len() as u32);
            self.pattern = (self.pattern + 1 + self.roll(joined - 1) as usize) % joined as usize;
            self.rows = PATTERNS[self.pattern].rows;
            self.way = if self.roll(2) == 0 { 1 } else { -1 };
            self.next = turned(PATTERNS[self.pattern].walls, self.roll(SIDES as u32) as i32);
        } else {
            let by = match PATTERNS[self.pattern].step {
                Some(by) => by * self.way,
                None => 1 + self.roll(SIDES as u32 - 1) as i32,
            };
            self.next = turned(self.next, by);
        }
        self.rows -= 1;
        self.next
    }

    /// Whether a wall is where the arrow would be on that side.
    fn blocked(&self, side: i32) -> bool {
        self.rings().iter().any(|r| r.at < HIT && r.at + THICK > PAST && has(r.walls, side))
    }

    /// Goes as far as there's no wall next to it. Says whether that's all the way.
    fn turn(&mut self, by: i32) -> bool {
        for _ in 0..by.abs() {
            if self.blocked(self.side + by.signum()) {
                return false;
            }
            self.side += by.signum();
        }
        true
    }

    /// Says whether some walls have gone by, or `None` if one hit the arrow.
    fn tick(&mut self, ms: u32) -> Option<bool> {
        self.ms += ms;
        let by = self.speed() * ms as f32 / 1000.0;
        let behind = |rings: &[Ring]| rings.iter().filter(|r| r.at + THICK <= PAST).count();
        let before = behind(self.rings());
        self.rings[..self.count].iter_mut().for_each(|r| r.at -= by);
        let passed = behind(self.rings()) > before;
        if self.count > 0 && self.rings[0].at + THICK + TRAIL <= SHUT {
            self.rings.copy_within(1.., 0);
            self.count -= 1;
        }
        self.until -= by;
        if self.until <= 0.0 && self.count < RINGS {
            let ring = Ring { at: FAR + self.until, walls: self.next };
            self.rings[self.count] = ring;
            self.count += 1;
            self.next = self.walls();
            let clear = self.speed() * self.time_for(way(ring.walls, self.next));
            self.until += THICK + clear + HIT - PAST;
        }
        (!self.blocked(self.side)).then_some(passed)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Now {
    /// Until someone taps. They can already turn.
    Waits,
    Plays,
    /// Since when, on the services' clock.
    Hit(u32),
}

pub struct AppMain {
    round: Round,
    now: Now,
    /// There's been one since it was opened.
    played: bool,
    /// It's better than any before.
    record: bool,
    /// How much of its speed it has.
    pace: f32,
    /// All of it turns: how far it is, in sides, how fast per second, and for how
    /// much longer it goes that way.
    turn: f32,
    spin: Spring,
    swings: f32,
    /// Where the arrow is on its way to its side.
    arrow: Spring,
    /// The one in the middle opens for something to read.
    open: Spring,
    /// It jumps a little when walls have gone by.
    beat: Spring,
    theme: usize,
    walls: (u16, Spring),
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            round: Round::new(),
            now: Now::Waits,
            played: false,
            record: false,
            pace: 1.0,
            turn: 0.0,
            spin: Spring::new(0.2, 3.0),
            swings: 0.0,
            arrow: Spring::new(0.0, 60.0),
            open: Spring::new(1.0, 15.0),
            beat: Spring::new(0.0, 18.0),
            theme: 0,
            walls: (THEMES[0][2], Spring::new(1.0, 6.0)),
        }
    }

    fn seconds(&self) -> u32 {
        self.round.ms / 1000
    }

    fn hit(&mut self, s: &mut Services) {
        self.now = Now::Hit(s.now());
        self.played = true;
        let best = self.seconds().min(u16::MAX as u32) as u16;
        self.record = best > s.preferences.best;
        if self.record {
            s.prefer(Preferences { best, ..s.preferences });
        }
        s.act(Haptic::Bump);
    }

    /// Where it is on the screen in 1/16 px: `out` px from the middle towards a
    /// side and `across` from there, along it.
    fn place(&self, side: f32, out: f32, across: f32) -> (i32, i32) {
        let (x, y) = direction(((self.turn + side) * SIDE) as i32 as u16);
        let (x, y) = (x as f32 / 1024.0, y as f32 / 1024.0);
        (W * 8 + (x * out - y * across) as i32, H * 8 + (y * out + x * across) as i32)
    }
}

impl App for AppMain {
    /// A round that was left goes on, but not at once.
    fn resume(&mut self) {
        self.pace = 0.0;
    }

    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.resume();
        if self.now != Now::Plays {
            (self.now, self.played, self.record) = (Now::Waits, false, false);
        }
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        match self.now {
            Now::Plays => {
                if !self.round.turn(by) {
                    s.act(Haptic::Bump);
                }
            }
            Now::Waits => self.round.side += by,
            Now::Hit(_) => {}
        }
        true
    }

    fn tap(&mut self, _x: i32, _y: i32, s: &mut Services) {
        if self.now == Now::Waits && (!self.played || self.open.at > 0.5) {
            self.round.start(s.now());
            (self.now, self.pace, self.swings) = (Now::Plays, 1.0, 1.5);
        }
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if self.now == Now::Waits { stage::BAR_R } else { stage::NO_BAR }
    }

    fn stays(&self, s: &Services) -> Stays {
        if self.now == Now::Plays && !s.covered { Stays::On } else { Stays::Briefly }
    }

    fn status(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if s.preferences.best > 0 {
            best(&mut out, s);
        }
        out
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if self.now == Now::Plays && s.covered {
            self.pace = 0.0;
            return false;
        }
        match self.now {
            Now::Hit(at) if s.now().wrapping_sub(at) < HIT_MS => return true,
            Now::Hit(_) => self.now = Now::Waits,
            Now::Plays => {
                self.pace = (self.pace + by.ms as f32 / RESUME_MS).min(1.0);
                match self.round.tick((by.ms as f32 * self.pace) as u32) {
                    Some(passed) => {
                        if passed {
                            self.beat.jump(1.0);
                            self.beat.to = 0.0;
                        }
                    }
                    None => self.hit(s),
                }
            }
            Now::Waits => {}
        }
        let plays = self.now != Now::Waits;
        self.open.to = !plays as i32 as f32;
        self.swings -= by.ms as f32 * self.pace / 1000.0;
        if self.swings <= 0.0 {
            // From one way to the other, more or less.
            self.swings = 1.6 + self.round.roll(30) as f32 / 10.0;
            let fast = (0.35 + self.round.ms as f32 / 60_000.0).min(1.4) * (0.6 + self.round.roll(80) as f32 / 100.0);
            self.spin.to = if !plays { 0.2 } else if self.spin.to > 0.0 { -fast } else { fast };
        }
        if !by.calm {
            self.spin.step(by);
            self.turn = (self.turn + self.spin.at * by.ms as f32 * self.pace.max(!plays as i32 as f32) / 1000.0) % SIDES as f32;
        }
        self.arrow.to = self.round.side as f32;
        self.arrow.step(by);
        self.open.step(by);
        self.beat.step(by);
        let theme = (self.round.ms / THEME_MS) as usize % THEMES.len();
        if theme != self.theme {
            (self.theme, self.walls.0) = (theme, self.color());
            self.walls.1.jump(0.0);
            self.walls.1.to = 1.0;
        }
        self.walls.1.step(by);
        !by.calm || plays
    }

    fn ground(&self, _s: &Services) -> Option<Ground> {
        Some(Ground::Plain(THEMES[self.theme][0]))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let [ground, light, _] = THEMES[self.theme];
        let out = lerp(SHUT, OPEN, self.open.at) + self.beat.at * 4.0;
        let fine = |px: f32| (px * 16.0) as i16;
        let mut web = Web {
            turn: (self.turn * SIDE) as i32 as u16,
            core: fine(out),
            rings: [0; RINGS],
            walls: [0; RINGS],
            thick: fine(THICK),
            trail: fine(TRAIL),
            strong: ((1.0 - self.open.at) * 32.0) as u8,
            ground: [light, ground],
            ink: self.color(),
            inside: mix(ground, BLACK, 8),
        };
        for (i, ring) in self.round.rings().iter().enumerate() {
            (web.rings[i], web.walls[i]) = (fine(ring.at), ring.walls);
        }
        l.web(web, 32);
        let [tip, right, left] = [(TIP, 0.0), (TAIL, WIDE), (TAIL, -WIDE)].map(|(far, across)| self.place(self.arrow.at, out + far, across));
        for end in [right, left] {
            l.bar(tip, end, 80, WHITE, 32);
        }
        self.words(l, s);
    }
}

impl AppMain {
    fn color(&self) -> u16 {
        let (from, share) = &self.walls;
        fade(*from, THEMES[self.theme][2], share.at)
    }

    /// In the middle of it all.
    fn words(&self, l: &mut List, s: &Services) {
        let small = ((1.0 - self.open.at * 4.0).max(0.0) * 32.0) as u32;
        if small > 0 && (self.now != Now::Waits || self.played) {
            let mut seconds = Str::<8>::new();
            seconds.number(self.seconds());
            stage::line(l, H / 2, TEXT_22, seconds.as_str(), WHITE, small);
        }
        let shown = ((self.open.at * 4.0 - 3.0).max(0.0) * 32.0) as u8;
        if shown == 0 {
            return;
        }
        let whole = l.alpha;
        l.alpha = (shown as u32 * whole as u32 / 32) as u8;
        let mut line = Str::<48>::new();
        if self.played {
            if self.record {
                line.push("New best");
            } else {
                best(&mut line, s);
            }
            stage::line(l, 108, TEXT_16, line.as_str(), if self.record { ORANGE } else { WHITE }, if self.record { 32 } else { QUIET });
            stage::amount(l, self.seconds(), "s", stage::STILL);
            stage::line(l, 231, TEXT_16, "Tap to play again", WHITE, QUIET);
        } else {
            stage::line(l, 146, TITLE_28, "Slip", WHITE, 32);
            stage::line(l, 180, TEXT_16, "Turn to dodge the walls", WHITE, SOFT);
            stage::line(l, 214, TEXT_16, "Tap to start", WHITE, QUIET);
        }
        l.alpha = whole;
    }
}

fn best(out: &mut Str<48>, s: &Services) {
    out.push("Best ");
    out.number(s.preferences.best as u32);
    out.push(" s");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone who sees what comes `slow` ms late and needs `click` ms per click.
    struct Hand {
        round: Round,
        slow: u32,
        click: u32,
        seen: u32,
        ready: u32,
        aims: Option<u8>,
    }

    impl Hand {
        /// How many ms they last, at most this many.
        fn plays(seed: u32, slow: u32, click: u32, most: u32) -> u32 {
            let mut hand = Hand { round: Round::new(), slow, click, seen: 0, ready: 0, aims: None };
            hand.round.start(seed);
            while hand.round.ms < most && hand.round.tick(16).is_some() {
                hand.thinks();
            }
            hand.round.ms
        }

        fn thinks(&mut self) {
            let next = self.round.rings().iter().find(|r| r.at + THICK > PAST).map(|r| r.walls);
            if next != self.aims {
                (self.aims, self.seen) = (next, self.round.ms);
            }
            let (now, side) = (self.round.ms, self.round.side);
            if let Some(walls) = next && has(walls, side) && now >= self.ready && now >= self.seen + self.slow {
                let by = (1..=3).find_map(|by| [by, -by].into_iter().find(|by| !has(walls, side + by)));
                self.round.turn(by.unwrap_or(1).signum());
                self.ready = now + self.click;
            }
        }
    }

    #[test]
    fn there_is_always_a_way_through() {
        for seed in 1..200 {
            assert_eq!(Hand::plays(seed, 200, 64, 240_000) / 1000, 240, "seed {seed}");
        }
    }

    #[test]
    fn it_gets_harder() {
        let lasts = |slow, click| (1..100).map(|seed| Hand::plays(seed, slow, click, 240_000) as u64).sum::<u64>() / 99_000;
        let (quick, usual, slow) = (lasts(300, 90), lasts(420, 120), lasts(600, 160));
        assert!(quick > usual && usual > slow && slow > 4, "{quick} {usual} {slow} seconds");
    }

    #[test]
    fn a_wall_beside_it_stops_the_arrow() {
        let mut round = Round::new();
        (round.rings[0], round.count) = (Ring { at: HIT - 6.0, walls: 0b000100 }, 1);
        assert!(!round.turn(3));
        assert_eq!(round.side, 1);
        assert!(round.turn(-4));
        assert_eq!(round.side, -3);
    }
}
