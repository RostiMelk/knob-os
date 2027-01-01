//! Times and amounts, as large as they get, and the marks around them.

use gfx::{Align, Font, List, Ring, Tick, W};

use super::{CLOCK_Y, MID, ORANGE, QUIET, line};
use crate::anim::{Spring, Step, lerp};
use crate::assets::{DEGREES, DIGITS_84, TEXT_16, TEXT_22};
use crate::text::Str;
use crate::WHITE;

/// Sixty marks around the edge, `lit` of them bright.
pub fn ticks(l: &mut List, lit: f32, color: u16, alpha: u32) {
    marks(l, color, |i| (1.0, lerp(8.0, alpha as f32, (lit - i as f32).clamp(0.0, 1.0)) as u32));
}

/// The same, with how long `each` is, of what it usually is, and its alpha.
pub fn marks(l: &mut List, color: u16, each: impl Fn(usize) -> (f32, u32)) {
    // In 1/8 px.
    const OUT: f32 = 130.0;
    const LONG: f32 = 132.0;
    let mut ring = Ring { width: 104, ..Ring::NONE };
    for (i, tick) in ring.ticks.iter_mut().enumerate() {
        let (long, alpha) = each(i);
        let alpha = if long > 0.02 { alpha as u8 } else { 0 };
        *tick = Tick { out: OUT as u16, long: (LONG * long) as u16, color, alpha };
    }
    l.ring(&ring, 32);
}

/// How long a timer is.
pub fn minutes(l: &mut List, y: i32, ms: u32) {
    let mut out = Str::<16>::new();
    out.number(ms.div_ceil(60_000));
    out.push(" MIN");
    line(l, y, TEXT_16, out.as_str(), ORANGE, 32);
}

/// Large digits on their way from one number to the next. Only those that differ
/// move, and the new ones are there at once.
pub struct Roll {
    from: Str<8>,
    to: Str<8>,
    /// 1 when they've just changed, 0 at rest.
    left: Spring,
    up: bool,
}

/// For numbers that only ever jump.
pub const STILL: &Roll = &Roll::new();

impl Roll {
    pub const fn new() -> Roll {
        Roll { from: Str::new(), to: Str::new(), left: Spring::new(0.0, 24.0), up: false }
    }

    pub fn clock(&mut self, seconds: u32, by: Step) -> bool {
        let mut to = Str::new();
        to.clock(seconds);
        self.tick(to, by)
    }

    pub fn hours(&mut self, minute: u16, by: Step) -> bool {
        let mut to = Str::new();
        to.hours(minute);
        self.tick(to, by)
    }

    pub fn amount(&mut self, number: u32, by: Step) -> bool {
        let mut to = Str::new();
        to.number(number);
        self.tick(to, by)
    }

    fn tick(&mut self, to: Str<8>, by: Step) -> bool {
        if to != self.to {
            let order = |s: &Str<8>| s.as_str().len();
            self.up = (order(&to), to.as_str()) > (order(&self.to), self.to.as_str());
            // Too fast to follow where they come from.
            let fast = self.left.at > 0.2;
            self.from = if fast { Str::new() } else { self.to };
            let first = self.to.is_empty();
            self.to = to;
            self.left.jump(if first { 0.0 } else if fast { 0.5 } else { 1.0 });
            self.left.to = 0.0;
        }
        self.left.step(by)
    }

    /// The digit that's `back` from the end, in the middle of its slot.
    fn digit(&self, l: &mut List, font: Font, x: i32, y: i32, back: usize, digit: &str, alpha: u32) {
        const FAR: f32 = 18.0;
        let left = self.left.at;
        let was = self.from.as_str().len().checked_sub(back + 1).and_then(|i| self.from.as_str().get(i..=i)).unwrap_or("");
        let mut put = |y: f32, digit: &str, alpha: f32| _ = l.text_at(x, y as i32, Align::Center, font, digit, WHITE, alpha as u32);
        let (y, alpha) = (y as f32, alpha as f32);
        if left < 0.02 || was == digit {
            return put(y, digit, alpha);
        }
        let way = if self.up { FAR } else { -FAR };
        put(y - way * (1.0 - left), was, alpha * left * left * 0.5);
        put(y + way * left, digit, alpha * (1.0 - left * 0.5));
    }
}

