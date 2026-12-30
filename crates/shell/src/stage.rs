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

use gfx::{Align, Arc, Code, Image, List, Rect, W, mix, rgb};

use crate::anim::{Spring, Step, coast, lerp};
use crate::app::Ability;
use crate::assets::{self, DIGITS_84, ICONS_18, ICONS_26, ICONS_38, TEXT_16, TEXT_18, TEXT_22, THUMB, TILE, TITLE_28};
use crate::host::{Cover, Haptic, Source, State};
use crate::services::{Playback, Services};
use crate::text::{Str, fit};
use crate::{BLACK, FLICK, WHITE};

pub const TILE_Y: i32 = 162;
const PILL_Y: i32 = 68;
pub const PILL_TEXT: i32 = 172;
const TITLE_Y: i32 = 250;
pub const LINE_Y: i32 = 279;
pub const DETAIL_Y: i32 = 305;
/// How far out the bar at the bottom runs, along the edge of the glass: in the
/// gap of the volume, or inside the sixty marks.
pub const BAR_R: i32 = 170;
pub const BAR_IN_TICKS_R: i32 = 128;
pub const CLOCK_Y: i32 = 172;
const MID: i32 = W / 2;
pub const SHEET_RADIUS: i32 = 36;

// Colors with a meaning. Everything else is white over the backdrop.
pub const ORANGE: u16 = rgb(0xff9f0a);
pub const GREEN: u16 = rgb(0x30d158);
pub const RED: u16 = rgb(0xff453a);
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
    line(l, TITLE_Y, TITLE_28, fit(&TITLE_28, title, 280).as_str(), WHITE, 32);
    line(l, LINE_Y, TEXT_16, fit(&TEXT_16, about, 250).as_str(), WHITE, QUIET);
}

/// The same with who it's by in front of the line.
pub fn caption_by(l: &mut List, title: &str, about: &str, people: &[Person], whose: u8) {
    const SIZE: i32 = THUMB / 2;
    const GAP: i32 = 7;
    const BETWEEN: i32 = 4;
    let some = || people.iter().enumerate().filter(|(i, _)| whose >> i & 1 == 1).map(|(_, p)| p);
    let n = some().count() as i32;
    if n == 0 {
        return caption(l, title, about);
    }
    line(l, TITLE_Y, TITLE_28, fit(&TITLE_28, title, 280).as_str(), WHITE, 32);
    let wide = SIZE + (n - 1) * (SIZE + BETWEEN);
    let about = fit(&TEXT_16, about, 250 - wide - GAP);
    let x = MID - (wide + GAP + TEXT_16.measure(about.as_str())) / 2;
    faces(l, (x * 16 + SIZE * 8, LINE_Y * 16), SIZE * 16, (SIZE + BETWEEN) * 16, some(), 32);
    l.text_at(x + wide + GAP, LINE_Y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, about.as_str(), WHITE, QUIET);
}

/// Someone at home.
#[derive(Clone, Copy)]
pub struct Person {
    pub name: Str<24>,
    pub picture: Option<Cover>,
    /// Behind the first letter of the name, without a picture.
    pub color: u16,
}

/// Next to each other, all in 1/16 px: the middle of the first one is at `x`
/// and `y`, and the next one's is `step` further.
fn faces<'a>(l: &mut List, (mut x, y): (i32, i32), size: i32, step: i32, people: impl Iterator<Item = &'a Person>, alpha: u32) {
    for person in people {
        match person.picture {
            Some(Cover { large: Some(image), .. }) if size > THUMB * 16 => l.scaled(x, y, size, image.round(), alpha),
            Some(Cover { small, .. }) => l.scaled(x, y, size, small.round(), alpha),
            None => {
                let r = size >> 5;
                l.round(Rect::sized((x >> 4) - r, (y >> 4) - r, r * 2 + 1, r * 2 + 1), r, person.color, alpha);
                let name = person.name.as_str();
                let first = &name[..name.chars().next().map_or(0, char::len_utf8)];
                icon(l, x >> 4, y >> 4, if size > THUMB * 16 { TITLE_28 } else { TEXT_16 }, first, WHITE, alpha);
            }
        }
        x += step;
    }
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

/// The icon for a battery with so many percent left.
pub fn battery(left: u8) -> &'static str {
    match left {
        0..=33 => assets::BATTERY_LOW,
        34..=66 => assets::BATTERY_MEDIUM,
        _ => assets::BATTERY_FULL,
    }
}

