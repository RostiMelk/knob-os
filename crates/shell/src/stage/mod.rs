//! The look every screen shares: where things go, how loud text is, and the
//! few parts they're all built from.
//!
//! ```text
//!   the bezel   volume
//!   y  68       where it plays
//!     162       a 120 px tile
//!     250       title
//!     279       a line about it
//!     305       how far along: "4 / 12"
//!     350       the bar to swipe up from
//! ```
//!
//! It's the layout of the LVGL radio, so that the two feel like one product.

mod buttons;
mod code;
mod dial;
pub mod live;
mod numbers;
mod rows;
mod tiles;

pub use buttons::*;
pub use code::*;
pub use dial::Dial;
pub use numbers::*;
pub use rows::*;
pub use tiles::*;

use gfx::{Align, Bow, List, Rect, W, rgb};

use crate::anim::lerp;
use crate::assets::{self, ICONS_18, TEXT_16, TEXT_22, TILE, TITLE_28};
use crate::host::{Source, State};
use crate::services::{Playback, Services};
use crate::text::{Str, fit};
use crate::{FLICK, WHITE};

pub const TILE_Y: i32 = 162;
const PILL_Y: i32 = 68;
pub const PILL_TEXT: i32 = 172;
pub const TITLE_Y: i32 = 250;
pub const LINE_Y: i32 = 279;
pub const DETAIL_Y: i32 = 305;
/// How far out the bar at the bottom runs, along the edge of the glass: in the
/// gap of the volume, or inside the sixty marks.
pub const BAR_R: i32 = 170;
pub const BAR_IN_TICKS_R: i32 = 128;
/// Outside of the glass, for an app that needs all of it.
pub const NO_BAR: i32 = 400;
pub const CLOCK_Y: i32 = 172;
pub const MID: i32 = W / 2;
pub const SHEET_RADIUS: i32 = 36;

// Colors with a meaning. Everything else is white over the backdrop.
pub const ORANGE: u16 = rgb(0xff9f0a);
pub const GREEN: u16 = rgb(0x30d158);
const THIN: u16 = rgb(0xffdaff);
/// Behind everything when nothing plays.
pub const PLAIN: u16 = rgb(0x101010);

/// Fingers are wider than what they aim for: how far outside of something they
/// still count, about 3 mm.
const REACH: i32 = 24;

/// Which of these a finger at `x` and `y` meant: the nearest, if it's within
/// that one's reach.
fn aimed<T>(x: i32, y: i32, all: impl Iterator<Item = (Rect, i32, T)>) -> Option<T> {
    all.map(|(r, reach, it)| ((r.x0 - x).max(x - r.x1).max(r.y0 - y).max(y - r.y1).max(0), reach, it))
        .filter(|(away, reach, _)| away <= reach)
        .min_by_key(|(away, ..)| *away)
        .map(|(.., it)| it)
}

pub fn floor(v: f32) -> i32 {
    (v + 1000.0) as i32 - 1000
}

/// How strong white text is, of 32.
pub const SOFT: u32 = 26;
pub const QUIET: u32 = 20;
pub const FAINT: u32 = 15;

/// One line of text around the middle of the screen, `y` being its own middle.
pub fn line(l: &mut List, y: i32, font: gfx::Font, text: &str, color: u16, alpha: u32) {
    l.text_at(MID, y - font.line_height() / 2, Align::Center, font, text, color, alpha);
}

pub fn icon(l: &mut List, x: i32, y: i32, font: gfx::Font, icon: &str, color: u16, alpha: u32) {
    l.text_at(x, y - font.line_height() / 2, Align::Center, font, icon, color, alpha);
}

/// What the tile above it is.
pub fn caption(l: &mut List, title: &str, about: &str) {
    line(l, TITLE_Y, TITLE_28, fit(&TITLE_28, title, 256).as_str(), WHITE, 32);
    line(l, LINE_Y, TEXT_16, fit(&TEXT_16, about, 236).as_str(), WHITE, QUIET);
}

/// What's left on the timer, under what an app shows. Says whether there is one.
pub fn countdown(l: &mut List, s: &Services) -> bool {
    let t = &s.timer;
    if t.left > 0 {
        let mut left = Str::<16>::new();
        left.clock(t.seconds_left());
        let (color, alpha) = if t.running { (ORANGE, 32) } else { (WHITE, FAINT) };
        line(l, DETAIL_Y, TEXT_16, left.as_str(), color, alpha);
    }
    t.left > 0
}

/// `3 / 8`
pub fn place(i: usize, of: usize) -> Str<16> {
    let mut out = Str::new();
    out.number(i as u32 + 1);
    out.push(" / ");
    out.number(of as u32);
    out
}

pub fn detail(l: &mut List, text: &str) {
    line(l, DETAIL_Y, TEXT_16, text, WHITE, FAINT);
}

