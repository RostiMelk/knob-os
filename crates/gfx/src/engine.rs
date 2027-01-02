//! Turns two display lists into the smallest set of tiles worth sending.

use crate::effects::Effects;
use crate::list::{Cmd, List, Shape};
use crate::shape::arc::Arc;
use crate::shape::ring;
use crate::tile::Target;
use crate::{H, Rect, W, kernels, raster};

/// Pixels per tile. Two of these buffers take turns: one is drawn while the
/// other is on the wire.
pub const TILE_PX: usize = 360 * 24;
const MAX_RECTS: usize = 64;
pub const MAX_TILES: usize = 96;
/// Opening another window on the panel costs about as much as this many
/// pixels, so boxes this close together are sent as one.
const WINDOW_PX: i32 = 1500;
/// How fast the panel takes them, four bits at a time. It could do 50, but the
/// chip only makes whole fractions of 80.
pub const WIRE_MHZ: u32 = 40;
/// How long it shows a frame: there are 60 a second.
pub const FRAME_US: u32 = 16_667;
/// How far into a refresh a frame for it can still start. One that took a little
/// too long only has the next one start later, and nobody sees it.
pub const LATEST_US: u32 = 3_000;

pub struct Engine {
    lists: [List; 2],
    now: usize,
    rects: [Rect; MAX_RECTS],
    rect_count: usize,
    changed: i32,
    tiles: [Rect; MAX_TILES],
    tile_count: usize,
    effects: Effects,
    ready: raster::Ready,
    /// The panel holds nothing we know about, so send everything.
    stale: bool,
}

