use gfx::{List, Rim};

use crate::anim::{Spring, Step};
use crate::app::{App, Stays};
use crate::host::{Ask, Event};
use crate::services::{Place, Services, Talk};
use crate::touch::Swipe;
use crate::{WHITE, assets, stage};

const WIDTH: i32 = 232;
const MAX_LINES: usize = 6;
/// How long an answer stays up, and so much more for each letter there is to
/// read. It's read out loud at about that speed, too.
const ANSWER_MS: u32 = 2500;
const LETTER_MS: u32 = 45;
/// And how long it can take.
const THINK_MS: u32 = 20_000;

/// Light runs around the glass while it listens; the words land in the middle.
pub struct AppMain {
    energy: Spring,
    clock: u32,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { energy: Spring::new(0.0, 16.0), clock: 0 }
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
        self.energy.jump(0.0);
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
        let a = &s.assistant;
        self.energy.to = match a.talk {
            Talk::Idle => 0.0,
            Talk::Listening => 0.3 + a.level as f32 / 255.0 * 0.7,
            Talk::Thinking => 0.45,
            Talk::Done | Talk::Failed => 0.18,
        };
        // Faster while it thinks.
        let pace = if a.talk == Talk::Thinking { 34 } else { 12 };
        if !by.calm {
            self.clock = self.clock.wrapping_add(by.ms * pace);
        }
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
        // What they say moves on as they talk, but an answer has to be there
        // from its first word.
        let mut lines = [""; MAX_LINES];
        let (mut font, mut line_height) = (assets::TEXT_22, 32);
        let mut count = wrap(&font, text, &mut lines[..5]);
        if a.talk == Talk::Done && lines[0].as_ptr() != text.as_ptr() {
            (font, line_height) = (assets::TEXT_18, 26);
            count = wrap(&font, text, &mut lines);
        }
        let mut y = 180 - (count as i32 - 1) * line_height / 2;
        for line in &lines[..count] {
            stage::line(l, y, font, line, WHITE, ink);
            y += line_height;
        }
    }
}

/// Breaks at spaces. When there's too much, the newest lines win.
fn wrap<'a>(font: &gfx::Font, text: &'a str, lines: &mut [&'a str]) -> usize {
    let mut count = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = 0;
        for at in rest.match_indices(' ').map(|(at, _)| at).chain([rest.len()]) {
            if end > 0 && font.measure(&rest[..at]) > WIDTH {
                break;
            }
            end = at;
        }
        if count == lines.len() {
            lines.rotate_left(1);
            count -= 1;
        }
        lines[count] = &rest[..end];
        count += 1;
        rest = rest[end..].trim_start();
    }
    count
}