/// Minutes and seconds. Every digit gets as much room, so nothing else moves
/// when one changes.
pub fn clock(l: &mut List, y: i32, seconds: u32, roll: &Roll) {
    let mut text = Str::<8>::new();
    text.clock(seconds);
    let text = text.as_str();
    let slot = DIGITS_84.measure("0");
    let room = |c: char| if c.is_ascii_digit() { slot } else { DIGITS_84.measure(c.encode_utf8(&mut [0; 4])) + 2 };
    let mut x = MID - text.chars().map(room).sum::<i32>() / 2;
    let y = y - DIGITS_84.line_height() / 2;
    for (i, c) in text.char_indices() {
        let one = &text[i..i + c.len_utf8()];
        let wide = room(c);
        if c.is_ascii_digit() {
            roll.digit(l, DIGITS_84, x + wide / 2, y, text.len() - 1 - i, one, 32);
        } else {
            l.text_at(x + wide / 2, y, Align::Center, DIGITS_84, one, WHITE, 32);
        }
        x += wide;
    }
}

/// So many of something, as large as a clock.
pub fn amount(l: &mut List, number: u32, unit: &str, roll: &Roll) {
    let mut digits = Str::<4>::new();
    digits.number(number);
    let (big, small) = (DIGITS_84, TEXT_22);
    let wide = big.measure(digits.as_str());
    let x = (W - wide - 8 - small.measure(unit)) / 2;
    let y = CLOCK_Y - big.line_height() / 2;
    let mut left = x;
    for i in 0..digits.as_str().len() {
        let digit = &digits.as_str()[i..=i];
        let room = big.measure(digit);
        roll.digit(l, DIGITS_84, left + room / 2, y, digits.as_str().len() - 1 - i, digit, 32);
        left += room;
    }
    // On the same line as the digits.
    l.text_at(x + wide + 8, y + big.ink('0').y1 - small.ink('m').y1, Align::Left, small, unit, WHITE, QUIET);
}

/// How warm it is. Only the digits are in the middle. The minus and the degree
/// sign hang off either side, so that the number stays put as they come and go.
pub fn degrees(l: &mut List, y: i32, degrees: i8, roll: &Roll) {
    let mut text = Str::<4>::new();
    text.number(degrees.unsigned_abs() as u32);
    let text = text.as_str();
    let ink = |c: &str| DEGREES.ink(c.chars().next().unwrap_or('0'));
    let (first, last) = (&text[..1], &text[text.len() - 1..]);
    let (left, right) = (ink(first).x0, DEGREES.measure(text) - DEGREES.measure(last) + ink(last).x1);
    let digit = ink("0");
    let (mut x, y) = (MID - (left + right) / 2, y - (digit.y0 + digit.y1) / 2);
    if degrees < 0 {
        l.text_at(x + left - 8 - ink("-").x1, y, Align::Left, DEGREES, "-", WHITE, 32);
    }
    for i in 0..text.len() {
        let room = DEGREES.measure(&text[i..=i]);
        roll.digit(l, DEGREES, x + room / 2, y, text.len() - 1 - i, &text[i..=i], 32);
        x += room;
    }
    l.text_at(x, y, Align::Left, DEGREES, "°", WHITE, 32);
}

/// The same for so many percent.
pub fn percent(l: &mut List, percent: u8) {
    line(l, CLOCK_Y, DIGITS_84, Str::<8>::percent(percent).as_str(), WHITE, 32);
}

/// A time of day, its hours and its minutes each as strong as they're told.
/// Every digit gets as much room, so nothing moves while they turn.
pub fn hours(l: &mut List, y: i32, minute: u16, alpha: [u32; 2], roll: &Roll) {
    let slot = DIGITS_84.measure("0");
    let mut text = Str::<8>::new();
    text.hours(minute);
    let y = y - DIGITS_84.line_height() / 2;
    let text = text.as_str();
    let (hours, rest) = text.split_at(2);
    let (colon, minutes) = rest.split_at(rest.len() - 2);
    let gap = DIGITS_84.measure(colon) + 6;
    l.text_at(MID, y, Align::Center, DIGITS_84, colon, WHITE, alpha[0].min(alpha[1]));
    for i in 0..2 {
        let x = MID + gap / 2 + slot / 2 + slot * i as i32;
        roll.digit(l, DIGITS_84, x - gap - slot * 2, y, text.len() - 1 - i, &hours[i..=i], alpha[0]);
        roll.digit(l, DIGITS_84, x, y, 1 - i, &minutes[i..=i], alpha[1]);
    }
}
