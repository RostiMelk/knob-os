//! Times and amounts, as large as they get, and the marks around them.

use gfx::{Align, List, W};

use super::{CLOCK_Y, MID, ORANGE, QUIET, line};
use crate::anim::{Spring, Step, lerp};
use crate::assets::{self, DIGITS_84, TEXT_16, TEXT_22};
use crate::text::Str;
use crate::WHITE;

/// Sixty marks around the edge, `lit` of them bright.
pub fn ticks(l: &mut List, lit: f32, color: u16, alpha: u32) {
    for (i, (x, y)) in assets::TICK_AT.iter().enumerate() {
        let mark = [b'0' + i as u8];
        let Ok(mark) = core::str::from_utf8(&mark) else { return };
        let on = (lit - i as f32).clamp(0.0, 1.0);
        l.text_at(*x, *y, Align::Left, assets::TICKS, mark, color, lerp(8.0, alpha as f32, on) as u32);
    }
}

/// Those marks, gliding to however many should be lit.
pub struct Marks(Spring);

impl Marks {
    pub const fn new() -> Marks {
        Marks(Spring::new(0.0, 24.0))
    }

    pub fn tick(&mut self, lit: f32, by: Step) -> bool {
        self.0.to = lit;
        // A step that small needs no gliding, which would keep the chip awake.
        if (self.0.to - self.0.at).abs() <= 0.25 {
            self.0.jump(self.0.to);
        }
        self.0.step(by)
    }

    pub fn draw(&self, l: &mut List) {
        ticks(l, self.0.at, ORANGE, 32);
    }
}

/// How long a timer is.
pub fn minutes(l: &mut List, y: i32, ms: u32) {
    let mut out = Str::<16>::new();
    out.number(ms.div_ceil(60_000));
    out.push(" MIN");
    line(l, y, TEXT_16, out.as_str(), ORANGE, 32);
}

pub fn clock(l: &mut List, y: i32, seconds: u32) {
    let x = MID - time_width(DIGITS_84, seconds) / 2;
    time(l, x, y, DIGITS_84, seconds, 32);
}

/// So many of something, as large as a clock.
pub fn amount(l: &mut List, number: u32, unit: &str) {
    let mut digits = Str::<4>::new();
    digits.number(number);
    let (big, small) = (DIGITS_84, TEXT_22);
    let wide = big.measure(digits.as_str());
    let x = (W - wide - 8 - small.measure(unit)) / 2;
    let y = CLOCK_Y - big.line_height() / 2;
    l.text_at(x, y, Align::Left, big, digits.as_str(), WHITE, 32);
    // On the same line as the digits.
    l.text_at(x + wide + 8, y + big.ink('0').y1 - small.ink('m').y1, Align::Left, small, unit, WHITE, QUIET);
}

/// The same for so many percent.
pub fn percent(l: &mut List, percent: u8) {
    line(l, CLOCK_Y, DIGITS_84, Str::<8>::percent(percent).as_str(), WHITE, 32);
}

/// A time of day, its hours and its minutes each as strong as they're told.
/// Every digit gets as much room, so nothing moves while they turn.
pub fn hours(l: &mut List, y: i32, minute: u16, alpha: [u32; 2]) {
    let slot = DIGITS_84.measure("0");
    let mut text = Str::<8>::new();
    text.hours(minute);
    let y = y - DIGITS_84.line_height() / 2;
    let text = text.as_str();
    let (hours, rest) = text.split_at(2);
    let (colon, minutes) = rest.split_at(rest.len() - 2);
    let gap = DIGITS_84.measure(colon) + 6;
    let mut digit = |x: i32, text: &str, alpha| _ = l.text_at(MID + x, y, Align::Center, DIGITS_84, text, WHITE, alpha);
    digit(0, colon, alpha[0].min(alpha[1]));
    for i in 0..2 {
        let x = gap / 2 + slot / 2 + slot * i as i32;
        digit(x - gap - slot * 2, &hours[i..=i], alpha[0]);
        digit(x, &minutes[i..=i], alpha[1]);
    }
}

/// The seconds each get as much room as a zero, so nothing else moves when
/// they change.
fn time(l: &mut List, x: i32, y: i32, font: gfx::Font, seconds: u32, alpha: u32) {
    let y = y - font.line_height() / 2;
    let slot = font.measure("0");
    let mut text = Str::<16>::new();
    text.clock(seconds);
    let (minutes, digits) = text.as_str().split_at(text.as_str().len() - 2);
    let x = x + l.text_at(x, y, Align::Left, font, minutes, WHITE, alpha) + slot / 2;
    l.text_at(x, y, Align::Center, font, &digits[..1], WHITE, alpha);
    l.text_at(x + slot, y, Align::Center, font, &digits[1..], WHITE, alpha);
}

fn time_width(font: gfx::Font, seconds: u32) -> i32 {
    let mut text = Str::<16>::new();
    text.clock(seconds);
    font.measure(&text.as_str()[..text.as_str().len() - 2]) + 2 * font.measure("0")
}
