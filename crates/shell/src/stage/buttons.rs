//! What can be tapped, apart from lists.

use gfx::{Align, List, Rect, mix};

use super::{DETAIL_Y, MID, REACH, SOFT, aimed, countdown, icon, veil};
use crate::anim::lerp;
use crate::assets::{self, ICONS_18, TEXT_16};
use crate::services::Services;
use crate::{BLACK, WHITE};

const WAYS_Y: i32 = 314;
const BETWEEN: i32 = 8;
const TIME_W: i32 = 48;
/// Less than usual, for the line above is part of the tile.
const WAY_REACH: i32 = 16;

/// Something to open from under a tile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Way {
    pub icon: &'static str,
    pub label: &'static str,
}

impl Way {
    /// Its icon does while the timer needs room.
    fn width(&self, s: &Services) -> i32 {
        if s.timer.left > 0 { 40 } else { TEXT_16.measure(self.label) + 26 }
    }
}

/// Where each of them is.
fn placed(s: &Services, ways: &[Way]) -> impl Iterator<Item = (Rect, Way)> {
    let time = if s.timer.left > 0 { TIME_W + BETWEEN } else { 0 };
    let mut x = MID - (ways.iter().map(|w| w.width(s) + BETWEEN).sum::<i32>() - BETWEEN - time) / 2;
    ways.iter().map(move |way| {
        let rect = Rect::sized(x, WAYS_Y - 15, way.width(s), 30);
        x += rect.w() + BETWEEN;
        (rect, *way)
    })
}

/// At the bottom, next to what's left on the timer.
pub fn ways(l: &mut List, s: &Services, ways: &[Way]) {
    let Some((first, _)) = placed(s, ways).next() else {
        countdown(l, s);
        return;
    };
    if s.timer.left > 0 {
        l.offset = (first.x0 - BETWEEN - TIME_W / 2 - MID, WAYS_Y - DETAIL_Y);
        countdown(l, s);
        l.offset = (0, 0);
    }
    for (rect, way) in placed(s, ways) {
        veil(l, rect, 15, 3);
        let x = rect.x0 + rect.w() / 2;
        if s.timer.left > 0 {
            icon(l, x, WAYS_Y, ICONS_18, way.icon, WHITE, SOFT);
        } else {
            l.text_at(x, WAYS_Y - TEXT_16.line_height() / 2, Align::Center, TEXT_16, way.label, WHITE, SOFT);
        }
    }
}

/// Which of them a finger is on.
pub fn on_way(x: i32, y: i32, s: &Services, ways: &[Way]) -> Option<Way> {
    aimed(x, y, placed(s, ways).map(|(rect, way)| (rect, WAY_REACH, way)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Button {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    /// How far outside of it a finger still counts.
    reach: i32,
}

impl Button {
    pub const fn new(x: i32, y: i32, w: i32) -> Button {
        Button { x, y, w, reach: REACH }
    }

    /// With nothing else around, it can be hit from further away.
    pub const fn alone(self) -> Button {
        Button { reach: REACH * 2, ..self }
    }

    pub fn holds(&self, x: i32, y: i32) -> bool {
        on_button(x, y, &[*self]).is_some()
    }

    /// It gives under a finger.
    pub fn fill(&self, l: &mut List, solid: Option<u16>, deep: f32, alpha: u32) {
        let rect = given(self.rect(), deep);
        let lighter = (deep.max(0.0) * 4.0) as u32;
        match solid {
            Some(color) => l.round(rect, rect.h() / 2, mix(color, WHITE, lighter), alpha),
            None => veil(l, rect, rect.h() / 2, (6 + lighter) * alpha / 32),
        }
    }

    fn rect(&self) -> Rect {
        Rect::sized(self.x - self.w / 2, self.y - 20, self.w, 40)
    }

    pub fn draw(&self, l: &mut List, s: &Services, icon: &str, text: &str, solid: Option<u16>) {
        self.fill(l, solid, s.pushed(self.rect()), 32);
        self.write(l, icon, text, if solid.is_some() { BLACK } else { WHITE });
    }

    /// It fills up from the left, `part` of it.
    pub fn pour(&self, l: &mut List, s: &Services, part: f32, color: u16, text: &str) {
        let rect = given(self.rect(), s.pushed(self.rect()));
        let wide = lerp(rect.h() as f32, rect.w() as f32, part.min(1.0)) as i32;
        l.round(Rect { x1: rect.x0 + wide, ..rect }, rect.h() / 2, color, (part * 200.0).min(32.0) as u32);
        self.write(l, "", text, WHITE);
    }

    fn write(&self, l: &mut List, icon: &str, text: &str, ink: u16) {
        let lead = if icon.is_empty() { 0 } else { 22 };
        let x = self.x - (TEXT_16.measure(text) + lead) / 2;
        l.text_at(x, self.y - 9, Align::Left, ICONS_18, icon, ink, 32);
        l.text_at(x + lead, self.y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, text, ink, 32);
    }
}

/// Wider and flatter, the further a finger has pushed it in.
pub fn given(rect: Rect, deep: f32) -> Rect {
    let part = |size: i32, of: f32| (size as f32 * of * deep + 0.5) as i32;
    let (wide, low) = (part(rect.w(), 0.025), part(rect.h(), 0.075));
    Rect { x0: rect.x0 - wide, x1: rect.x1 + wide, y0: rect.y0 + low + low / 2, y1: rect.y1 - low + low / 2 }
}

/// Which of those on screen a finger is on.
pub fn on_button(x: i32, y: i32, all: &[Button]) -> Option<Button> {
    aimed(x, y, all.iter().map(|b| (b.rect(), b.reach, *b)))
}

/// Two answers to one question, the likely one on the right.
pub const LEFT: Button = Button::new(MID - 52, 246, 92);
pub const RIGHT: Button = Button::new(MID + 52, 246, 92);
/// The only one there is.
pub const MIDDLE: Button = Button::new(MID, 246, 92);
/// The likely one first: it gets the taps right between them.
pub const ANSWERS: [Button; 2] = [RIGHT, LEFT];

/// Where every sheet and page closes. Below a list, the list goes first.
pub const BACK: Button = Button::new(MID, 303, 96).alone();

pub fn back(l: &mut List, s: &Services) {
    BACK.draw(l, s, assets::BACK, "Back", None);
}