impl Engine {
    pub const fn new() -> Engine {
        Engine {
            lists: [List::new(), List::new()],
            now: 0,
            rects: [Rect::EMPTY; MAX_RECTS],
            rect_count: 0,
            changed: 0,
            tiles: [Rect::EMPTY; MAX_TILES],
            tile_count: 0,
            effects: Effects::new(),
            ready: raster::Ready::new(),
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
        self.diff();
        self.changed = self.rects[..self.rect_count].iter().map(|r| r.area()).sum();
        if self.stale {
            self.rect_count = 0;
            self.add(Rect::SCREEN);
            self.stale = false;
        }
        let (list, last) = (&self.lists[self.now], &self.lists[self.now ^ 1]);
        self.ready.place(list);
        let behind = |t: &mut Target, cmds: &[Cmd]| raster::draw(t, list, cmds, &self.ready, None);
        self.effects.plan(list, last, scratch, behind, |r| push(&mut self.rects, &mut self.rect_count, r));
        self.merge();
        self.separate();
        self.cut();
        // The knob's panel refreshes from the bottom up, and it can only stay out
        // of the way of that if the tiles come in the same order.
        self.tiles[..self.tile_count].sort_unstable_by_key(|t| -t.y1);
        &self.tiles[..self.tile_count]
    }

    /// Draws tile `i` into `px`, in the panel's byte order.
    pub fn render(&mut self, i: usize, px: &mut [u16]) -> Rect {
        let rect = self.tiles[i];
        let mut target = Target::new(px, rect);
        let list = &self.lists[self.now];
        raster::draw(&mut target, list, list.cmds(), &self.ready, Some(&self.effects));
        kernels::swap_bytes(&mut px[..rect.area() as usize]);
        rect
    }

    /// About how many pixels differ from the frame before, even if all are sent.
    pub fn moved(&self) -> i32 {
        self.changed
    }

    /// An empty list for something that isn't a frame, which `paint` draws. There's
    /// room for that once a frame is planned.
    pub fn aside(&mut self) -> &mut List {
        let list = &mut self.lists[self.now ^ 1];
        list.clear();
        list
    }

    /// Draws what's in `rect` of it into `px`, row by row. `scratch` is as in `plan`.
    pub fn paint(&mut self, rect: Rect, scratch: &mut [u16], px: &mut [u16]) {
        let list = &self.lists[self.now ^ 1];
        self.ready.place(list);
        raster::draw(&mut Target::new(scratch, rect), list, list.cmds(), &self.ready, None);
        px.copy_from_slice(&scratch[..px.len()]);
        self.ready.place(&self.lists[self.now]);
    }

    /// Whether it would use another frame, even if nothing changes.
    pub fn unfinished(&self) -> bool {
        self.effects.unfinished()
    }

    /// Whether frosted glass can appear without a frame taking too long. If
    /// not, ask for it with `List::prepare_glass` and look again.
    pub fn glass_ready(&self) -> bool {
        self.effects.ready()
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
            let whole = self.rect_count > 0 && self.rects[0] == Rect::SCREEN;
            if whole || old.is_empty() && new.is_empty() {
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
                        self.add_cmd(&c, self.now ^ 1);
                    }
                    for k in 0..skip_new {
                        let c = self.lists[self.now].cmds()[j + k];
                        self.add_cmd(&c, self.now);
                    }
                }
                i += skip_old;
                j += skip_new;
                continue;
            }
            let (rest, of) = if old.is_empty() {
                j += 1;
                (new[0], self.now)
            } else {
                i += 1;
                (old[0], self.now ^ 1)
            };
            self.add_cmd(&rest, of);
        }
    }

    fn changed(&mut self, a: &Cmd, b: &Cmd) {
        if let (Shape::Arc { arc: x, at: from }, Shape::Arc { arc: y, at }) = (a.shape, b.shape)
            && (Arc { sweep: y.sweep, ..x }, from, a.color, a.alpha) == (y, at, b.color, b.alpha)
            && x.sweep != y.sweep
        {
            // Only the end moved.
            let (from, to) = (x.sweep.min(y.sweep), x.sweep.max(y.sweep));
            let end = Arc { start: y.start.wrapping_add(from as u16), sweep: to - from, ..y };
            return end.pieces(at, |r| self.add(r));
        }
        if let (Shape::Ring { slot: x, at: from, zoom: was, .. }, Shape::Ring { slot: y, at, zoom, .. }) = (a.shape, b.shape)
            && (from, was, a.alpha) == (at, zoom, b.alpha)
        {
            let (old, new) = (self.lists[self.now ^ 1].ring_at(x), self.lists[self.now].ring_at(y));
            return ring::differ(Some(old), Some(new), at, zoom, |r| push(&mut self.rects, &mut self.rect_count, r));
        }
        if let (Shape::Sand { cut: None, .. }, Shape::Sand { cut: None, .. }) = (a.shape, b.shape)
            && a.alpha == b.alpha
        {
            let (old, new) = (self.lists[self.now ^ 1].the_sand(), self.lists[self.now].the_sand());
            return old.differ(new, |r| push(&mut self.rects, &mut self.rect_count, r));
        }
        self.add_cmd(a, self.now ^ 1);
        self.add_cmd(b, self.now);
    }

    /// `of` is the list it's in.
    fn add_cmd(&mut self, c: &Cmd, of: usize) {
        match c.shape {
            Shape::Arc { arc, at } => arc.pieces(at, |r| self.add(r)),
            Shape::Bar(bar) => bar.pieces(|r| self.add(r)),
            Shape::Ring { slot, at, zoom, .. } => {
                let all = self.lists[of].ring_at(slot);
                ring::differ(Some(all), None, at, zoom, |r| push(&mut self.rects, &mut self.rect_count, r));
            }
            _ => self.add(c.bounds),
        }
    }

    fn merge(&mut self) {
        // Pixels in each box that really need redrawing; the rest came along when
        // boxes were merged.
        let mut needed = [0; MAX_RECTS];
        for (n, r) in needed.iter_mut().zip(&self.rects[..self.rect_count]) {
            *n = r.area();
        }
        let mut i = 0;
        while i < self.rect_count {
            let mut j = i + 1;
            while j < self.rect_count {
                let (a, b) = (self.rects[i], self.rects[j]);
                let both = a.union(b);
                let both_need = needed[i] + needed[j];
                if both.area() <= both_need + WINDOW_PX {
                    self.rects[i] = both;
                    needed[i] = both_need.min(both.area());
                    self.rect_count -= 1;
                    self.rects[j] = self.rects[self.rect_count];
                    needed[j] = needed[self.rect_count];
                    j = i + 1;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }

    /// What's in two of them would be drawn and sent twice.
    fn separate(&mut self) {
        for r in &mut self.rects[..self.rect_count] {
            *r = Rect { x0: r.x0 & !7, x1: (r.x1 + 7) & !7, ..*r };
        }
        let mut i = 0;
        while i < self.rect_count {
            let mut j = i + 1;
            while j < self.rect_count {
                let (a, b) = (self.rects[i], self.rects[j]);
                let both = a.intersect(b);
                if both.is_empty() {
                    j += 1;
                    continue;
                }
                let (of_a, of_b) = (around(a, both), around(b, both));
                let less = |parts: &[Rect; 4]| parts.iter().filter(|r| !r.is_empty()).count();
                let (at, parts) = if less(&of_a) < less(&of_b) { (i, of_a) } else { (j, of_b) };
                let more = less(&parts).saturating_sub(1);
                // Each box takes a while by itself.
                if both.area() <= more as i32 * WINDOW_PX || self.rect_count + more > MAX_RECTS {
                    j += 1;
                    continue;
                }
                let mut parts = parts.into_iter().filter(|r| !r.is_empty());
                match parts.next() {
                    Some(first) => self.rects[at] = first,
                    None => {
                        self.rect_count -= 1;
                        self.rects[at] = self.rects[self.rect_count];
                    }
                }
                for part in parts {
                    self.rects[self.rect_count] = part;
                    self.rect_count += 1;
                }
                j = if at == i { i + 1 } else { j };
            }
            i += 1;
        }
    }

    fn cut(&mut self) {
        for i in 0..self.rect_count {
            let r = self.rects[i];
            let mut y = r.y0;
            while y < r.y1 {
                if self.tile_count == MAX_TILES {
                    // The rest comes with the next frame.
                    self.stale = true;
                    return;
                }
                // As many rows as fit even if the glass cuts off nothing, and then
                // what more there's room for.
                let rows = (TILE_PX as i32 / ((r.x1 + 7 & !7) - (r.x0 & !7))).min(48);
                let mut end = (y + rows).min(r.y1);
                let mut tile = trim(Rect { y0: y, y1: end, ..r });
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

/// What there is of `r` above, below and beside `hole`, which is in it.
fn around(r: Rect, hole: Rect) -> [Rect; 4] {
    let beside = Rect { y0: hole.y0, y1: hole.y1, ..r };
    [Rect { y1: hole.y0, ..r }, Rect { y0: hole.y1, ..r }, Rect { x1: hole.x0, ..beside }, Rect { x0: hole.x1, ..beside }]
}

fn push(rects: &mut [Rect; MAX_RECTS], count: &mut usize, r: Rect) {
    let r = r.intersect(Rect::SCREEN);
    // All the others are in that one.
    let whole = *count > 0 && rects[0] == Rect::SCREEN;
    if r.is_empty() || whole {
        return;
    }
    if *count == MAX_RECTS {
        rects[0] = rects[0].union(r);
        return;
    }
    if r == Rect::SCREEN {
        *count = 0;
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