/// At the bottom of every app: swipe up from here for the others.
/// It follows the glass, `r` px from the middle.
pub fn bar(l: &mut List, r: i32, shown: f32) {
    const LONG: i32 = 60;
    let alpha = (shown * 12.0) as u32;
    if alpha > 0 {
        let sweep = LONG * 10430 / r;
        let arc = Arc { outer: r * 16 + 40, inner: r * 16 - 40, start: (32768 - sweep / 2) as u16, sweep: sweep as u32 };
        l.arc(arc, WHITE, alpha);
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

/// Between covers while choosing one, and while the neighbors of what plays
/// hide off screen.
pub const NEAR: f32 = 160.0;
pub const FAR: f32 = 290.0;
/// Of its size, for a cover that isn't in the middle.
pub const SMALL: f32 = 0.85;

/// A row of tiles to turn through, or to slide with a finger.
pub struct Carousel {
    /// Which is in the middle. Not wrapped, so it can go round either way.
    pub at: Spring,
    grabbed: Option<f32>,
}

impl Carousel {
    pub const fn new() -> Carousel {
        Carousel { at: Spring::new(0.0, 26.0), grabbed: None }
    }

    pub fn jump(&mut self, to: i32) {
        self.at.jump(to as f32);
    }

    pub fn by(&mut self, by: i32) {
        self.at.to += by as f32;
    }

    /// The tiles got other numbers, `by` higher. Nothing moves on screen.
    pub fn shift(&mut self, by: i32) {
        self.at.at += by as f32;
        self.at.to += by as f32;
        self.grabbed = self.grabbed.map(|from| from + by as f32);
    }

    pub fn drag(&mut self, dx: i32, gap: f32) {
        let from = *self.grabbed.get_or_insert(self.at.at);
        self.at.jump(from - dx as f32 / gap);
    }

    /// Coasts on at `speed`, px per second, but no further than `reach` tiles.
    pub fn drop(&mut self, speed: f32, gap: f32, reach: f32) {
        let Some(from) = self.grabbed.take() else { return };
        let moved = (from - self.at.at) * gap;
        let mut target = self.at.at + coast(-speed / gap);
        // However short a flick, it goes one further.
        if flicked(moved, speed) && (target - from).abs() < 0.5 {
            target = from - moved.signum();
        }
        let target = target.clamp(from - reach, from + reach);
        let speed = -speed / gap;
        self.at.to = floor(target + 0.5) as f32;
        self.at.speed = speed;
    }

    pub fn held(&self) -> bool {
        self.grabbed.is_some()
    }

    /// What it points at, not where the glide has got to.
    pub fn points_at(&self) -> i32 {
        if self.held() { floor(self.at.at + 0.5) } else { self.at.to as i32 }
    }

    pub fn step(&mut self, by: Step) -> bool {
        !self.held() && self.at.step(by)
    }
}

/// Which way a tap was from the tile in the middle, if it was next to it. What's
/// written below belongs to the one in the middle, however long it is.
pub fn beside(x: i32, y: i32) -> Option<i32> {
    let side = x - MID;
    (side.abs() > TILE / 2 + 8 && (y - TILE_Y).abs() <= TILE / 2 + REACH).then_some(side.signum())
}

/// Stands in for a picture that's on its way.
#[derive(Clone, Copy, PartialEq)]
pub struct Blank {
    glow: u8,
    /// It has taken so long that there probably is none.
    over: bool,
}

/// Has blanks breathe, all together, for as long as there's hope.
pub struct Waits {
    /// The first thing that has no picture, and since when.
    on: Option<usize>,
    since: u32,
    pub blank: Blank,
}

impl Waits {
    const HOPE_MS: u32 = 10_000;
    /// One breath.
    const BREATH_MS: u32 = 1800;

    pub const fn new() -> Waits {
        Waits { on: None, since: 0, blank: Blank { glow: 4, over: false } }
    }

    pub fn tick(&mut self, on: Option<usize>, by: Step, now: u32) -> bool {
        if on != self.on {
            (self.on, self.since) = (on, now);
        }
        if on.is_none() {
            return false;
        }
        let over = now.wrapping_sub(self.since) > Waits::HOPE_MS;
        let part = (now % Waits::BREATH_MS) as f32 / Waits::BREATH_MS as f32;
        let up = 1.0 - (part * 2.0 - 1.0).abs();
        let up = if over || by.calm { 0.0 } else { up * up * (3.0 - 2.0 * up) };
        let was = self.blank;
        self.blank = Blank { glow: lerp(4.0, 9.0, up) as u8, over };
        self.blank != was
    }
}

/// What a tile shows.
#[derive(Clone, Copy)]
pub enum Tile<'a> {
    Picture(Image),
    Blank(Blank),
    People(&'a [Person]),
}

impl From<Image> for Tile<'_> {
    fn from(image: Image) -> Self {
        Tile::Picture(image)
    }
}

/// What can be seen of things in a row: which, how many places it's away up to
/// one, where its middle is, and its size. That's `size` in the middle.
pub fn places(at: f32, gap: f32, size: f32, small: f32) -> impl Iterator<Item = (i32, f32, f32, f32)> {
    let base = floor(at);
    (base - 1..=base + 2).filter_map(move |i| {
        let away = i as f32 - at;
        let far = away.abs().min(1.0);
        let (x, size) = (MID as f32 + away * gap, size * lerp(1.0, small, far));
        (x + size / 2.0 >= 0.0 && x - size / 2.0 <= W as f32).then_some((i, far, x, size))
    })
}

/// Tiles in a row, `at` in the middle and full size. `gap` apart, and `small`
/// of their size once they're a whole place away.
pub fn tiles<'a, T: Into<Tile<'a>>>(l: &mut List, at: f32, gap: f32, small: f32, press: f32, tile: impl Fn(i32) -> Option<T>) {
    for (i, far, x, mut size) in places(at, gap, TILE as f32, small) {
        let Some(tile) = tile(i) else { continue };
        if far < 0.5 {
            size = pressed(size, press);
        }
        let alpha = lerp(32.0, 15.0, far) as u32;
        let (at, size) = (((x * 16.0) as i32, TILE_Y * 16), (size * 16.0) as i32);
        match tile.into() {
            Tile::Picture(image) => l.scaled(at.0, at.1, size, image, alpha),
            Tile::Blank(blank) => {
                let glow = (blank.glow as u32 * (alpha + 32) / 64).max(3);
                l.squircle(at.0, at.1, size, WHITE, glow);
                if blank.over {
                    icon(l, at.0 / 16, TILE_Y, ICONS_38, assets::MUSIC, WHITE, FAINT * alpha / 32);
                }
            }
            Tile::People(people) => {
                let n = people.len() as i32;
                // A little wider than a tile.
                let step = (size * 5 / 4 / n.max(1)).min(size);
                let size = step * 9 / 10;
                faces(l, (at.0 - (n - 1) * step / 2, at.1), size, step, people.iter(), alpha);
            }
        }
    }
}

pub fn tile(l: &mut List, press: f32, image: Image) {
    tiles(l, 0.0, W as f32, 1.0, press, |i| (i == 0).then_some(image));
}

/// What a code for phones is on, and drawn with. They have to stay far apart:
/// cameras need the difference.
#[derive(Clone, Copy)]
pub struct Paper {
    pub card: u16,
    pub ink: u16,
    /// The rest of the screen.
    pub around: u16,
}

/// A dot of it, and the empty edge around it.
const PITCH: i32 = 5;
const MARGIN: i32 = 17;

/// `y` is its middle.
pub fn code_dots(l: &mut List, code: &'static Code, paper: Paper, y: i32, alpha: u32) {
    let side = code.side as i32 * PITCH;
    l.code((W - side) / 2, y - side / 2, PITCH, code, paper.ink, alpha);
    // One corner inside another, all around the same point.
    let far = side / 2 - 7 * PITCH / 2;
    for (dx, dy) in [(-far, -far), (far, -far), (-far, far)] {
        for (dots, round, color) in [(7, 12, paper.ink), (5, 7, paper.card), (3, 7, paper.ink)] {
            let side = dots * PITCH;
            l.round(Rect::sized(W / 2 + dx - side / 2, y + dy - side / 2, side, side), round, color, alpha);
        }
    }
}

const CARD_Y: i32 = 142;

/// How wide the card under it is.
pub fn card_size(code: &Code) -> i32 {
    code.side as i32 * PITCH + MARGIN * 2
}

/// The shape of a tile, `size` px wide.
pub fn card(l: &mut List, paper: Paper, y: i32, size: f32, alpha: u32) {
    l.squircle(W / 2 * 16, y * 16, (size * 16.0) as i32, paper.card, alpha);
}

/// On a card, where a tile would be.
pub fn code(l: &mut List, code: &'static Code, paper: Paper) {
    card(l, paper, CARD_Y, card_size(code) as f32, 32);
    code_dots(l, code, paper, CARD_Y, 32);
}

pub fn code_caption(l: &mut List, title: &str, about: &str) {
    line(l, 256, assets::TITLE_28, title, WHITE, 32);
    line(l, 284, assets::TEXT_16, about, WHITE, QUIET);
}

/// On a tile that would play if it were tapped.
pub fn play_badge(l: &mut List) {
    l.round(Rect::sized(MID - 26, TILE_Y - 26, 52, 52), 26, BLACK, 19);
    icon(l, MID + 1, TILE_Y, ICONS_26, assets::PLAY, WHITE, 32);
}

/// Pictures give a little under the finger.
fn pressed(size: f32, press: f32) -> f32 {
    // Whole pixels, or every step of it would redraw the picture.
    (size - size * 0.04 * press) as i32 as f32
}

fn floor(v: f32) -> i32 {
    (v + 1000.0) as i32 - 1000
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Button {
    x: i32,
    y: i32,
    w: i32,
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

    fn rect(&self) -> Rect {
        Rect::sized(self.x - self.w / 2, self.y - 20, self.w, 40)
    }

    pub fn draw(&self, l: &mut List, icon: &str, text: &str, solid: Option<u16>) {
        let rect = self.rect();
        match solid {
            Some(color) => l.round(rect, 20, color, 32),
            None => veil(l, rect, 20, 6),
        }
        self.write(l, icon, text, if solid.is_some() { BLACK } else { WHITE });
    }

    fn write(&self, l: &mut List, icon: &str, text: &str, ink: u16) {
        let lead = if icon.is_empty() { 0 } else { 22 };
        let x = self.x - (TEXT_16.measure(text) + lead) / 2;
        l.text_at(x, self.y - 9, Align::Left, ICONS_18, icon, ink, 32);
        l.text_at(x + lead, self.y - TEXT_16.line_height() / 2, Align::Left, TEXT_16, text, ink, 32);
    }
}

/// Which of those on screen a finger is on.
pub fn on_button(x: i32, y: i32, all: &[Button]) -> Option<Button> {
    aimed(x, y, all.iter().map(|b| (b.rect(), b.reach, *b)))
}

/// Two answers to one question, the likely one on the right.
pub const LEFT: Button = Button::new(MID - 52, 246, 92);
pub const RIGHT: Button = Button::new(MID + 52, 246, 92);
/// The likely one first: it gets the taps right between them.
pub const ANSWERS: [Button; 2] = [RIGHT, LEFT];

/// Where every sheet and page closes. Below a list, the list goes first.
pub const BACK: Button = Button::new(MID, 303, 96).alone();

pub fn back(l: &mut List) {
    BACK.draw(l, assets::BACK, "Back", None);
}

/// On top of a list.
pub fn heading(l: &mut List, title: &str, hint: &str) {
    line(l, 46, TEXT_22, title, WHITE, 32);
    line(l, 72, TEXT_16, hint, WHITE, QUIET);
}

pub enum End<'a> {
    Value(Str<48>),
    Chosen(bool),
    /// Who it's by, below, and whether it's the one that's on.
    Song { by: &'a str, cover: Result<Image, Blank>, on: bool },
    /// A line about it, below, and whether it's the one that's on.
    Episode { about: Str<48>, on: bool },
    /// A line about it, below, and a switch that's so far on its way from off to
    /// on. Nothing if there's nothing to switch.
    Switch { about: Str<48>, on: Option<f32>, color: u16 },
    /// The line in its colors, in front, and when it leaves.
    Leaves { line: &'a str, color: u16, ink: u16, next: Str<48> },
}

pub struct Row<'a> {
    pub icon: &'a str,
    pub name: &'a str,
    pub end: End<'a>,
}

/// A list of pills. The knob moves through it, and a finger can go straight
/// to any of them.
pub struct Rows {
    cursor: Spring,
    /// Middle of the first one.
    top: i32,
    /// How many are on screen; the rest scrolls.
    fits: usize,
}

const ROW: i32 = 58;
const ROW_W: i32 = 240;

impl Rows {
    pub const fn new(top: i32, fits: usize) -> Rows {
        Rows { cursor: Spring::new(0.0, 40.0), top, fits }
    }

    pub fn at(&self) -> usize {
        self.cursor.to as usize
    }

    pub fn jump(&mut self, to: usize) {
        self.cursor.jump(to as f32);
    }

    pub fn turn(&mut self, by: i32, count: usize, s: &mut Services) {
        // Quick turns cover more of a list that would take many.
        let by = if count > 40 { by * by.abs().min(8) } else { by };
        let to = (self.cursor.to + by as f32).clamp(0.0, count.max(1) as f32 - 1.0);
        if to != self.cursor.to {
            self.cursor.to = to;
            s.act(Haptic::Tick);
        }
    }

    pub fn tick(&mut self, by: Step) -> bool {
        self.cursor.step(by)
    }

    /// There's more than fits on screen.
    pub fn longer(&self, count: usize) -> bool {
        count > self.fits
    }

    /// Follows a finger `dy` px from where it took hold, at `from`. Returns how
    /// far past the top of the list it has pulled.
    pub fn drag(&mut self, from: f32, dy: i32, count: usize) -> i32 {
        let most = count.saturating_sub(self.fits) as f32;
        let scroll = from - dy as f32 / ROW as f32;
        if most > 0.0 && self.scroll(count) != scroll.clamp(0.0, most) {
            self.cursor.jump(scroll.clamp(0.0, most) + (self.fits / 2) as f32);
        }
        (-scroll * ROW as f32).max(0.0) as i32
    }

    /// The finger let go, moving at `speed` px per second.
    pub fn drop(&mut self, speed: f32, count: usize) {
        let to = self.cursor.at - coast(speed) / ROW as f32;
        self.cursor.to = floor(to.clamp(0.0, count.max(1) as f32 - 1.0) + 0.5) as f32;
    }

    pub fn scroll(&self, count: usize) -> f32 {
        let most = count.saturating_sub(self.fits) as f32;
        (self.cursor.at - (self.fits / 2) as f32).clamp(0.0, most)
    }

    pub fn tap(&mut self, y: i32, count: usize) -> Option<usize> {
        let slot = (y - self.top + ROW / 2).div_euclid(ROW);
        (0..self.fits.min(count) as i32).contains(&slot).then(|| {
            self.cursor.to = (slot as f32 + self.scroll(count) + 0.5) as i32 as f32;
            self.at()
        })
    }

    pub fn draw<'a>(&self, l: &mut List, count: usize, row: impl Fn(usize) -> Row<'a>) {
        let scroll = self.scroll(count);
        // At the edge, how much of the list this is. It can't slide along.
        if count > self.fits && l.offset.1 == 0 {
            const LONG: f32 = 7000.0;
            let bar = |from: f32, to: f32| Arc {
                outer: 172 * 16,
                inner: 167 * 16,
                start: (16384.0 - LONG / 2.0 + from * LONG) as u16,
                sweep: ((to - from) * LONG) as u32,
            };
            let all = count as f32;
            l.arc(bar(0.0, 1.0), WHITE, 5);
            let long = (self.fits as f32 / all).max(0.06);
            let from = scroll / (all - self.fits as f32) * (1.0 - long);
            l.arc(bar(from, from + long), WHITE, 26);
        }
        let last = self.fits as f32 - 1.0;
        let more = (count as f32 - self.fits as f32 - scroll).clamp(0.0, 1.0);
        let less = scroll.min(1.0);
        let first = scroll as usize;
        for i in first..count.min(first + self.fits + 1) {
            let slot = i as f32 - scroll;
            // Gone half a row outside the list. The outermost ones are dimmed
            // while there's more past them.
            let out = (-slot).max(slot - last).max(0.0) * 2.0;
            let edge = less * (1.0 - slot).clamp(0.0, 1.0) + more * (slot - last + 1.0).clamp(0.0, 1.0);
            let seen = (1.0 - out) * (1.0 - edge.min(1.0) * 0.45);
            if seen <= 0.03 {
                continue;
            }
            let lit = 1.0 - (i as f32 - self.cursor.at).abs().min(1.0);
            let y = self.top + (slot * ROW as f32) as i32;
            let before = l.alpha;
            l.alpha = (before as f32 * seen) as u8;
            pill_row(l, y, lit, row(i));
            l.alpha = before;
        }
    }
}

const SONG_W: i32 = 268;

fn song_row(l: &mut List, y: i32, lit: f32, title: &str, by: &str, cover: Result<Image, Blank>, on: bool) {
    let left = MID - SONG_W / 2;
    veil(l, Rect::sized(left, y - 26, SONG_W, 52), 18, (lit * 7.0) as u32);
    let mid = left + 5 + THUMB / 2;
    match cover {
        Ok(image) => l.scaled(mid * 16, y * 16, THUMB * 16, image, 32),
        Err(blank) => {
            let glow = blank.glow as u32;
            l.round(Rect::sized(mid - THUMB / 2, y - THUMB / 2, THUMB, THUMB), 13, WHITE, glow);
            if blank.over {
                icon(l, mid, y, ICONS_18, assets::MUSIC, WHITE, FAINT);
            }
            // Nobody has said what it's called yet either.
            if title.is_empty() {
                for (y, wide) in [(y - 10, 132), (y + 11, 84)] {
                    l.round(Rect::sized(left + THUMB + 17, y - 5, wide, 10), 5, WHITE, glow);
                }
            }
        }
    }
    two_lines(l, left + THUMB + 17, y, lit, title, by, if on { 42 } else { 14 });
    playing_mark(l, y, on);
}

/// Up to `end` before the end of a row as wide as a song's.
fn two_lines(l: &mut List, x: i32, y: i32, lit: f32, title: &str, by: &str, end: i32) {
    let room = MID + SONG_W / 2 - x - end;
    l.text_at(x, y - 11 - TEXT_18.line_height() / 2, Align::Left, TEXT_18, fit(&TEXT_18, title, room).as_str(), WHITE, lerp(SOFT as f32, 32.0, lit) as u32);
    l.text_at(x, y + 11 - TEXT_16.line_height() / 2, Align::Left, TEXT_16, fit(&TEXT_16, by, room).as_str(), WHITE, QUIET);
}

fn playing_mark(l: &mut List, y: i32, on: bool) {
    if on {
        icon(l, MID + SONG_W / 2 - 24, y, ICONS_18, assets::SOUND, WHITE, 32);
    }
}

const SWITCH_X: i32 = MID + SONG_W / 2 - 60;

/// Whether that's on the switch at the end of a row.
pub fn on_switch(x: i32) -> bool {
    x > SWITCH_X - 14
}

fn switch(l: &mut List, y: i32, on: f32, color: u16) {
    let on = on.clamp(0.0, 1.0);
    let back = mix(THIN, color, (on * 32.0) as u32);
    l.round(Rect::sized(SWITCH_X, y - 14, 48, 28), 14, back, lerp(8.0, 32.0, on) as u32);
    l.round(Rect::sized(SWITCH_X + 3 + (on * 20.0) as i32, y - 11, 22, 22), 11, WHITE, lerp(20.0, 32.0, on) as u32);
}

/// How wide the sign of a bus or a tram is.
pub fn badge_width(line: &str) -> i32 {
    (TEXT_16.measure(line) + 14).max(34)
}

pub fn badge(l: &mut List, x: i32, y: i32, line: &str, color: u16, ink: u16) {
    let wide = badge_width(line);
    l.round(Rect::sized(x, y - 12, wide, 24), 8, color, 32);
    l.text_at(x + wide / 2, y - TEXT_16.line_height() / 2, Align::Center, TEXT_16, line, ink, 32);
}

fn leaves_row(l: &mut List, y: i32, lit: f32, to: &str, (line, color, ink): (&str, u16, u16), next: &str) {
    let (left, right) = (MID - SONG_W / 2, MID + SONG_W / 2);
    veil(l, Rect::sized(left, y - 25, SONG_W, 50), 25, lerp(3.0, 7.0, lit) as u32);
    badge(l, left + 13, y, line, color, ink);
    // Those above and below start in the same place, unless one has a long name.
    let x = left + 13 + badge_width(line).max(38) + 10;
    let strong = lerp(SOFT as f32, 32.0, lit) as u32;
    let wide = TEXT_18.measure(next);
    l.text_at(right - 18, y - TEXT_18.line_height() / 2, Align::Right, TEXT_18, next, WHITE, strong);
    let to = fit(&TEXT_18, to, right - 18 - wide - 10 - x);
    l.text_at(x, y - TEXT_18.line_height() / 2, Align::Left, TEXT_18, to.as_str(), WHITE, strong);
}

fn pill_row(l: &mut List, y: i32, lit: f32, r: Row) {
    if let End::Leaves { line, color, ink, next } = r.end {
        return leaves_row(l, y, lit, r.name, (line, color, ink), next.as_str());
    }
    if let End::Episode { about, on } = r.end {
        let left = MID - SONG_W / 2;
        veil(l, Rect::sized(left, y - 26, SONG_W, 52), 18, lerp(3.0, 7.0, lit) as u32);
        two_lines(l, left + 18, y, lit, r.name, about.as_str(), if on { 42 } else { 14 });
        return playing_mark(l, y, on);
    }
    if let End::Switch { about, on, color } = r.end {
        let left = MID - SONG_W / 2;
        veil(l, Rect::sized(left, y - 26, SONG_W, 52), 20, lerp(3.0, 7.0, lit) as u32);
        if let Some(on) = on {
            switch(l, y, on, color);
        }
        return two_lines(l, left + 18, y, lit, r.name, about.as_str(), 66);
    }
    if let End::Song { by, cover, on } = r.end {
        return song_row(l, y, lit, r.name, by, cover, on);
    }
    let left = MID - ROW_W / 2;
    veil(l, Rect::sized(left, y - 25, ROW_W, 50), 25, lerp(3.0, 7.0, lit) as u32);
    let text = y - TEXT_18.line_height() / 2;
    let ink = lerp(SOFT as f32, 32.0, lit) as u32;
    let mut x = left + 22;
    if !r.icon.is_empty() {
        l.text_at(left + 18, y - 9, Align::Left, ICONS_18, r.icon, WHITE, ink);
        x = left + 47;
    }
    let right = left + ROW_W;
    match r.end {
        End::Chosen(on) => {
            l.text_at(x, text, Align::Left, TEXT_18, fit(&TEXT_18, r.name, right - 46 - x).as_str(), WHITE, ink);
            if on {
                l.round(Rect::sized(right - 38, y - 13, 26, 26), 13, WHITE, 32);
                icon(l, right - 25, y, ICONS_18, assets::CHECK, BLACK, 32);
            } else {
                icon(l, right - 25, y, ICONS_26, assets::RING, WHITE, FAINT);
            }
        }
        End::Song { .. } | End::Episode { .. } | End::Switch { .. } | End::Leaves { .. } => {}
        End::Value(v) => {
            // The longer one gives way, down to half the row.
            let room = right - 20 - x - 12;
            let name = fit(&TEXT_18, r.name, (room - TEXT_16.measure(v.as_str())).max(room / 2));
            x += l.text_at(x, text, Align::Left, TEXT_18, name.as_str(), WHITE, ink) + 12;
            let v = fit(&TEXT_16, v.as_str(), right - 20 - x);
            l.text_at(right - 20, y - TEXT_16.line_height() / 2, Align::Right, TEXT_16, v.as_str(), WHITE, QUIET);
        }
    }
}

/// Sixty marks around the edge, `lit` of them bright.
pub fn ticks(l: &mut List, lit: f32, color: u16, alpha: u32) {
    for (i, (x, y)) in assets::TICK_AT.iter().enumerate() {
        let mark = [b'0' + i as u8];
        let Ok(mark) = core::str::from_utf8(&mark) else { return };
        let on = (lit - i as f32).clamp(0.0, 1.0);
        l.text_at(*x, *y, Align::Left, assets::TICKS, mark, color, lerp(8.0, alpha as f32, on) as u32);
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

/// Volume around the bezel, from lower left to lower right. Bold while it's being
/// turned, then thin.
pub struct Dial {
    /// Sweeps in once the app it's around has arrived.
    open: Spring,
    value: Spring,
    bold: Spring,
    seen: Spring,
    turned_at: u32,
    /// The number is worth showing.
    pub turned: bool,
}

const REST_MS: u32 = 1100;
/// Three quarters of the way around; the gap is at the bottom.
const SWEEP: f32 = 49152.0;
const START: u16 = 40960;
const OUTER: i32 = 178 * 16;

impl Dial {
    pub const fn new() -> Dial {
        Dial {
            open: Spring::new(0.0, 18.0),
            value: Spring::new(-1.0, 50.0), bold: Spring::new(0.0, 30.0), seen: Spring::new(1.0, 30.0), turned_at: 0, turned: false }
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        s.volume_by(by);
        self.turned_at = s.now();
        self.turned = s.modules.offers(Ability::Speakers);
    }

    /// `still` while the app fills the screen. The volume belongs to the edge of
    /// the glass, so it goes as the app leaves that and returns when it's back.
    pub fn tick(&mut self, by: Step, around: bool, still: bool, s: &Services) -> bool {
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
        self.seen.rate = if still { 24.0 } else { 160.0 };
        self.seen.step(by) | self.open.step(by) | self.value.step(by) | self.bold.step(by) | self.turned
    }

    pub fn draw(&self, l: &mut List) {
        let (open, seen) = (self.open.at, self.seen.at);
        if open < 0.01 || seen < 0.02 {
            return;
        }
        let bold = self.bold.at.clamp(0.0, 1.0);
        let width = (4.0 + bold * 4.0) as i32 * 16;
        let arc = |share: f32| {
            // Steps finer than a pixel at this radius would redraw for nothing.
            let sweep = ((share.clamp(0.0, 1.0) * SWEEP) as u32 & !31).max(32);
            Arc { outer: OUTER, inner: OUTER - width, start: START, sweep }
        };
        l.arc(arc(open), THIN, (lerp(4.0, 6.0, bold) * seen) as u32);
        l.arc(arc(self.value.at * open), WHITE, (lerp(14.0, 32.0, bold) * seen) as u32);
    }
}
