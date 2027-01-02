//! Soft light around one point, with a fine grain. The grain is also what keeps
//! RGB565 from showing it in steps.

use crate::kernels::Line;
use crate::list::Cut;
use crate::shape::squircle;
use crate::tile::Target;
use crate::trig::{self, root};
use crate::{Rect, W};

/// How many colors it goes through, evenly apart.
pub const COLORS: usize = 33;

/// Which way the colors go.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// From the middle outward.
    Out,
    /// From another circle inside of it. Where that is and how large, all in
    /// 1/256 of `r`, the place from the middle.
    Between { x: i16, y: i16, r: i16 },
    /// From the top down to this color, and on to the last one where a hand
    /// points, with a tail behind it.
    Hand { turn: u16, down: u8 },
}

/// Around `x` and `y`, in px. The last color is `r` away, and everywhere past
/// that. All are `0xRRGGBB`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glow {
    pub x: i32,
    pub y: i32,
    pub r: i32,
    pub way: Way,
    pub colors: [u32; COLORS],
}

impl Glow {
    pub const NONE: Glow = Glow { x: 0, y: 0, r: 1, way: Way::Out, colors: [0; COLORS] };

    /// One color and no light at all.
    pub const fn plain(color: u32) -> Glow {
        Glow { colors: [color; COLORS], ..Glow::NONE }
    }

    pub(crate) fn hash(&self) -> u32 {
        let way = match self.way {
            Way::Out => [0, 0],
            Way::Between { x, y, r } => [1 | (x as u16 as u32) << 16, (y as u16 as u32) << 16 | r as u16 as u32],
            Way::Hand { turn, down } => [2 | (down as u32) << 16, turn as u32],
        };
        crate::list::hash(self.colors.iter().copied().chain(way).chain([self.x, self.y, self.r].map(|v| v as u32)))
    }

    /// If that's all it is.
    pub fn is_plain(&self) -> Option<u32> {
        self.colors.iter().all(|c| *c == self.colors[0]).then_some(self.colors[0])
    }

    /// `color` in the middle, `strong` of 1, over one that's everywhere. It fades
    /// without a visible start or end.
    pub fn halo(x: i32, y: i32, r: i32, ground: u32, color: u32, strong: f32) -> Glow {
        let colors = core::array::from_fn(|i| {
            let t = i as f32 / (COLORS - 1) as f32;
            blend(ground, color, strong * (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t))
        });
        Glow { x, y, r, colors, ..Glow::NONE }
    }

    /// Part of the way to another one.
    pub fn toward(&self, to: &Glow, t: f32) -> Glow {
        // One without light takes the place of the other.
        let (a, b) = match (self.is_plain(), to.is_plain()) {
            (Some(_), _) => (to, to),
            (_, Some(_)) => (self, self),
            _ => (self, to),
        };
        let part = |a: i32, b: i32| a + ((b - a) as f32 * t) as i32;
        let colors = core::array::from_fn(|i| blend(self.colors[i], to.colors[i], t));
        Glow { x: part(a.x, b.x), y: part(a.y, b.y), r: part(a.r, b.r), way: b.way, colors }
    }
}

/// `t` of 1 on the way from one `0xRRGGBB` to another.
pub fn blend(from: u32, to: u32, t: f32) -> u32 {
    let t = (t.clamp(0.0, 1.0) * 256.0) as i32;
    let part = |shift: u32| {
        let (a, b) = ((from >> shift & 255) as i32, (to >> shift & 255) as i32);
        ((a + ((b - a) * t + 128 >> 8)) as u32) << shift
    };
    part(16) | part(8) | part(0)
}

const LEVELS: usize = 64;
/// Two pixels next to each other have one of these pairs of shades of grain.
/// Between them, every shade comes up as often as any other.
const PAIRS: [[i32; 2]; 8] = [[0, 11], [13, 4], [6, 15], [9, 2], [3, 12], [14, 5], [1, 8], [10, 7]];
/// How far the grain goes either way at most, of 255, in a middling color.
const ROUGH: i32 = 11;

/// The light is worked out at the corners of squares this wide, and changes
/// evenly between them.
const EVERY: i32 = 16;
const SQUARES: usize = W as usize / EVERY as usize + 1;

/// Levels have this many bits after the point.
const FINE: u32 = 8;

/// Grain is random along a row, and every row starts somewhere else in it.
const SPAN: usize = 64;

/// For every two pixels of a square, where in a `Ramp` the pair they have starts.
/// Half of that is also added to their level, which blurs each into the next.
#[derive(Clone, Copy)]
#[repr(C, align(16))]
struct Grain([u16; 8]);

