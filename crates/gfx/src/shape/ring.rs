//! Sixty marks around the edge, each with a length, a place and a light of its
//! own. Or one line through all of them.

use crate::shape::bar::{self, Bar};
use crate::tile::Target;
use crate::{Rect, W, trig};

pub const MARKS: usize = 60;

/// It ends in half circles, and `out` and `long` are to the middle of those, in
/// 1/8 px: how far from the edge of the glass the outer one is, and how far the
/// inner one from that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tick {
    pub out: u16,
    pub long: u16,
    pub color: u16,
    /// 0..=32.
    pub alpha: u8,
}

/// The first one points up, or `turn` on from there. `width` is in 1/16 px.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ring {
    pub turn: u16,
    pub width: i32,
    /// Each goes to where the next one starts, however long it is.
    pub joined: bool,
    pub ticks: [Tick; MARKS],
}

impl Ring {
    pub const NONE: Ring = Ring { turn: 0, width: 0, joined: false, ticks: [Tick { out: 0, long: 0, color: 0, alpha: 0 }; MARKS] };

    pub fn hash(&self) -> u32 {
        let ticks = self.ticks.iter().flat_map(|t| [(t.out as u32) << 16 | t.long as u32, (t.color as u32) << 16 | t.alpha as u32]);
        crate::list::hash([self.turn as u32, self.width as u32, self.joined as u32].into_iter().chain(ticks))
    }

    /// Where each of them points, Q14.
    pub fn directions(&self) -> [(i16, i16); MARKS] {
        core::array::from_fn(|i| {
            let (x, y) = trig::direction(self.turn.wrapping_add((i * 65536 / MARKS) as u16));
            (x as i16, y as i16)
        })
    }

    /// One of them, around a place in 1/16 px, `zoom` of 256 as large.
    fn bar(&self, i: usize, ways: &[(i16, i16); MARKS], at: (i32, i32), zoom: i32) -> Bar {
        // So far in from the edge.
        let end = |i: usize, far: u16| {
            let r = (W * 8 - far as i32 * 2) * zoom >> 8;
            (at.0 + (ways[i].0 as i32 * r >> 14), at.1 + (ways[i].1 as i32 * r >> 14))
        };
        let tick = &self.ticks[i];
        let next = (i + 1) % MARKS;
        let to = if self.joined { end(next, self.ticks[next].out) } else { end(i, tick.out + tick.long) };
        Bar { from: end(i, tick.out), to, width: (self.width * zoom >> 8).max(16) }
    }
}

/// Small boxes around those that aren't the same in both, so that not all of
/// the screen has to be drawn again.
pub fn differ(a: Option<&Ring>, b: Option<&Ring>, at: (i32, i32), zoom: i32, mut each: impl FnMut(Rect)) {
    const TOGETHER: usize = 3;
    let moved = match (a, b) {
        (Some(a), Some(b)) => (a.turn, a.width, a.joined) != (b.turn, b.width, b.joined),
        _ => true,
    };
    let ways = [a, b].map(|ring| ring.map(Ring::directions));
    for first in (0..MARKS).step_by(TOGETHER) {
        let mut all: Option<Rect> = None;
        for i in first..first + TOGETHER {
            let tick = |ring: Option<&Ring>| {
                ring.filter(|r| r.ticks[i].alpha > 0).map(|r| (r.ticks[i], r.joined.then(|| r.ticks[(i + 1) % MARKS].out)))
            };
            if !moved && tick(a) == tick(b) {
                continue;
            }
            for (ring, ways) in [a, b].iter().zip(&ways) {
                let (Some(ring), Some(ways)) = (ring, ways) else { continue };
                if ring.ticks[i].alpha == 0 {
                    continue;
                }
                let bounds = ring.bar(i, ways, at, zoom).bounds();
                all = Some(all.map_or(bounds, |r| r.union(bounds)));
            }
        }
        if let Some(rect) = all {
            each(rect);
        }
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, ring: &Ring, ways: &[(i16, i16); MARKS], at: (i32, i32), zoom: i32, a: u32) {
    for (i, tick) in ring.ticks.iter().enumerate() {
        if tick.alpha == 0 {
            continue;
        }
        let bar = ring.bar(i, ways, at, zoom);
        let area = area.intersect(bar.bounds());
        if !area.is_empty() {
            bar::draw(t, area, &bar, tick.color, tick.alpha as u32 * a >> 5);
        }
    }
}