/// Where one goes that's alone on screen.
pub const NOTE_Y: i32 = 158;

/// A title with small print over two lines.
pub fn note(l: &mut List, y: i32, title: &str, lines: [&str; 2]) {
    line(l, y, TITLE_28, fit(&TITLE_28, title, 280).as_str(), WHITE, 32);
    line(l, y + 32, TEXT_16, lines[0], WHITE, QUIET);
    line(l, y + 53, TEXT_16, lines[1], WHITE, QUIET);
}

/// A thin layer of white. Colors on this screen have one more bit of green, so
/// the thinnest layers need less of it to come out white.
pub fn veil(l: &mut List, rect: Rect, radius: i32, alpha: u32) {
    l.round(rect, radius, if alpha < 6 { THIN } else { WHITE }, alpha);
}

/// On top, small: where something plays, or what.
pub fn pill(l: &mut List, icon: &str, label: &str) {
    pill_at(l, PILL_Y, icon, label);
}

pub fn pill_at(l: &mut List, y: i32, icon: &str, label: &str) {
    let label = fit(&TEXT_16, label, PILL_TEXT);
    let text = TEXT_16.measure(label.as_str());
    let x = MID - (text + 23) / 2;
    veil(l, Rect::sized(x - 11, y - 15, text + 23 + 23, 30), 15, 3);
    l.text_at(x, y - 9, Align::Left, ICONS_18, icon, WHITE, SOFT);
    l.text_at(x + 23, y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, label.as_str(), WHITE, SOFT);
}

/// The icon for a battery with so many percent left.
pub fn battery(left: u8) -> &'static str {
    match left {
        0..=33 => assets::BATTERY_LOW,
        34..=66 => assets::BATTERY_MEDIUM,
        _ => assets::BATTERY_FULL,
    }
}

/// At the bottom of every app: swipe up from here for the others. It follows the
/// glass, `r` px from the middle, until a finger has `pulled` it up, 1 as far
/// as it goes.
pub fn bar(l: &mut List, r: i32, shown: f32, pulled: f32) {
    const HALF: f32 = 30.0;
    let alpha = (shown * lerp(12.0, 30.0, pulled.clamp(0.0, 1.0))) as u32;
    if alpha > 0 {
        let half = lerp(HALF, HALF * 0.85, pulled);
        let falls = half * half / (2 * r) as f32;
        let fine = |v: f32| (v * 16.0) as i32;
        let bow = Bow { at: (MID * 16, fine((MID + r) as f32 - falls)), half: fine(half), rise: fine(lerp(-falls, 8.0, pulled)), width: fine(lerp(5.0, 6.5, pulled)) };
        l.bow(bow, WHITE, alpha);
    }
}

/// `r` is where it was drawn. It's there to swipe, so what's above it gets
/// more of the room.
pub fn on_bar(x: i32, y: i32, r: i32) -> bool {
    (x - MID).abs() < 70 && y > MID + r - 12
}

pub fn on_pill(x: i32, y: i32) -> bool {
    (x - MID).abs() < 120 && y < TILE_Y - TILE / 2 - 8
}

/// Let go in the direction it was moved, at speed. In px, and px per second.
pub fn flicked(moved: f32, speed: f32) -> bool {
    moved.abs() > 16.0 && speed * moved.signum() > FLICK
}

/// What's on and how it's doing. While the volume turns, the number takes that
/// line at once.
pub fn playing(l: &mut List, p: &Playback) {
    let mut volume = Str::<16>::new();
    let about = match p.state {
        _ if p.turning => {
            volume.push("Volume ");
            volume.number(p.volume as u32);
            volume.as_str()
        }
        State::Stopped => "Tap to choose",
        State::Loading => "Loading…",
        State::Paused => "Paused",
        State::Playing if p.volume == 0 => "Muted",
        State::Playing if p.by.is_empty() => if matches!(p.source, Source::Station(_)) { "Live" } else { "Playing" },
        State::Playing => p.by.as_str(),
    };
    caption(l, p.title.as_str(), about);
}

/// Which one of how many, for few enough to count at a glance.
pub fn dots(l: &mut List, count: usize, at: usize) {
    let x = MID - (count as i32 - 1) * 8;
    for i in 0..count {
        let alpha = if i == at { 32 } else { 10 };
        l.round(Rect::sized(x + i as i32 * 16 - 3, DETAIL_Y - 3, 7, 7), 3, WHITE, alpha);
    }
}

/// On top of a list.
pub fn title(l: &mut List, title: &str) {
    line(l, 46, TEXT_22, fit(&TEXT_22, title, 200).as_str(), WHITE, 32);
}

/// The same with a line about it.
pub fn heading(l: &mut List, name: &str, hint: &str) {
    title(l, name);
    line(l, 72, TEXT_16, hint, WHITE, QUIET);
}
