use gfx::{List, Rim, W};

use crate::anim::{Spring, Step};
use crate::app::{App, Stays};
use crate::host::Ask;
use crate::services::{Place, Services, Talk};
use crate::touch::Swipe;
use crate::{WHITE, assets, stage};

const LINE: i32 = 32;
const WIDTH: i32 = 232;
const MAX_LINES: usize = 5;
/// How long the answer stays up, and how long it can take.
const ANSWER_MS: u32 = 4000;
const THINK_MS: u32 = 20_000;

/// Light runs around the glass while it listens; the words land in the middle.
pub struct AppMain {
    energy: Spring,
    mark: Spring,
    clock: u32,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { energy: Spring::new(0.0, 16.0), mark: Spring::new(0.0, 30.0), clock: 0 }
    }

    fn forget(s: &mut Services) {
        s.talk(Talk::Idle, "");
        s.act(Ask::Forget);
    }

    fn listen(&mut self, s: &mut Services) {
        s.talk(Talk::Listening, "");
        s.act(Ask::Listen);
        self.mark.jump(0.0);
    }
}

impl App for AppMain {
    fn enter(&mut self, asked: bool, s: &mut Services) {
        self.energy.jump(0.0);
        // The microphone stays off until someone wants it.
        if asked {
            self.listen(s);
        }
    }

    fn leave(&mut self, s: &mut Services) {
        if s.assistant.talk != Talk::Idle {
            AppMain::forget(s);
        }
    }

    fn swipe(&mut self, to: Swipe, s: &mut Services) {
        // With nowhere to go back to, it at least stops.
        if to == Swipe::Down {
            AppMain::forget(s);
            s.go = Some(Place::Back);
        }
    }

    fn stays(&self, s: &Services) -> Stays {
        if matches!(s.assistant.talk, Talk::Listening | Talk::Thinking) { Stays::On } else { Stays::Briefly }
    }

    fn tap(&mut self, _x: i32, _y: i32, s: &mut Services) {
        match s.assistant.talk {
            // Nothing said yet, so nothing to answer.
            Talk::Listening if s.assistant.text.is_empty() => AppMain::forget(s),
            Talk::Listening => {
                let now = s.now();
                s.assistant.talk = Talk::Thinking;
                s.assistant.since = now;
                s.act(Ask::Answer);
            }
            Talk::Thinking => {}
            _ => self.listen(s),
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
            Talk::Done | Talk::Failed if since > ANSWER_MS && s.press == 0.0 => {
                AppMain::forget(s);
                s.go = Some(Place::Back);
            }
            _ => {}
        }
        let a = &s.assistant;
        self.energy.to = match a.talk {
            Talk::Idle => 0.0,
            Talk::Listening => 0.3 + a.level as f32 / 255.0 * 0.7,
            Talk::Thinking => 0.45,
            Talk::Done | Talk::Failed => 0.18,
        };
        self.mark.to = matches!(a.talk, Talk::Done | Talk::Failed) as i32 as f32;
        // Faster while it thinks.
        let pace = if a.talk == Talk::Thinking { 34 } else { 12 };
        if !by.calm {
            self.clock = self.clock.wrapping_add(by.ms * pace);
        }
        self.mark.step(by);
        self.energy.step(by) | (a.talk != Talk::Idle)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let a = &s.assistant;
        let colors = match a.talk {
            Talk::Done => [0x5aff96, 0x00be8c],
            Talk::Failed => [0xff323c, 0xe61e78],
            _ => [0xff783c, 0x3c6eff],
        };
        let energy = (self.energy.at.clamp(0.0, 1.0) * 256.0) as u16;
        l.rim(Rim { t: self.clock, energy, colors }, 32);

        let text = match a.talk {
            Talk::Idle => "Tap to talk",
            Talk::Listening if a.text.is_empty() => "Listening",
            Talk::Thinking if a.text.is_empty() => "Thinking",
            _ => a.text.as_str(),
        };
        let ink = if a.text.is_empty() { stage::QUIET } else { 32 };
        let font = assets::TEXT_22;
        let mut lines = [""; MAX_LINES];
        let count = wrap(&font, text, &mut lines);
        let mark = self.mark.at.clamp(0.0, 1.0);
        let mut y = 180 - (count as i32 - 1) * LINE / 2 + (mark * 24.0) as i32;
        if mark > 0.02 {
            let (icon, color) = if a.talk == Talk::Failed {
                (assets::CROSS, stage::RED)
            } else {
                (assets::CHECK, stage::GREEN)
            };
            stage::icon(l, W / 2, y - 48, assets::ICONS_38, icon, color, (mark * 32.0) as u32);
        }
        for line in &lines[..count] {
            stage::line(l, y, font, line, WHITE, ink);
            y += LINE;
        }
    }
}

/// Breaks at spaces. When there's too much, the newest lines win.
fn wrap<'a>(font: &gfx::Font, text: &'a str, lines: &mut [&'a str; MAX_LINES]) -> usize {
    let mut count = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len();
        while font.measure(&rest[..end]) > WIDTH {
            match rest[..end].rfind(' ') {
                Some(at) => end = at,
                None => break,
            }
        }
        if count == MAX_LINES {
            lines.rotate_left(1);
            count -= 1;
        }
        lines[count] = &rest[..end];
        count += 1;
        rest = rest[end..].trim_start();
    }
    count
}
