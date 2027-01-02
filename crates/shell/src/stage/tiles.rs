//! What stands in a row to turn through: covers, icons and people.

use gfx::{Align, Image, List, Rect, W, rgb};

use super::{FAINT, LINE_Y, MID, QUIET, REACH, TILE_Y, TITLE_Y, caption, flicked, floor, icon, line};
use crate::anim::{Spring, Step, coast, lerp, smooth};
use crate::assets::{self, ICONS_26, ICONS_38, TEXT_16, THUMB, TILE, TITLE_28};
use crate::host::Cover;
use crate::text::{Str, fit};
use crate::{BLACK, WHITE};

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
    pub name: Str<48>,
    pub picture: Option<Cover>,
    /// Behind the first letter of the name, without a picture.
    pub color: u16,
}

/// For those, one after the other.
pub const COLORS: [u16; 5] = [rgb(0xE0568B), rgb(0x3D7DE0), rgb(0xE08A2E), rgb(0x7C5CE0), rgb(0x2FA37C)];

/// Next to each other, all in 1/16 px: the middle of the first one is at `x`
/// and `y`, and the next one's is `step` further.
pub(super) fn faces<'a>(l: &mut List, (mut x, y): (i32, i32), size: i32, step: i32, people: impl Iterator<Item = &'a Person>, alpha: u32) {
    for person in people {
        match person.picture {
            Some(Cover { large: Some(image), .. }) if size > THUMB * 16 => l.scaled(x, y, size, image.round(), alpha),
            Some(Cover { small, .. }) => l.scaled(x, y, size, small.round(), alpha),
            None => {
                let r = size >> 5;
                l.round(Rect::sized((x >> 4) - r, (y >> 4) - r, r * 2 + 1, r * 2 + 1), r, person.color, alpha);
                let name = person.name.as_str();
                let first = &name[..name.chars().next().filter(|_| size > 20 * 16).map_or(0, char::len_utf8)];
                icon(l, x >> 4, y >> 4, if size > THUMB * 16 { TITLE_28 } else { TEXT_16 }, first, WHITE, alpha);
            }
        }
        x += step;
    }
}

/// One of them, around `x` and `y`, in px.
pub fn face(l: &mut List, person: &Person, x: f32, y: f32, size: f32, alpha: u32) {
    faces(l, ((x * 16.0) as i32, (y * 16.0) as i32), (size * 16.0) as i32, 0, core::iter::once(person), alpha);
}

/// Between covers while choosing one, and while the neighbors of what plays
/// hide off screen.
pub const NEAR: f32 = 160.0;
pub const FAR: f32 = 290.0;

/// How far apart they are, `browse` of the way from listening to choosing.
pub fn gap(browse: f32) -> f32 {
    lerp(FAR, NEAR, browse.clamp(0.0, 1.0))
}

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

    /// Which of `count` that is, for they go round.
    pub fn center(&self, count: usize) -> usize {
        self.points_at().rem_euclid(count.max(1) as i32) as usize
    }

    /// Nobody holds it and it has stopped.
    pub fn rests(&self) -> bool {
        !self.held() && self.at.at == self.at.to
    }

    /// Someone else chose the one at `to`, so it goes there by the shorter way
    /// round.
    pub fn follow(&mut self, to: usize, count: usize) {
        if !self.held() && to != self.center(count) {
            let n = count as i32;
            let by = (to as i32 - self.center(count) as i32).rem_euclid(n);
            self.by(if by > n / 2 { by - n } else { by });
        }
    }

    /// Whether something is in front of the `others` has changed. They stay where
    /// they are, unless it was the one in the middle.
    pub fn led(&mut self, was: bool, is: bool, others: usize) {
        let at = self.points_at();
        let place = at.rem_euclid((others as i32 + was as i32).max(1));
        match place + is as i32 - was as i32 {
            -1 => self.jump(0),
            to => self.shift(to - at),
        }
    }

    pub fn step(&mut self, by: Step) -> bool {
        !self.held() && self.at.step(by)
    }
}

/// Choosing something else while something plays. Left alone, that's soon over.
pub struct Looking(Option<u32>);

impl Looking {
    const LONG_MS: u32 = 8000;

    pub const fn new() -> Looking {
        Looking(None)
    }

    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    pub fn start(&mut self, now: u32) {
        self.0 = Some(now);
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }

    /// They're still at it, if they were.
    pub fn touch(&mut self, now: u32) {
        self.0 = self.0.map(|_| now);
    }

    pub fn is_over(&self, now: u32) -> bool {
        self.0.is_some_and(|since| now.wrapping_sub(since) > Looking::LONG_MS)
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
    pub(super) glow: u8,
    /// It has taken so long that there probably is none.
    pub(super) over: bool,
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
        let up = if over || by.calm { 0.0 } else { smooth(up) };
        let was = self.blank;
        self.blank = Blank { glow: lerp(4.0, 9.0, up) as u8, over };
        self.blank != was
    }

    /// The picture, or what stands in for it.
    pub fn tile(&self, picture: Option<Image>) -> Tile<'static> {
        picture.map_or(Tile::Blank(self.blank), Tile::Picture)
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

/// On a tile that would play if it were tapped.
pub fn play_badge(l: &mut List) {
    l.round(Rect::sized(MID - 26, TILE_Y - 26, 52, 52), 26, BLACK, 19);
    icon(l, MID + 1, TILE_Y, ICONS_26, assets::PLAY, WHITE, 32);
}

/// Pictures give a little under the finger.
pub fn pressed(size: f32, press: f32) -> f32 {
    // Steps finer than that would redraw the picture for nothing.
    ((size - size * 0.04 * press) * 4.0) as i32 as f32 / 4.0
}
