//! Turns two display lists into the smallest set of tiles worth sending.

use crate::effects::{Effects, RIM_INNER};
use crate::list::{Arc, Cmd, List, Shape, arc_bounds, bar_bounds};
use crate::raster::{self, Target};
use crate::swarm::Dots;
use crate::{H, Rect, W, kernels, trig};

/// Pixels per tile. Two of these buffers take turns: one is drawn while the
/// other is on the wire.
pub const TILE_PX: usize = 360 * 36;
const MAX_RECTS: usize = 64;
pub const MAX_TILES: usize = 96;
/// Opening another window on the panel costs about as much as this many
/// pixels, so boxes this close together are sent as one.
const WINDOW_PX: i32 = 1500;

pub struct Engine {
    lists: [List; 2],
    now: usize,
    rects: [Rect; MAX_RECTS],
    /// Pixels in each box that really need redrawing; the rest came along
    /// when boxes were merged.
    needed: [i32; MAX_RECTS],
    rect_count: usize,
    tiles: [Rect; MAX_TILES],
    tile_count: usize,
    effects: Effects,
    dots: Dots,
    /// The panel holds nothing we know about, so send everything.
    stale: bool,
}

impl Engine {
    pub const fn new() -> Engine {
        Engine {
            lists: [List::new(), List::new()],
            now: 0,
            rects: [Rect::EMPTY; MAX_RECTS],
            needed: [0; MAX_RECTS],
            rect_count: 0,
            tiles: [Rect::EMPTY; MAX_TILES],
            tile_count: 0,
            effects: Effects::new(),
            dots: Dots::new(),
            stale: true,
        }
    }

    /// Starts a frame: the empty list to describe it in.
    pub fn begin(&mut self) -> &mut List {
        self.now ^= 1;
        self.lists[self.now].clear();
        &mut self.lists[self.now]
    }

    /// Works out what to redraw. `scratch` holds a tile and is clobbered.
    pub fn plan(&mut self, scratch: &mut [u16]) -> &[Rect] {
        self.rect_count = 0;
        self.tile_count = 0;
        if self.stale {
            self.add(Rect::SCREEN);
            self.stale = false;
        } else {
            self.diff();
        }
        let (list, last) = (&self.lists[self.now], &self.lists[self.now ^ 1]);
        for c in list.cmds() {
            if let Shape::Swarm(s) = &c.shape {
                self.dots.place(s);
            }
        }
        let mut frosted = false;
        let rim = list.cmds().iter().any(|c| matches!(c.shape, Shape::Rim(_)));
        for (i, cmd) in list.cmds().iter().enumerate() {
            // New glass, or new things behind it: all of it changes.
            let redrawn = match cmd.shape {
                Shape::Frost { light, radius, .. } => {
                    frosted = true;
                    let behind = &list.cmds()[..i];
                    let same = last.cmds().get(..i).is_some_and(|l| l.iter().zip(behind).all(|(a, b)| alike(a, b)));
                    let visible = !cmd.bounds.is_empty();
                    let still = last.cmds().get(i..) == Some(&list.cmds()[i..]);
                    // Out of sight, a radius means something waits for it.
                    let free = !rim && if visible { still } else { same || radius > 0 };
                    self.effects.prepare_frost(list, i, light, visible, same, free, &self.dots, scratch)
                }
                _ => false,
            };
            if redrawn {
                push(&mut self.rects, &mut self.rect_count, cmd.bounds);
            }
        }
        if !frosted {
            self.effects.no_frost();
        }
        // After the frost, which uses the same memory to work in.
        let mut lit = false;
        for c in list.cmds() {
            if let Shape::Rim(rim) = c.shape {
                lit = true;
                self.effects.prepare_rim(&rim, c.alpha as i32);
            }
        }
        if !lit {
            self.effects.no_rim();
        }
        self.merge();
        self.cut();
        // The knob's panel refreshes from the bottom up, and it can only stay out
        // of the way of that if the tiles come in the same order.
        self.tiles[..self.tile_count].sort_unstable_by_key(|t| -t.y1);
        &self.tiles[..self.tile_count]
    }

    /// Draws tile `i` into `px`, in the panel's byte order.
    pub fn render(&mut self, i: usize, px: &mut [u16]) -> Rect {
        let rect = self.tiles[i];
        let mut target = Target { px, stride: rect.w() as usize, rect };
        let list = &self.lists[self.now];
        raster::draw(&mut target, list, list.cmds(), &self.dots, Some(&self.effects));
        kernels::swap_bytes(&mut px[..rect.area() as usize]);
        rect
    }

