//! Sand that hours are pressed into and that someone raked. All of it is drawn
//! beforehand in 16 shades: this picks which of the three to show where.

use crate::kernels::Line;
use crate::list::Cut;
use crate::shape::bar::Bar;
use crate::shape::squircle;
use crate::tile::Target;
use crate::{H, Rect, W, trig};

/// Smooth, with every hour in it, and raked.
const KINDS: usize = 3;
/// Two pixels to a byte, the left one low.
const ROW: usize = W as usize / 2;
/// A row of each kind, then the next row.
pub const BYTES: usize = ROW * KINDS * H as usize;

/// How deep the hours can be.
pub const DEEP: u8 = 16;
/// How far out the hours are, and half of how wide, in px.
const FAR: i32 = 138;
const HALF: i32 = 32;
/// Nothing is raked within this.
const INNER: i32 = 40;

#[derive(Clone, Copy, PartialEq)]
pub struct Sand {
    pub map: &'static [u8; BYTES],
    /// From what's in the shade to what catches the light.
    pub shades: [u16; 16],
    /// How deep each is, from 12 on.
    pub hours: [u8; 12],
    /// What's raked, clockwise from there. 65536 is all the way round.
    pub from: u16,
    pub sweep: u32,
    /// Over how much of that it gets as deep as it is, from where it starts and
    /// from where it ends.
    pub soft: (u16, u16),
}

/// Every two shades next to each other, the left one low.
pub struct Pairs {
    of: [u16; 16],
    px: [u32; 256],
}

impl Pairs {
    pub const fn new() -> Pairs {
        Pairs { of: [0; 16], px: [0; 256] }
    }

    pub fn place(&mut self, shades: &[u16; 16]) {
        if self.of != *shades {
            self.of = *shades;
            self.px = core::array::from_fn(|i| shades[i & 15] as u32 | (shades[i >> 4] as u32) << 16);
        }
    }
}

/// How far right of the middle each hour is, from 12 on, and how far up it is
/// three later.
const OFF: [i32; 12] = [0, FAR / 2, 120, FAR, 120, FAR / 2, 0, -FAR / 2, -120, -FAR, -120, -FAR / 2];

/// Where hour `i` is, in whole words.
#[inline(always)]
fn piece(i: usize) -> Rect {
    let (x, y) = (W / 2 + OFF[i], H / 2 - OFF[(i + 3) % 12]);
    Rect { x0: (x - HALF) & !7, y0: y - HALF, x1: (x + HALF + 7) & !7, y1: y + HALF }
}

impl Sand {
    pub(crate) fn hash(&self) -> u32 {
        let hours = self.hours.iter().map(|v| *v as u32);
        crate::list::hash(self.shades.iter().map(|v| *v as u32).chain(hours).chain([self.from as u32, self.sweep, (self.soft.0 as u32) << 16 | self.soft.1 as u32]))
    }

    /// As much of `soft` as there's room for.
    fn softness(&self) -> (u32, u32) {
        let (a, b) = (self.soft.0 as u32, self.soft.1 as u32);
        if a + b <= self.sweep {
            return (a, b);
        }
        let a = (self.sweep >> 4) * a / (a + b) << 4;
        (a, self.sweep - a)
    }

    /// What looks different on the screen from one to the other.
    pub(crate) fn differ(&self, to: &Sand, mut each: impl FnMut(Rect)) {
        let much = self.sweep.abs_diff(to.sweep) > 32768;
        if self.shades != to.shades || much && self.sweep.min(to.sweep) > 0 {
            return each(Rect::SCREEN);
        }
        for i in (0..12).filter(|i| self.hours[*i] != to.hours[*i]) {
            each(piece(i));
        }
        match (self.sweep, to.sweep) {
            (0, 0) => {}
            (0, _) => wedge(to.from, to.sweep, &mut each),
            (_, 0) => wedge(self.from, self.sweep, &mut each),
            _ => {
                // Everything between the two, and as far as either is soft.
                let (a, b) = (self.softness(), to.softness());
                let on = to.from.wrapping_sub(self.from) as i16 as i32;
                let (first, last) = (on.min(0), (a.0 as i32).max(on + b.0 as i32));
                wedge(self.from.wrapping_add(first as u16), (last - first) as u32, &mut each);
                let end = self.from.wrapping_add(self.sweep as u16);
                let on = on + to.sweep as i32 - self.sweep as i32;
                let (first, last) = ((-(a.1 as i32)).min(on - b.1 as i32), on.max(0));
                wedge(end.wrapping_add(first as u16), (last - first) as u32, &mut each);
            }
        }
    }
}

