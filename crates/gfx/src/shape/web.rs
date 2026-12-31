//! Six sides around the middle of the screen, walls that come in along them, and
//! what each leaves behind.
//!
//! On its way through one side, a row of pixels crosses the edges of all the
//! walls there at the same angle. So where it changes color takes one
//! multiplication each, and every pixel is only written once.

use crate::list::hash;
use crate::kernels::{blend_color, mix};
use crate::tile::Target;
use crate::trig::direction;
use crate::Rect;

pub const SIDES: usize = 6;
pub const RINGS: usize = 4;
const SIDE: i32 = 65536 / SIDES as i32;

/// Lengths are in 1/16 px, from the middle to the flat of a side.
#[derive(Clone, Copy, PartialEq)]
pub struct Web {
    /// Where the middle of the first side is.
    pub turn: u16,
    /// How large the one in the middle is.
    pub core: i16,
    /// Where walls start, the nearest first, and which sides they're on.
    pub rings: [i16; RINGS],
    pub walls: [u8; RINGS],
    pub thick: i16,
    pub trail: i16,
    /// How strong they are, 0..=32.
    pub strong: u8,
    /// Every other side has the second one.
    pub ground: [u16; 2],
    pub ink: u16,
    pub inside: u16,
}

impl Web {
    pub(crate) const NONE: Web = Web {
        turn: 0,
        core: 0,
        rings: [0; RINGS],
        walls: [0; RINGS],
        thick: 0,
        trail: 0,
        strong: 0,
        ground: [0; 2],
        ink: 0,
        inside: 0,
    };

    pub(crate) fn hash(&self) -> u32 {
        let Web { turn, core, rings, walls, thick, trail, strong, ground, ink, inside } = *self;
        let pair = |a: u16, b: u16| (a as u32) << 16 | b as u32;
        let shape = [pair(turn, core as u16), pair(thick as u16, trail as u16), u32::from_le_bytes(walls), strong as u32];
        let colors = [pair(ground[0], ground[1]), pair(ink, inside)];
        hash(shape.into_iter().chain(colors).chain(rings.map(|r| r as u16 as u32)))
    }
}

/// How thick the edge of the one in the middle is.
const EDGE: i32 = 56;
/// How strong a trail is step by step, of 32.
const TRAIL: [u32; 4] = [9, 6, 4, 2];
/// The one in the middle has two, and each wall has one and its trail.
const MOST: usize = 3 + RINGS * (2 + TRAIL.len());

/// Its colors along one side from the middle out, and where each starts.
#[derive(Clone, Copy)]
struct Colors {
    from: [i16; MOST],
    color: [u16; MOST],
    count: usize,
}

impl Colors {
    const NONE: Colors = Colors { from: [0; MOST], color: [0; MOST], count: 0 };

    fn add(&mut self, from: i32, color: u16) {
        // Edges are a pixel wide, so less than that wouldn't show.
        if self.count > 0 && from < self.from[self.count - 1] as i32 + 16 {
            self.color[self.count - 1] = color;
        } else if self.count < MOST {
            (self.from[self.count], self.color[self.count]) = (from.min(i16::MAX as i32) as i16, color);
            self.count += 1;
        }
    }

    /// `far` is in 1/16 px and Q14.
    #[inline(always)]
    fn at(&self, far: i32) -> u16 {
        let far = far >> 14;
        let mut i = self.count - 1;
        while i > 0 && far < self.from[i] as i32 - 8 {
            i -= 1;
        }
        if i == 0 { self.color[0] } else { self.edge(i, far) }
    }

    /// On the way to that one from the one before it.
    #[inline(always)]
    fn edge(&self, i: usize, far: i32) -> u16 {
        mix(self.color[i - 1], self.color[i], ((far - self.from[i] as i32 + 8) * 2).clamp(0, 32) as u32)
    }
}