#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.glow"))]
static GRAIN: [Grain; SPAN] = {
    let mut grain = [Grain([0; 8]); SPAN];
    let (mut n, mut i) = (0x9e37_79b9u32, 0);
    while i < SPAN * 8 {
        n ^= n << 13;
        n ^= n >> 17;
        n ^= n << 5;
        grain[i / 8].0[i % 8] = (n >> 9 & 7) as u16 * (LEVELS + 1) as u16;
        i += 1;
    }
    grain
};

/// From the left of the screen, as far as it goes.
#[inline(always)]
fn noise(y: i32) -> &'static [Grain] {
    &GRAIN[((y as u32 + 1).wrapping_mul(0x9e37_79b1) >> 16) as usize % (SPAN - SQUARES + 1)..][..SQUARES]
}

/// The same, a number below 8 times 65 for every two pixels.
#[inline(always)]
pub fn grain(y: i32) -> &'static [u16] {
    // SAFETY: they're all numbers, without a gap.
    unsafe { core::slice::from_raw_parts(noise(y).as_ptr().cast(), SQUARES * 8) }
}

/// Every pair at every level, the left pixel low.
pub struct Ramp {
    of: u32,
    px: [[u32; LEVELS + 1]; PAIRS.len()],
}

impl Ramp {
    pub const fn new() -> Ramp {
        Ramp { of: 0, px: [[0; LEVELS + 1]; PAIRS.len()] }
    }

    pub fn place(&mut self, colors: &[u32; COLORS]) {
        let hash = crate::list::hash(colors.iter().copied());
        if self.of == hash {
            return;
        }
        self.of = hash;
        const PART: usize = LEVELS / (COLORS - 1);
        for level in 0..=LEVELS {
            let (i, f) = (level / PART, (level % PART) as i32);
            let (from, to) = (colors[i], colors[(i + 1).min(COLORS - 1)]);
            // Each channel, 4096 for all of it, and how far its grain goes.
            let parts = [(16, 31), (8, 63), (0, 31)].map(|(shift, most)| {
                let (a, b) = ((from >> shift & 255) as i32, (to >> shift & 255) as i32);
                let v = (a * 257 >> 4) + (b - a) * 257 * f / (16 * PART as i32);
                // Half a step of the screen hides the steps. The rest is to be
                // seen, less so near black and white.
                let rough = ROUGH * 16 * v.min(4096 - v) >> 11;
                (v * most + 2048, rough.max(2048 / most) * most / 15)
            });
            let color = |grain: i32| {
                let [r, g, b] = parts.map(|(v, rough)| (v + (grain * 2 - 15) * rough) >> 12);
                (r.clamp(0, 31) << 11 | g.clamp(0, 63) << 5 | b.clamp(0, 31)) as u32
            };
            for (plane, [left, right]) in self.px.iter_mut().zip(PAIRS) {
                plane[level] = color(left) | color(right) << 16;
            }
        }
    }
}

/// A row of squares: the level at each corner, how much that is from the one
/// before in the next row, and how far it is to the next corner.
#[repr(C, align(16))]
struct Levels {
    at: [i16; SQUARES + 1],
    /// There's always one more to read.
    _after: [i16; 8],
    down: [i16; SQUARES + 1],
    on: [i16; SQUARES + 1],
}

const _: () = assert!((SQUARES + 1).is_multiple_of(8));

/// A glow on the screen, its middle and how far it reaches in 1/16 px.
#[derive(Clone, Copy)]
pub struct Light<'a> {
    pub at: (i32, i32),
    pub r: i32,
    /// How much of that 1/16 px is.
    pub each: f32,
    pub way: Way,
    pub ramp: &'a Ramp,
}

const MOST: i32 = (LEVELS as i32) << FINE;

impl Light<'_> {
    /// How far through the colors it is at a place in 1/16 px from the middle.
    #[inline(always)]
    fn level(&self, dx: i32, dy: i32, inv: i32) -> i16 {
        match self.way {
            Way::Out => (root((dx * dx + dy * dy) as u32).min(self.r) * inv >> (16 - FINE)) as i16,
            way => level(way, dx as f32 * self.each, dy as f32 * self.each),
        }
    }
}