    /// Whether it would use another frame, even if nothing changes.
    pub fn unfinished(&self) -> bool {
        self.effects.unfinished()
    }

    /// Whether frosted glass can appear without a frame taking too long. If
    /// not, put some at `H` and look again. A rim needs its memory, so with one
    /// lit it can't be prepared, and there's no point in waiting.
    pub fn glass_ready(&self) -> bool {
        let rim = self.lists[self.now].cmds().iter().any(|c| matches!(c.shape, Shape::Rim(_)));
        rim || self.effects.ready()
    }

    /// Forgets what the panel shows, so the next frame is sent whole.
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    fn add(&mut self, r: Rect) {
        push(&mut self.rects, &mut self.rect_count, r);
    }

    /// Walks both lists side by side. Where they disagree it looks a little
    /// ahead in each, so one thing appearing doesn't repaint all after it.
    fn diff(&mut self) {
        const REACH: usize = 12;
        let (mut i, mut j) = (0, 0);
        loop {
            let old = &self.lists[self.now ^ 1].cmds()[i..];
            let new = &self.lists[self.now].cmds()[j..];
            if old.is_empty() && new.is_empty() {
                return;
            }
            if let ([a, ..], [b, ..]) = (old, new) {
                if a == b {
                    i += 1;
                    j += 1;
                    continue;
                }
                let gone = old.iter().take(REACH).position(|o| o == b);
                let came = new.iter().take(REACH).position(|n| n == a);
                let (skip_old, skip_new) = match (gone, came) {
                    (Some(g), Some(c)) if g <= c => (g, 0),
                    (Some(g), None) => (g, 0),
                    (_, Some(c)) => (0, c),
                    (None, None) => (1, 1),
                };
                if (skip_old, skip_new) == (1, 1) {
                    let (a, b) = (*a, *b);
                    self.changed(&a, &b);
                } else {
                    for k in 0..skip_old {
                        let c = self.lists[self.now ^ 1].cmds()[i + k];
                        self.add_cmd(&c);
                    }
                    for k in 0..skip_new {
                        let c = self.lists[self.now].cmds()[j + k];
                        self.add_cmd(&c);
                    }
                }
                i += skip_old;
                j += skip_new;
                continue;
            }
            let rest = if old.is_empty() {
                j += 1;
                new[0]
            } else {
                i += 1;
                old[0]
            };
            self.add_cmd(&rest);
        }
    }

    fn changed(&mut self, a: &Cmd, b: &Cmd) {
        if let (Shape::Arc { arc: x, .. }, Shape::Arc { arc: y, .. }) = (a.shape, b.shape)
            && (x.outer, x.inner, x.start, x.aside, a.color, a.alpha) == (y.outer, y.inner, y.start, y.aside, b.color, b.alpha)
        {
            // Only the end moved.
            let (from, to) = (x.sweep.min(y.sweep), x.sweep.max(y.sweep));
            return self.add_arc(&Arc { start: y.start.wrapping_add(from as u16), sweep: to - from, ..y });
        }
        self.add_cmd(a);
        // A rim's box is the same wherever its light is.
        if !matches!((a.shape, b.shape), (Shape::Rim(_), Shape::Rim(_))) {
            self.add_cmd(b);
        }
    }

    fn add_cmd(&mut self, c: &Cmd) {
        match c.shape {
            Shape::Rim(_) => self.add_ring(RIM_INNER),
            Shape::Arc { arc, .. } => self.add_arc(&arc),
            Shape::Bar { from, to, width, .. } => self.add_bar(from, to, width),
            _ => self.add(c.bounds),
        }
    }

    fn add_arc(&mut self, arc: &Arc) {
        // In pieces, so the empty middle isn't sent.
        const PIECE: u32 = 5461;
        let mut done = 0;
        while done < arc.sweep {
            let sweep = PIECE.min(arc.sweep - done);
            self.add(arc_bounds(arc, arc.start.wrapping_add(done as u16), sweep));
            done += sweep;
        }
    }

    /// In pieces too: the box around a slanted line is mostly not the line.
    fn add_bar(&mut self, from: (i32, i32), to: (i32, i32), width: i32) {
        const PIECE: i32 = 36 * 16;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let n = dx.abs().max(dy.abs()) / PIECE + 1;
        let at = |i: i32| (from.0 + dx * i / n, from.1 + dy * i / n);
        for i in 0..n {
            self.add(bar_bounds(at(i), at(i + 1), width));
        }
    }

