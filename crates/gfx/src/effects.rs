//! Glass, and what has to be ready before any of it can be drawn.

use crate::engine::TILE_PX;
use crate::frost::{self, BLURS, Map, Planes};
use crate::list::{Cmd, List, Shape};
use crate::tile::Target;
use crate::{H, Rect, W};

#[repr(align(16))]
struct Work(Map);

pub struct Effects {
    work: Work,
    planes: Planes,
    /// `planes` show what's behind the glass, or did a moment ago.
    ready: bool,
    /// How far along the next picture for them is: rows, then blurs.
    captured: i32,
    /// Things behind the frost changed after it was captured.
    outdated: bool,
}

/// Whether swapping one for the other goes unnoticed behind frosted glass. A
/// thin arc that moves does, and so do marks.
fn alike(a: &Cmd, b: &Cmd) -> bool {
    a == b || matches!((a.shape, b.shape), (Shape::Arc { .. }, Shape::Arc { .. }) | (Shape::Ring { .. }, Shape::Ring { .. }) | (Shape::Sand { .. }, Shape::Sand { .. }) | (Shape::Cup { .. }, Shape::Cup { .. }))
}

impl Effects {
    pub const fn new() -> Effects {
        Effects {
            work: Work([[0; _]; _]),
            planes: Planes::new(),
            ready: false,
            captured: 0,
            outdated: false,
        }
    }

    /// Whether it would use another frame, even if nothing changes.
    pub fn unfinished(&self) -> bool {
        self.captured > 0
    }

    /// Whether frosted glass can appear without a frame taking too long.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Prepares the glass in `list`. `behind` draws the commands it's given, and
    /// `px` holds a tile for it to do that in. `redraw` gets what has to be drawn
    /// again besides what differs between the lists.
    pub fn plan(
        &mut self, list: &List, last: &List, px: &mut [u16], behind: impl FnMut(&mut Target, &[Cmd]),
        mut redraw: impl FnMut(Rect),
    ) {
        if let Some(glass) = list.glass() {
            let (under, over) = list.cmds().split_at(glass.at);
            let shown = over.first().filter(|c| matches!(c.shape, Shape::Frost { .. })).map(|c| c.bounds);
            let same = last.cmds().get(..glass.at).is_some_and(|l| l.iter().zip(under).all(|(a, b)| alike(a, b)));
            let still = last.cmds().get(glass.at..) == Some(over);
            let free = if shown.is_some() { still } else { same || glass.waits };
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
        if !now && (self.ready && !(self.outdated && same) || !free) {
            return false;
        }
        if self.captured == 0 {
            self.outdated = false;
        }
        let map = &mut self.work.0;

        // All of it takes longer than a frame, so it's done a part at a time:
        // smaller parts when other things need the time too.
        if self.captured < H {
            let part = if now { H } else if same { H / 2 } else { H / 6 };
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
}