/// Boxes around what's raked between two angles, and the blocks that reach out
/// of it.
fn wedge(from: u16, sweep: u32, each: &mut impl FnMut(Rect)) {
    const PART: u32 = 1024;
    if sweep > 16 * PART {
        return each(Rect::SCREEN);
    }
    let mut done = 0;
    while done < sweep {
        let part = PART.min(sweep - done);
        let (dx, dy) = trig::direction(from.wrapping_add((done + part / 2) as u16));
        let at = |r: i32| (W * 8 + (dx * r >> 10), H * 8 + (dy * r >> 10));
        // Blocks at the edge of the screen end past it. As wide as it is there.
        const OUTER: i32 = W / 2 + BLOCK + 4;
        let width = (part as i32 * OUTER * 101 >> 16) + 32;
        let mut wider = |r: Rect| each(Rect { x0: r.x0 - BLOCK, y0: r.y0 - 2, x1: r.x1 + BLOCK, y1: r.y1 + 2 });
        Bar { from: at(INNER), to: at(OUTER), width }.pieces(&mut wider);
        done += part;
    }
}

/// In which pixels of row `y` a place is clockwise from a direction, by less
/// than half a turn.
#[inline(always)]
fn after((dx, dy): (i32, i32), y: i32) -> (i32, i32) {
    let past = dx * (y * 2 + 1 - H);
    match dy {
        0 if past >= 0 => (0, W),
        0 => (0, 0),
        // Counted in half pixels from the middle, and then in whole ones.
        1.. => (0, (past.div_euclid(dy) + W + 1 >> 1).clamp(0, W)),
        _ => ((past.div_euclid(-dy) * -1 + W >> 1).clamp(0, W), W),
    }
}

/// The parts of row `y` that are raked.
#[inline(always)]
fn raked(from: (i32, i32), to: (i32, i32), sweep: u32, y: i32) -> [(i32, i32); 2] {
    let both = |(a0, a1): (i32, i32), (b0, b1): (i32, i32)| (a0.max(b0), a1.min(b1).max(a0.max(b0)));
    let other = |(x, y): (i32, i32)| (-x, -y);
    match sweep {
        0 => [(0, 0); 2],
        1..=32768 => [both(after(from, y), after(other(to), y)), (0, 0)],
        32769..=65535 => {
            let (x0, x1) = both(after(to, y), after(other(from), y));
            if x0 == x1 { [(0, W), (0, 0)] } else { [(0, x0), (x1, W)] }
        }
        _ => [(0, W), (0, 0)],
    }
}

/// `count` pairs of pixels.
///
/// # Safety
/// There have to be as many at `out` and at `row`.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
unsafe fn lay(mut out: *mut u32, mut row: *const u8, mut count: usize, px: &[u32; 256]) {
    // Four at a time once they're one word.
    let first = (row.addr().wrapping_neg() & 3).min(count);
    let words = (count - first) / 4;
    count -= words * 4;
    for i in 0..count {
        if i == first {
            unsafe { (out, row) = lay_words(out, row, words, px) };
        }
        unsafe {
            *out = px[*row as usize];
            (out, row) = (out.add(1), row.add(1));
        }
    }
    if first == count {
        unsafe { lay_words(out, row, words, px) };
    }
}

/// # Safety
/// As `lay`, four times as many, and `row` has to be a multiple of four.
#[inline(always)]
unsafe fn lay_words(mut out: *mut u32, row: *const u8, words: usize, px: &[u32; 256]) -> (*mut u32, *const u8) {
    let mut from = row.cast::<u32>();
    for _ in 0..words {
        unsafe {
            out = four_pairs(out, *from, px);
            from = from.add(1);
        }
    }
    (out, from.cast())
}

/// Eight pixels on the way from some to others, `part` of `DEEP`.
#[inline(always)]
fn mixed(a: u32, b: u32, part: u32) -> u32 {
    const LOW: u32 = 0x0f0f_0f0f;
    let less = DEEP as u32 - part;
    let low = (a & LOW) * less + (b & LOW) * part + 0x0808_0808;
    let high = (a >> 4 & LOW) * less + (b >> 4 & LOW) * part + 0x0808_0808;
    low >> 4 & LOW | high & !LOW
}

/// # Safety
/// There has to be room for them.
#[inline(always)]
unsafe fn four_pairs(out: *mut u32, four: u32, px: &[u32; 256]) -> *mut u32 {
    unsafe {
        *out = px[(four & 255) as usize];
        *out.add(1) = px[(four >> 8 & 255) as usize];
        *out.add(2) = px[(four >> 16 & 255) as usize];
        *out.add(3) = px[(four >> 24) as usize];
        out.add(4)
    }
}

/// A row of one kind between two pixels, in whole bytes.
#[inline(always)]
fn put(line: &mut Line, row: &[u8], from: i32, to: i32, pairs: &Pairs) {
    let from = from as usize / 2;
    let row = &row[from..(to as usize).div_ceil(2)];
    // SAFETY: a line is longer than a row.
    unsafe { lay(line.0.as_mut_ptr().cast::<u32>().add(from), row.as_ptr(), row.len(), &pairs.px) };
}