/// The same for the others, in parts of how far it reaches.
#[inline(never)]
fn level(way: Way, x: f32, y: f32) -> i16 {
    let share = match way {
        Way::Out => 0.0,
        Way::Between { x: x1, y: y1, r: r1 } => {
            // Circles grow from one to the other. This is the last of them that
            // goes through here.
            let [x1, y1, r1] = [x1, y1, r1].map(|v| v as f32 * (1.0 / 256.0));
            let (x, y) = (x - x1, y - y1);
            let grows = 1.0 - r1;
            let a = grows * grows - x1 * x1 - y1 * y1;
            let b = r1 * grows - x * x1 - y * y1;
            let c = x * x + y * y - r1 * r1;
            const UP: f32 = 4096.0;
            (root(((b * b + a * c).max(0.0) * UP * UP) as u32) as f32 / UP - b) / a
        }
        Way::Hand { turn, down } => {
            let down = (y + 1.0) * 0.5 * down as f32 * (1.0 / 256.0);
            let past = trig::turn(x, y).wrapping_sub(turn) as i16 as f32 * (1.0 / 65536.0);
            let near = if past > 0.0 { 1.0 - past * (1.0 / 0.07) } else { 1.0 + past * (1.0 / 0.22) }.max(0.0);
            down + (1.0 - down) * near
        }
    };
    (share.clamp(0.0, 1.0) * MOST as f32) as i16
}

/// Rows of it, from the top down without leaving one out.
pub struct Rows<'a> {
    light: Light<'a>,
    inv: i32,
    squares: core::ops::Range<usize>,
    levels: Levels,
    below: [i16; SQUARES + 1],
    /// Where the next squares start.
    next: i32,
}

impl<'a> Rows<'a> {
    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    pub fn new(light: Light<'a>, area: Rect) -> Rows<'a> {
        let mut rows = Rows {
            light,
            inv: ((LEVELS as i32) << 16) / light.r.max(256),
            // Counted from the screen's own corner, wherever the tile starts.
            squares: area.x0 as usize / EVERY as usize..(area.x1 as usize).div_ceil(EVERY as usize),
            levels: Levels { at: [0; SQUARES + 1], _after: [0; 8], down: [0; SQUARES + 1], on: [0; SQUARES + 1] },
            below: [0; SQUARES + 1],
            next: area.y0 & -EVERY,
        };
        for i in rows.squares.clone().chain([rows.squares.end]) {
            rows.below[i] = rows.corner(i);
        }
        rows.squares(area.y0);
        rows
    }

    /// How far through the colors corner `i` is, at `next`.
    #[inline(always)]
    fn corner(&self, i: usize) -> i16 {
        self.light.level(i as i32 * EVERY * 16 - self.light.at.0, self.next * 16 - self.light.at.1, self.inv)
    }

    /// Goes on to the next squares, and starts with row `y` of them.
    fn squares(&mut self, y: i32) {
        let down = (y - self.next) as i16;
        self.next += EVERY;
        for i in self.squares.start..=self.squares.end {
            let (above, below) = (self.below[i], self.corner(i));
            self.below[i] = below;
            self.levels.down[i] = (below - above) / EVERY as i16;
            self.levels.at[i] = above + self.levels.down[i] * down;
        }
    }

    /// Row `y`, in whole squares.
    ///
    /// # Safety
    /// There has to be room for them at `out`, which starts on a whole vector.
    #[inline(always)]
    unsafe fn put(&mut self, y: i32, out: *mut u16) {
        if y >= self.next {
            self.squares(y);
        }
        unsafe { row(out, &mut self.levels, self.squares.clone(), noise(y), self.light.ramp) };
    }

    /// Row `y` of the screen, as far as it was asked for.
    #[inline(always)]
    pub fn line(&mut self, y: i32, line: &mut Line) {
        // SAFETY: a line has room for more than the screen.
        unsafe { self.put(y, line.0.as_mut_ptr().add(self.squares.start * EVERY as usize)) };
    }
}

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(t: &mut Target, area: Rect, light: Light, cut: Option<Cut>, a: u32) {
    let mut rows = Rows::new(light, area);
    let mut line = Line::new();
    let whole = (area.x0 | area.x1) & (EVERY - 1) == 0 && cut.is_none() && a == 32;
    for y in area.y0..area.y1 {
        let out = t.row(y, area.x0, area.x1);
        if whole && out.as_ptr().addr() & 15 == 0 {
            // SAFETY: it's as wide as the squares.
            unsafe { rows.put(y, out.as_mut_ptr()) };
            continue;
        }
        rows.line(y, &mut line);
        squircle::lay(t, area, y, &line, cut, a);
    }
}

/// What the loop multiplies with: how far each two pixels are into their
/// square, a half and a whole, all of 256.
#[repr(C, align(16))]
struct Parts([i16; 8], [u16; 2]);

#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.glow"))]
static PARTS: Parts = Parts([16, 48, 80, 112, 144, 176, 208, 240], [128, 1]);

/// A row of `squares`, and the levels for the next.
///
/// # Safety
/// There has to be room for them at `out`, which starts on a whole vector.
#[inline(always)]
unsafe fn row(out: *mut u16, levels: &mut Levels, squares: core::ops::Range<usize>, noise: &[Grain], ramp: &Ramp) {
    assert!(squares.start <= squares.end && squares.end <= SQUARES && noise.len() == SQUARES);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_glow(out, levels, squares.start * 2, squares.len(), noise.as_ptr().add(squares.start), ramp.px.as_ptr().cast(), &PARTS)
    };
    #[cfg(not(target_arch = "xtensa"))]
    {
        let ramp = ramp.px.as_flattened();
        for i in 0..SQUARES {
            levels.on[i] = levels.at[i + 1] - levels.at[i];
        }
        for (n, i) in squares.enumerate() {
            for (pair, (noise, part)) in noise[i].0.iter().zip(PARTS.0).enumerate() {
                let level = levels.at[i] + (levels.on[i] as i32 * part as i32 >> FINE) as i16 + (noise / 2) as i16;
                let px = ramp[*noise as usize + (level >> FINE) as usize];
                // SAFETY: the caller says so.
                unsafe { out.add(n * EVERY as usize + pair * 2).cast::<u32>().write_unaligned(px) };
            }
        }
        for (at, down) in levels.at.iter_mut().zip(levels.down) {
            *at += down;
        }
    }
}