/// What a row above or below the middle comes through from left to right.
#[derive(Clone, Copy)]
struct Half {
    sides: [u8; 4],
    /// Which way the line after each of them goes, Q14, how far to the right that
    /// is per row, and on how many pixels to either side it can be seen.
    lines: [(i32, i32); 3],
    slants: [f32; 3],
    wides: [f32; 3],
    count: usize,
}

/// What every tile needs.
pub struct Ready {
    colors: [Colors; SIDES],
    ways: [(i32, i32); SIDES],
    /// Px to the right for each px outwards.
    pers: [f32; SIDES],
    halves: [Half; 2],
}

impl Ready {
    pub const fn new() -> Ready {
        const HALF: Half = Half { sides: [0; 4], lines: [(0, 0); 3], slants: [0.0; 3], wides: [0.0; 3], count: 0 };
        Ready { colors: [Colors::NONE; SIDES], ways: [(0, 0); SIDES], pers: [0.0; SIDES], halves: [HALF; 2] }
    }

    pub fn place(&mut self, web: &Web, zoom: i32) {
        let zoomed = |v: i32| v * zoom >> 8;
        for (side, colors) in self.colors.iter_mut().enumerate() {
            let ground = web.ground[side & 1];
            let core = web.core as i32;
            colors.count = 0;
            colors.add(i16::MIN as i32, web.inside);
            colors.add(zoomed(core - EDGE), web.ink);
            colors.add(zoomed(core), ground);
            for (at, _) in web.rings.iter().zip(web.walls).filter(|(_, walls)| walls >> side & 1 == 1) {
                let at = *at as i32;
                let (wall, step) = (at + web.thick as i32, web.trail as i32 / TRAIL.len() as i32);
                let strong = web.strong as u32;
                let steps = TRAIL.iter().zip(0..).map(|(share, i)| (wall + i * step, share * strong >> 5));
                let parts = [(at, strong)].into_iter().chain(steps).chain([(wall + web.trail as i32, 0)]);
                for (from, strong) in parts.filter(|(from, _)| *from > core - web.thick as i32 - web.trail as i32) {
                    // Those further in are behind the one in the middle.
                    colors.add(zoomed(from.max(core)), mix(ground, web.ink, strong));
                }
            }
            self.ways[side] = direction(web.turn.wrapping_add((side as i32 * SIDE) as u16));
            let across = self.ways[side].0;
            self.pers[side] = if across == 0 { 0.0 } else { 16384.0 / across as f32 };
        }
        // Clockwise above the middle, the other way below, and both from the left.
        for (half, way) in self.halves.iter_mut().zip([1, -1]) {
            let mut side = (0xC000 - web.turn as i32 + SIDE / 2).rem_euclid(65536) / SIDE;
            half.count = 0;
            half.sides[0] = side.min(SIDES as i32 - 1) as u8;
            for _ in 0..half.lines.len() {
                let line = direction(web.turn.wrapping_add((side * SIDE + way * SIDE / 2) as u16));
                if line.1 * way >= 0 {
                    break;
                }
                side += way;
                half.lines[half.count] = line;
                half.slants[half.count] = line.0 as f32 / line.1 as f32;
                half.wides[half.count] = 8192.0 / line.1.abs() as f32;
                half.count += 1;
                half.sides[half.count] = side.rem_euclid(SIDES as i32) as u8;
            }
        }
    }
}

/// The first pixel at or after `x`.
#[inline(always)]
fn from(x: f32) -> i32 {
    // What's far outside of the screen can be anywhere there.
    let x = if x < -900.0 { -900.0 } else if x > 900.0 { 900.0 } else { x };
    // SAFETY: it's between those now.
    unsafe { (x + 1024.999_9).to_int_unchecked::<i32>() - 1024 }
}

#[inline(always)]
fn run(row: &mut [u16], color: u16, a: u32) {
    if a == 32 && row.len() < 16 {
        row.iter_mut().for_each(|p| *p = color);
    } else {
        blend_color(row, color, a);
    }
}

