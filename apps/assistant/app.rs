use gfx::flower::{LONG, PETALS};
use gfx::glow::blend;
use gfx::{Flower, List, MARKS, Petal, Ring, Tick, rgb};

use crate::anim::{Spring, Step, sine};
use crate::app::{App, Stays};
use crate::ground::Ground;
use crate::host::{Ask, Event};
use crate::services::{Place, Services, Talk};
use crate::text::wrap;
use crate::touch::Swipe;
use crate::{BLACK, WHITE, assets, stage};

const WIDTH: i32 = 232;
const MAX_LINES: usize = 6;
/// How long an answer stays up, and so much more for each letter there is to
/// read. It's read out loud at about that speed, too.
const ANSWER_MS: u32 = 2500;
const LETTER_MS: u32 = 45;
/// And how long it can take.
const THINK_MS: u32 = 20_000;
/// Who holds it for that long talks meanwhile, and lets go when that's all.
/// Others only open it that way.
const HELD_MS: u32 = 1200;

/// Where the flower is while they talk, and above an answer, a long one too.
const MIDDLE: f32 = 150.0;
const ABOVE: f32 = 104.0;
const FAR_ABOVE: f32 = 78.0;

/// Petals reach out with a voice, and make room for an answer.
pub struct AppMain {
    level: Spring,
    size: Spring,
    y: Spring,
    /// In seconds.
    t: f32,
    edge: Ring,
    /// Which half of that was last.
    odd: bool,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { level: Spring::new(0.0, 16.0), size: Spring::bouncy(0.0, 9.0, 0.25), y: Spring::new(MIDDLE, 9.0), t: 0.0, edge: Ring::NONE, odd: false }
    }

    fn forget(s: &mut Services) {
        s.talk(Talk::Idle, "");
        s.act(Ask::Forget);
    }

    fn listen(s: &mut Services) {
        s.talk(Talk::Listening, "");
        s.act(Ask::Listen);
    }
}

impl App for AppMain {
    fn enter(&mut self, asked: bool, s: &mut Services) {
        self.level.jump(0.0);
        self.size.jump(0.0);
        self.y.jump(MIDDLE);
        // The microphone stays off until someone wants it.
        if asked {
            AppMain::listen(s);
        }
    }

    fn leave(&mut self, s: &mut Services) {
        if s.assistant.talk != Talk::Idle {
            AppMain::forget(s);
        }
    }

    fn swipe(&mut self, to: Swipe, s: &mut Services) {
        // With nowhere to go back to, it at least stops.
        if to != Swipe::Left {
            AppMain::forget(s);
            s.go = Some(Place::Back);
        }
    }

    fn hold(&mut self, on: bool, s: &mut Services) {
        match s.assistant.talk {
            Talk::Listening if on => {}
            Talk::Listening if s.now().wrapping_sub(s.assistant.since) >= HELD_MS => s.act(Ask::Answer),
            // Also while it thinks or answers: then it's about something else.
            _ if on => AppMain::listen(s),
            _ => {}
        }
    }

    fn stays(&self, s: &Services) -> Stays {
        if s.assistant.talk == Talk::Idle { Stays::Briefly } else { Stays::On }
    }

    fn tap(&mut self, _x: i32, _y: i32, s: &mut Services) {
        match s.assistant.talk {
            // Nothing said yet, so nothing to answer.
            Talk::Listening if s.assistant.text.is_empty() => AppMain::forget(s),
            Talk::Listening => {
                s.event(Event::Listened);
                s.act(Ask::Answer);
            }
            Talk::Thinking => {}
            _ => AppMain::listen(s),
        }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let since = s.now().wrapping_sub(s.assistant.since);
        match s.assistant.talk {
            Talk::Thinking if since > THINK_MS => {
                s.act(Ask::Forget);
                s.talk(Talk::Failed, "No answer. Try again");
            }
            // Not from under a finger.
            Talk::Done | Talk::Failed if since > ANSWER_MS + LETTER_MS * s.assistant.text.as_str().len() as u32 && s.press == 0.0 => {
                AppMain::forget(s);
                s.go = Some(Place::Back);
            }
            _ => {}
        }
        if !by.calm {
            self.t += by.ms as f32 / 1000.0;
        }
        let a = &s.assistant;
        let t = self.t;
        let (level, size, y) = match a.talk {
            Talk::Idle => (0.05, 0.8, MIDDLE),
            Talk::Listening => (0.25 + a.level as f32 / 255.0 * 0.75, 1.0, MIDDLE),
            Talk::Thinking => (0.12, 0.72, MIDDLE),
            Talk::Done | Talk::Failed => {
                let long = Lines::of(a.text.as_str(), a.talk).count > 3;
                // It can't hear itself, so that only looks like its voice.
                let voice = if a.talk == Talk::Done { 0.3 + 0.4 * (sine(t * 5.3) * sine(t * 1.9)).abs() } else { 0.0 };
                (voice, if long { 0.34 } else { 0.52 }, if long { FAR_ABOVE } else { ABOVE })
            }
        };
        (self.level.to, self.size.to, self.y.to) = (level, size, y);
        let busy = self.level.step(by) | self.size.step(by) | self.y.step(by) | (a.talk != Talk::Idle);
        self.wobble();
        busy
    }