/// This many pixels at a time come from the same row.
const BLOCK: i32 = 16;

const BLOCKS: usize = (W / BLOCK) as usize + 1;

/// What's in each block of a row. Most of it stays the same for several rows, so
/// it's only worked out again where it may not.
struct Plan<'a> {
    sand: &'a Sand,
    /// The blocks that get drawn.
    first: i32,
    last: i32,
    /// How deep the hour in each is, and a bit for each that's only partly deep.
    /// For the rows up to `until`.
    hours: [u8; BLOCKS],
    partly: u32,
    until: i32,
    /// A bit for each that's raked, all of it or just some. For two rows from
    /// `raked`.
    rough: u32,
    some: u32,
    raked: i32,
    /// How deep the rake is where each starts, in 1/16 of `DEEP`.
    deep: [u16; BLOCKS + 1],
    /// Where it's as deep as it gets: how much, from where and to where.
    solid: (u32, (i32, i32), (i32, i32)),
    /// The same for all of it.
    all: (u32, (i32, i32), (i32, i32)),
    /// How much deeper it is for each bit of a turn, 65536 being all of it.
    each: (u32, u32),
}

impl<'a> Plan<'a> {
    fn new(sand: &'a Sand, x0: i32, x1: i32) -> Plan<'a> {
        let (a, b) = sand.softness();
        let part = |from: u32, sweep: u32| {
            let way = |turn: u32| trig::direction(sand.from.wrapping_add(turn as u16));
            (sweep, way(from), way(from + sweep))
        };
        let each = |soft: u32| (1 << 20) / soft.max(1);
        Plan {
            sand,
            first: x0 / BLOCK,
            last: (x1 + BLOCK - 1) / BLOCK,
            hours: [0; BLOCKS],
            partly: 0,
            until: -1,
            rough: 0,
            some: 0,
            raked: -1,
            deep: [0; BLOCKS + 1],
            solid: part(a, sand.sweep - a - b),
            all: part(0, sand.sweep),
            each: (each(a), each(b)),
        }
    }

    /// For row `y`, which is below the last.
    #[inline(always)]
    fn to(&mut self, y: i32) {
        if y >= self.until {
            self.press(y);
        }
        if self.all.0 > 0 && y & !1 != self.raked {
            self.rake(y & !1);
        }
    }

    #[inline(never)]
    fn press(&mut self, y: i32) {
        (self.hours, self.partly, self.until) = ([0; BLOCKS], 0, H);
        for (i, deep) in self.sand.hours.into_iter().enumerate() {
            let at = piece(i);
            if deep == 0 || y >= at.y1 {
                continue;
            }
            if y < at.y0 {
                self.until = self.until.min(at.y0);
                continue;
            }
            self.until = self.until.min(at.y1);
            for block in at.x0 / BLOCK..(at.x1 + BLOCK - 1) / BLOCK {
                let most = &mut self.hours[block as usize];
                *most = deep.min(DEEP).max(*most);
            }
        }
        for (block, deep) in self.hours.iter().enumerate() {
            self.partly |= ((*deep > 0 && *deep < DEEP) as u32) << block;
        }
    }

    #[inline(never)]
    fn rake(&mut self, y: i32) {
        let blocks = |x0: i32, x1: i32| {
            let (from, to) = (x0 / BLOCK, (x1 + BLOCK - 1) / BLOCK);
            if from < to { ((1u32 << (to - from)) - 1) << from } else { 0 }
        };
        (self.rough, self.some, self.raked) = (0, 0, y);
        for (from, to) in raked(self.solid.1, self.solid.2, self.solid.0, y) {
            self.rough |= blocks(from + BLOCK - 1 & !(BLOCK - 1), to & !(BLOCK - 1));
        }
        for (from, to) in raked(self.all.1, self.all.2, self.all.0, y) {
            self.some |= if from < to { blocks(from, to) } else { 0 };
        }
        self.some &= !self.rough;
        for block in self.first..=self.last {
            if (self.some | self.some << 1) >> block & 1 == 1 {
                self.deep[block as usize] = self.depth(block * BLOCK, y);
            }
        }
    }

    fn depth(&self, x: i32, y: i32) -> u16 {
        let turn = trig::turn((x * 2 - W) as f32 * (1.0 / 256.0), (y * 2 + 2 - H) as f32 * (1.0 / 256.0));
        let past = turn.wrapping_sub(self.sand.from) as u32;
        if past >= self.all.0 {
            return 0;
        }
        let of = |far: u32, each: u32| far.min(1 << 15) * each.min(1 << 16) >> 12;
        of(past, self.each.0).min(of(self.all.0 - past, self.each.1)).min(256) as u16
    }

    /// Which of the three all of a block shows, besides what's only partly deep.
    #[inline(always)]
    fn kind(&self, block: i32) -> usize {
        if self.rough >> block & 1 == 1 { 2 } else { (self.hours[block as usize] == DEEP) as usize }
    }
}

/// Row `y` between two pixels, the first an even one.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn row(line: &mut Line, plan: &mut Plan, pairs: &Pairs, y: i32, x0: i32, x1: i32) {
    plan.to(y);
    let all = &plan.sand.map[y as usize * ROW * KINDS..][..ROW * KINDS];
    let kind = |i: usize| &all[i * ROW..][..ROW];
    let (mut from, mut which) = (x0, plan.kind(plan.first));
    for block in plan.first + 1..plan.last {
        let next = plan.kind(block);
        if next != which {
            put(line, kind(which), from, block * BLOCK, pairs);
            (from, which) = (block * BLOCK, next);
        }
    }
    put(line, kind(which), from, x1, pairs);

