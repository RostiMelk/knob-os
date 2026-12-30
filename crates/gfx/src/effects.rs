//! Glass, and what has to be ready before any of it can be drawn. Frost and the
//! rim's light are worked out in the same memory, so there's only one at a time.

use crate::engine::TILE_PX;
use crate::frost::{self, BLURS, Map, Planes};
use crate::list::{Cmd, List, Shape};
use crate::rim::{self, Rim, Table};
use crate::tile::Target;
use crate::{H, Rect, W};

#[repr(C, align(16))]
union Work {
    map: Map,
    light: Table,
}

pub struct Effects {
    work: Work,
    planes: Planes,
    /// `planes` show what's behind the glass, or did a moment ago.
    ready: bool,
    /// How far along the next picture for them is: rows, then blurs.
    captured: i32,
    /// Things behind the frost changed after it was captured.
    outdated: bool,
    /// `work` holds the light of this rim, at this alpha.
    lit: Option<(Rim, u8)>,
    /// All of that light. Every other direction may still be a frame behind.
    whole: bool,
    /// Which half of the rim's directions was last.
    odd: bool,
}

/// Whether swapping one for the other goes unnoticed behind frosted glass. A
/// thin arc that moves, like the volume's, does.
fn alike(a: &Cmd, b: &Cmd) -> bool {
    a == b || matches!((a.shape, b.shape), (Shape::Arc { .. }, Shape::Arc { .. }))
}

impl Effects {
    pub const fn new() -> Effects {
        Effects {
            work: Work { map: [[0; _]; _] },
            planes: Planes::new(),
            ready: false,
            captured: 0,
            outdated: false,
            lit: None,
            whole: false,
            odd: false,
        }
    }

    /// Whether it would use another frame, even if nothing changes.
    pub fn unfinished(&self) -> bool {
        self.captured > 0 || self.lit.is_some() && !self.whole
    }

    /// Whether frosted glass can appear without a frame taking too long. With a
    /// rim lit it can't be prepared, so there's no point in waiting.
    pub fn ready(&self) -> bool {
        self.lit.is_some() || self.ready
    }

    /// Prepares the glass in `list`. `behind` draws the commands it's given, and
    /// `px` holds a tile for it to do that in. `redraw` gets what has to be drawn
    /// again besides what differs between the lists.
    pub fn plan(
        &mut self, list: &List, last: &List, px: &mut [u16], behind: impl FnMut(&mut Target, &[Cmd]),
        mut redraw: impl FnMut(Rect),
    ) {
        let rim = list.cmds().iter().find_map(|c| match c.shape {
            Shape::Rim(rim) => Some((rim, c.alpha)),
            _ => None,
        });
        if let Some(glass) = list.glass() {
            let (under, over) = list.cmds().split_at(glass.at);
            let shown = over.first().filter(|c| matches!(c.shape, Shape::Frost { .. })).map(|c| c.bounds);
            let same = last.cmds().get(..glass.at).is_some_and(|l| l.iter().zip(under).all(|(a, b)| alike(a, b)));
            let still = last.cmds().get(glass.at..) == Some(over);
            let free = rim.is_none() && if shown.is_some() { still } else { same || glass.waits };
            if self.frost(under, shown.is_some(), same, free, px, behind)
                && let Some(rect) = shown
            {
                redraw(rect);
            }
        } else {
            // What's behind the next one may change unseen.
            self.ready = false;
            self.captured = 0;
        }
        let Some((light, alpha)) = rim else {
            self.lit = None;
            return;
        };
        let same = self.lit == rim;
        if same && self.whole {
            return;
        }
        // It drifts so slowly that every other direction can wait a frame. To
        // start with, each stands in for its neighbor.
        let copies = if self.lit.is_some() { 1 } else { 2 };
        self.odd = !self.odd && self.lit.is_some();
        // The other way round, too.
        self.captured = 0;
        // SAFETY: both are plain numbers.
        rim::light(unsafe { &mut self.work.light }, &light, alpha as i32, self.odd as usize, copies);
        self.lit = rim;
        self.whole = same;
        if same {
            rim::pieces(redraw);
        }
    }

    /// Blurs everything `under` the glass, and says whether glass that's on
    /// screen looks different now. `same` is whether what's behind it looks like
    /// last frame, `free` whether there's time to spare.
    fn frost(
        &mut self, under: &[Cmd], shown: bool, same: bool, free: bool, px: &mut [u16],
        mut behind: impl FnMut(&mut Target, &[Cmd]),
    ) -> bool {
        const ROWS: i32 = (TILE_PX / W as usize) as i32;
        self.outdated |= !same;
        let now = shown && !self.ready;
        // What it has will do until things stand still.
        if !now && (self.ready && !(self.outdated && same) || !free || self.lit.is_some()) {
            return false;
        }
        if self.captured == 0 {
            self.outdated = false;
        }
        // It works where the rim's light is.
        self.lit = None;
        // SAFETY: both are plain numbers.
        let map = unsafe { &mut self.work.map };

        // All of it takes longer than a frame, so it's done a part at a time:
        // smaller parts when other things need the time too.
        if self.captured < H {
            let part = if now { H } else if same { 5 * ROWS } else { 2 * ROWS };
            let to = (self.captured + part).min(H);
            for y0 in (self.captured..to).step_by(ROWS as usize) {
                let rect = Rect { x0: 0, y0, x1: W, y1: (y0 + ROWS).min(H) };
                let mut t = Target::new(px, rect);
                behind(&mut t, under);
                for y in (y0..rect.y1).step_by(4) {
                    frost::shrink(&t.px[((y - y0) * W) as usize..], &mut map[y as usize / 4]);
                }
            }
            self.captured = to;
            if !now {
                return false;
            }
        }
        if self.captured < H + BLURS {
            let passes = if now || same { H + BLURS - self.captured } else { 1 };
            for _ in 0..passes {
                frost::blur(map);
            }
            self.captured += passes;
            if !now {
                return false;
            }
        }
        self.captured = 0;
        self.ready = true;
        self.planes.finish(map);
        shown
    }

    pub fn draw_frost(&self, t: &mut Target, area: Rect, rect: Rect, radius: i32) {
        self.planes.draw(t, area, rect, radius);
    }

    pub fn draw_rim(&self, t: &mut Target) {
        // SAFETY: both are plain numbers.
        rim::draw(unsafe { &self.work.light }, t);
    }
}