    fn ground(&self, _: &Services) -> Option<Ground> {
        Some(Ground::Plain(BLACK))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let a = &s.assistant;
        l.ring(&self.edge, 32);
        let y = self.y.at;
        l.flower(180 * 16, (y * 16.0) as i32, &self.flower(a.talk == Talk::Thinking), 32);

        let text = match a.talk {
            Talk::Idle => "Tap to talk",
            Talk::Listening if a.text.is_empty() => "Listening",
            Talk::Thinking if a.text.is_empty() => "Thinking",
            _ => a.text.as_str(),
        };
        let ink = if a.text.is_empty() { stage::QUIET } else { 32 };
        let lines = Lines::of(text, a.talk);
        for (i, line) in lines.all[..lines.count].iter().enumerate() {
            stage::line(l, lines.y + i as i32 * lines.apart, lines.font, line, WHITE, ink);
        }
    }
}

impl AppMain {
    /// The edge of the glass wobbles a little, like a bubble's. So slowly that
    /// each half of it can wait a frame.
    fn wobble(&mut self) {
        const COLORS: [u32; 4] = [0xff6a2b, 0xffd9a8, 0xff3f7e, 0x7a1f5c];
        let (t, level) = (self.t, self.level.at);
        let first = !self.edge.joined;
        (self.edge.width, self.edge.joined) = (4 * 16, true);
        self.odd = !self.odd;
        for (i, tick) in self.edge.ticks.iter_mut().enumerate() {
            if (i < MARKS / 2) == self.odd && !first {
                continue;
            }
            let part = i as f32 / MARKS as f32;
            let a = part * core::f32::consts::TAU;
            let wave = 0.5 + 0.5 * sine(a * 3.0 + t * 1.7) * sine(a * 2.0 - t * 1.1);
            let out = 8.0 + 4.0 * level + (4.0 + 10.0 * level) * wave;
            let around = (part * 4.0 + t * 0.32) % 4.0;
            let (from, part) = (around as usize % 4, around % 1.0);
            *tick = Tick { out: (out * 8.0) as u16, long: 0, color: rgb(blend(COLORS[from], COLORS[(from + 1) % 4], part)), alpha: 32 };
        }
    }

    fn flower(&self, thinks: bool) -> Flower {
        const PAINTS: [[u32; 3]; 3] = [[0xffc24a, 0xff6a1a, 0xf0321e], [0xff8a2a, 0x8a2448, 0x2a0a20], [0xffb35c, 0xfff2dd, 0xfffaf0]];
        let (t, level, size) = (self.t, self.level.at, self.size.at.max(0.0));
        let petals = core::array::from_fn(|i| {
            let n = i as f32;
            let (own, of_all) = (sine(n * 5.3), n / PETALS as f32 + 0.012 * sine(n * 7.0));
            let shift = n * 2.17;
            let busy = 0.5 + 0.5 * sine(t * 3.1 + shift) * sine(t * 1.7 + shift * 2.0);
            let turn = of_all + (0.1 * sine(t * 1.3 + shift) + t * 0.1) / core::f32::consts::TAU;
            let long = if thinks { 0.62 + 0.08 * sine(t * 6.0 - n * 0.96) } else { 0.7 + own * own * 0.28 - 0.2 + level * (0.12 + 0.45 * busy) };
            let turn = (turn * 65536.0) as i32 as u16;
            // Shorter on the way down, where the words are.
            let down = (gfx::trig::direction(turn).1 as f32 / 16384.0).max(0.0);
            let long = long * (1.0 - 0.16 * down);
            let (paint, alpha) = match i % 4 {
                0 => (2, 29),
                2 => (1, 27),
                _ => (0, 27),
            };
            Petal { turn, long: (long * 112.0 * 16.0 * size) as u16, wide: (22.8 * 16.0 * (0.78 + 0.14 * long) * size) as u16, paint, alpha }
        });
        Flower { leaf: &LONG, petals, paints: PAINTS }
    }
}

/// What's said, below the flower.
struct Lines<'a> {
    all: [&'a str; MAX_LINES],
    count: usize,
    font: gfx::Font,
    /// Where the first one is, and from there to the next.
    y: i32,
    apart: i32,
}

impl Lines<'_> {
    fn of(text: &str, talk: Talk) -> Lines<'_> {
        let mut all = [""; MAX_LINES];
        if !matches!(talk, Talk::Done | Talk::Failed) {
            // What they say moves on as they talk.
            let count = newest(assets::TEXT_18, text, 212, &mut all[..2]);
            return Lines { all, count, font: assets::TEXT_18, y: if count > 1 { 284 } else { 296 }, apart: 24 };
        }
        // An answer has to be there from its first word.
        let (mut font, mut apart) = (assets::TEXT_22, 32);
        let mut count = newest(font, text, WIDTH, &mut all[..4]);
        if all[0].as_ptr() != text.as_ptr() {
            (font, apart) = (assets::TEXT_18, 26);
            count = newest(font, text, WIDTH, &mut all);
        }
        let middle = if count > 3 { 218 } else { 224 };
        Lines { all, count, font, y: middle - (count as i32 - 1) * apart / 2, apart }
    }
}

/// When there's too much, the newest lines win.
fn newest<'a>(font: gfx::Font, text: &'a str, width: i32, lines: &mut [&'a str]) -> usize {
    let mut count = 0;
    for line in wrap(font, text, width) {
        if count == lines.len() {
            lines.rotate_left(1);
            count -= 1;
        }
        lines[count] = line;
        count += 1;
    }
    count
}