#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    /// `skip` is in bytes, into what there is of every corner.
    fn knob_glow(out: *mut u16, levels: *mut Levels, skip: usize, squares: usize, noise: *const Grain, ramp: *const u32, parts: *const Parts);
}

#[cfg(target_arch = "xtensa")]
core::arch::global_asm!(
    r#"
    .section .iram1.kernels, "ax"
    .align 4
    .global knob_glow
    .type knob_glow, @function
knob_glow:
    // 48 bytes of levels, 16 to spare, 48 each of how far down and on.
    entry a1, 32
    l32i a8, a1, 32
    ssai 8
    add.n a4, a3, a4
    addi a9, a4, 112
    // How far on every corner is from the next, before the levels move.
    mov.n a10, a3
    addi.n a11, a3, 2
    addi a12, a3, 112
    movi.n a13, 3
    ee.ld.128.usar.ip q1, a11, 16
    loopnez a13, 1f
    ee.vld.128.ip q0, a10, 16
    ee.vld.128.ip q2, a11, 16
    ee.src.q q3, q1, q2
    ee.orq q1, q2, q2
    ee.vsubs.s16 q3, q3, q0
    ee.vst.128.ip q3, a12, 16
1:  ee.vld.128.ip q5, a8, 16
    ee.vldbc.16.ip q6, a8, 2
    ee.vldbc.16 q7, a8
    loopnez a5, 2f
    ee.vldbc.16.ip q0, a4, 2
    ee.vldbc.16.ip q1, a9, 2
    ee.vld.128.ip q4, a6, 16
    ee.vmul.s16 q1, q1, q5
    ee.vmul.u16 q2, q4, q6
    ee.vadds.s16 q0, q0, q1
    ee.vadds.s16 q0, q0, q2
    ee.vmul.u16 q0, q0, q7
    nop.n
    ee.vadds.s16 q4, q4, q0
    ee.ldxq.32 q2, q4, a7, 0, 0
    ee.ldxq.32 q3, q4, a7, 0, 4
    ee.ldxq.32 q2, q4, a7, 1, 1
    ee.ldxq.32 q3, q4, a7, 1, 5
    ee.ldxq.32 q2, q4, a7, 2, 2
    ee.ldxq.32 q3, q4, a7, 2, 6
    ee.ldxq.32 q2, q4, a7, 3, 3
    ee.ldxq.32 q3, q4, a7, 3, 7
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q3, a2, 16
2:  mov.n a10, a3
    addi a11, a3, 64
    loopnez a13, 3f
    ee.vld.128.ip q0, a10, 0
    ee.vld.128.ip q1, a11, 16
    ee.vadds.s16 q0, q0, q1
    ee.vst.128.ip q0, a10, 16
3:  retw.n
    .size knob_glow, . - knob_glow
"#
);