/// Its middle is `at`, in 1/16 px.
#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, ready: &Ready, at: (i32, i32), a: u32) {
    // In px, to the middle of the first pixel.
    let mid = (at.0 - 8) as f32 / 16.0;
    for y in area.y0..area.y1 {
        let down = y * 16 + 8 - at.1;
        let (row, down_px) = (t.row(y, area.x0, area.x1), down as f32 / 16.0);
        let half = &ready.halves[(down > 0) as usize];
        let mut x = area.x0;
        let across = |x: i32| x * 16 + 8 - at.0;
        for i in 0..=half.count {
            let side = half.sides[i] as usize;
            // The line to the next one, and the pixels it goes through.
            let (start, end) = if i < half.count {
                let line = mid + down_px * half.slants[i];
                (from(line - half.wides[i]).min(area.x1), from(line + half.wides[i]).min(area.x1))
            } else {
                (area.x1, area.x1)
            };
            if x < start {
                along(&mut row[(x - area.x0) as usize..(start - area.x0) as usize], x, across(x), down, ready, side, mid, a);
                x = start;
            }
            if x < end {
                let (lx, ly) = half.lines[i];
                let (left, right) = (side, half.sides[i + 1] as usize);
                let far = |side: usize, dx: i32| dx * ready.ways[side].0 + down * ready.ways[side].1;
                for p in &mut row[(x - area.x0) as usize..(end - area.x0) as usize] {
                    let dx = across(x);
                    let past = (dx * ly - down * lx) >> 14;
                    let past = if ly > 0 { past } else { -past };
                    let cover = ((past + 8) * 2).clamp(0, 32) as u32;
                    let color = mix(ready.colors[left].at(far(left, dx)), ready.colors[right].at(far(right, dx)), cover);
                    *p = if a == 32 { color } else { mix(*p, color, a) };
                    x += 1;
                }
            }
        }
    }
}

/// Part of a row that's within one side, from `x` on.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn along(row: &mut [u16], x: i32, dx: i32, down: i32, ready: &Ready, side: usize, mid: f32, a: u32) {
    let (colors, (nx, ny), per) = (&ready.colors[side], ready.ways[side], ready.pers[side]);
    let far = dx * nx + down * ny;
    if nx == 0 {
        return run(row, colors.at(far), a);
    }
    let end = x + row.len() as i32;
    // Where it's as far out as that, in px.
    let zero = mid - (down * ny) as f32 / 16384.0 / 16.0 * per;
    let place = |far: i32| from(zero + far as f32 * (1.0 / 16.0) * per);
    let outwards = nx > 0;
    let now = far >> 14;
    // The next edge, and the color until there.
    let mut i = 1;
    while i < colors.count && now >= colors.from[i] as i32 + if outwards { 8 } else { -8 } {
        i += 1;
    }
    if !outwards {
        i -= 1;
    }
    let mut at = x;
    loop {
        let (last, color) = if outwards { (i >= colors.count, colors.color[i - 1]) } else { (i == 0, colors.color[i]) };
        let (start, stop) = if last {
            (end, end)
        } else {
            let edge = colors.from[i] as i32;
            let (first, then) = if outwards { (edge - 8, edge + 8) } else { (edge + 8, edge - 8) };
            (place(first).min(end), place(then).min(end))
        };
        if at < start {
            run(&mut row[(at - x) as usize..(start - x) as usize], color, a);
            at = start;
        }
        if at < stop {
            let mut far = far + (at - x) * 16 * nx;
            for p in &mut row[(at - x) as usize..(stop - x) as usize] {
                let color = colors.edge(i, far >> 14);
                *p = if a == 32 { color } else { mix(*p, color, a) };
                far += 16 * nx;
            }
            at = stop;
        }
        if at >= end {
            return;
        }
        if outwards { i += 1 } else { i -= 1 }
    }
}