    /// The band between the bezel and `inner`, cut into boxes.
    fn add_ring(&mut self, inner: i32) {
        const ROWS: i32 = 24;
        let mut y = 0;
        while y < H {
            let far = (y - H / 2).abs().max((y + ROWS - H / 2).abs());
            let hole = trig::isqrt((inner * inner - far * far).max(0) as u32) as i32 & !7;
            if hole < 24 {
                self.add(Rect { x0: 0, y0: y, x1: W, y1: y + ROWS });
            } else {
                self.add(Rect { x0: 0, y0: y, x1: W / 2 - hole, y1: y + ROWS });
                self.add(Rect { x0: W / 2 + hole, y0: y, x1: W, y1: y + ROWS });
            }
            y += ROWS;
        }
    }

    fn merge(&mut self) {
        for (n, r) in self.needed.iter_mut().zip(&self.rects[..self.rect_count]) {
            *n = r.area();
        }
        let mut i = 0;
        while i < self.rect_count {
            let mut j = i + 1;
            while j < self.rect_count {
                let (a, b) = (self.rects[i], self.rects[j]);
                let both = a.union(b);
                let needed = self.needed[i] + self.needed[j];
                if both.area() <= needed + WINDOW_PX {
                    self.rects[i] = both;
                    self.needed[i] = needed.min(both.area());
                    self.rect_count -= 1;
                    self.rects[j] = self.rects[self.rect_count];
                    self.needed[j] = self.needed[self.rect_count];
                    j = i + 1;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }

    /// Cuts the boxes into tiles, trimmed to the round glass.
    fn cut(&mut self) {
        for i in 0..self.rect_count {
            let r = self.rects[i];
            let mut y = r.y0;
            while y < r.y1 && self.tile_count < MAX_TILES {
                let mut tile = trim(Rect { y0: y, y1: y + 1, ..r });
                let mut end = y + 1;
                while end < r.y1 {
                    let taller = trim(Rect { y0: y, y1: end + 1, ..r });
                    if taller.area() > TILE_PX as i32 || end - y >= 48 {
                        break;
                    }
                    tile = taller;
                    end += 1;
                }
                if !tile.is_empty() {
                    self.tiles[self.tile_count] = tile;
                    self.tile_count += 1;
                }
                y = end;
            }
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

/// A box that's all inside a squircle, whose corners are this far from square.
pub(crate) fn inside(cx: i32, cy: i32, size: i32) -> Rect {
    let r = size * 27 / 64;
    Rect { x0: ((cx - r) >> 4) + 1, y0: ((cy - r) >> 4) + 1, x1: (cx + r) >> 4, y1: (cy + r) >> 4 }
}

/// Whether swapping one for the other goes unnoticed behind frosted glass. A
/// thin ring creeping along, like a song's progress, does.
fn alike(a: &Cmd, b: &Cmd) -> bool {
    a == b || matches!((a.shape, b.shape), (Shape::Arc { .. }, Shape::Arc { .. }))
}

fn push(rects: &mut [Rect; MAX_RECTS], count: &mut usize, r: Rect) {
    let r = r.intersect(Rect::SCREEN);
    if r.is_empty() {
        return;
    }
    if *count == MAX_RECTS {
        rects[0] = rects[0].union(r);
        return;
    }
    rects[*count] = r;
    *count += 1;
}

/// Half the width of the visible glass at each distance from the middle row.
static CHORD: [u8; 181] = {
    let mut t = [0u8; 181];
    let mut dy = 0;
    while dy <= 180 {
        let mut x = 0i32;
        while (x + 1) * (x + 1) + dy * dy <= 180 * 180 {
            x += 1;
        }
        t[dy as usize] = x as u8;
        dy += 1;
    }
    t
};

/// Narrows a box to what shows through round glass, then widens it to whole
/// 8-pixel vectors.
fn trim(r: Rect) -> Rect {
    let (mid_x, mid_y) = (W / 2, H / 2);
    let nearest = if r.y0 <= mid_y && r.y1 > mid_y {
        0
    } else if r.y1 <= mid_y {
        mid_y - r.y1
    } else {
        r.y0 - mid_y
    };
    let half = CHORD[nearest as usize] as i32 + 1;
    let (x0, x1) = (r.x0.max(mid_x - half), r.x1.min(mid_x + half));
    if x0 >= x1 {
        return Rect::EMPTY;
    }
    Rect { x0: x0 & !7, x1: (x1 + 7) & !7, ..r }
}