    let special = (plan.partly & !plan.rough | plan.some) >> plan.first;
    let mut block = plan.first;
    while special >> (block - plan.first) != 0 && block < plan.last {
        if special >> (block - plan.first) & 1 == 1 {
            // SAFETY: rows are whole words, and a line has room for more than all
            // of these.
            unsafe { between(line.0.as_mut_ptr().cast::<u32>(), all.as_ptr().cast(), plan, pairs, block as usize, y as u32) };
        }
        block += 1;
    }
}

/// A block of row `y` that's on the way from one kind to another.
///
/// # Safety
/// `all` has to be a row of each, and `line` as long as one.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
unsafe fn between(line: *mut u32, all: *const u32, plan: &Plan, pairs: &Pairs, block: usize, y: u32) {
    let pressed = plan.hours[block] as u32;
    let raked = plan.some >> block & 1 == 1;
    let (a, b) = (plan.deep[block] as u32, plan.deep[block + 1] as u32);
    for (word, deep) in [(block * 2, a * 3 + b), (block * 2 + 1, a + b * 3)] {
        if word >= ROW / 4 {
            break;
        }
        let of = |i: usize| unsafe { *all.add(i * (ROW / 4) + word) };
        let mut four = match pressed {
            0 => of(0),
            _ if pressed == DEEP as u32 => of(1),
            _ => mixed(of(0), of(1), pressed),
        };
        if raked {
            // The closest sixteenth would show: grains aren't that exact.
            let blur = (word as u32 * 7 + y * 11 + (y * word as u32 >> 2)) & 15;
            let part = (deep >> 2) + blur >> 4;
            if part > 0 {
                four = mixed(four, of(2), part.min(DEEP as u32));
            }
        }
        unsafe { four_pairs(line.add(word * 4), four, &pairs.px) };
    }
}

/// All of the screen or, if it's smaller, what's in `cut`.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, sand: &Sand, pairs: &Pairs, cut: Option<Cut>, a: u32) {
    let mut line = Line::new();
    let Some(cut) = cut else {
        let mut plan = Plan::new(sand, area.x0 & !1, area.x1);
        for y in area.y0..area.y1 {
            row(&mut line, &mut plan, pairs, y, area.x0 & !1, area.x1);
            squircle::lay(t, area, y, &line, None, a);
        }
        return;
    };
    // The closest grain does: they're all different anyway.
    let step = (W << 20) / cut.size.max(16) & !15;
    const LAST: i32 = (W << 16) - 1;
    let of = |p: i32, middle: i32| (p * 16 + 8 - middle) * (step >> 4) + (W << 15);
    let first = of(area.x0, cut.cx);
    let (left, right) = (first.clamp(0, LAST), of(area.x1 - 1, cut.cx).clamp(0, LAST));
    let (x0, x1) = ((left >> 16) & !1, (right >> 16) + 1);
    let (mut small, mut plan) = (Line::new(), Plan::new(sand, x0, x1));
    for y in area.y0..area.y1 {
        let from = of(y, cut.cy).clamp(0, LAST) >> 16;
        row(&mut line, &mut plan, pairs, from, x0, x1);
        // SAFETY: both are wider than the screen, where all of these are.
        unsafe { thin(small.0.as_mut_ptr().add(area.x0 as usize), &line, area.w() as usize, first, step) };
        squircle::lay(t, area, y, &small, Some(cut), a);
    }
}

/// `count` pixels, each `step` further along a line in 1/65536 px.
///
/// # Safety
/// There has to be room for them at `out`.
#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
unsafe fn thin(mut out: *mut u16, line: &Line, count: usize, mut at: i32, step: i32) {
    for _ in 0..count {
        unsafe {
            *out = *line.0.get_unchecked((at >> 16).clamp(0, W - 1) as usize);
            out = out.add(1);
        }
        at += step;
    }
}
