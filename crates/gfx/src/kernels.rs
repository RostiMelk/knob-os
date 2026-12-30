//! The innermost loops. On the ESP32-S3 the long runs use PIE, the core's
//! 128-bit vector unit; everywhere else, and for the ragged ends, the scalar
//! versions run. Both give the same pixels, which `sim check` verifies by
//! comparing whole frames from the emulated chip with native ones.
//!
//! Alpha is 0..=32, the finest step that survives RGB565's 5-bit channels.

pub const OPAQUE: u32 = 32;

/// Moves green into the high half so all three channels blend in one multiply.
const SPREAD: u32 = 0x07e0_f81f;

#[inline(always)]
pub fn spread(c: u16) -> u32 {
    (c as u32 | (c as u32) << 16) & SPREAD
}

#[inline(always)]
pub fn unspread(c: u32) -> u16 {
    let c = c & SPREAD;
    (c | c >> 16) as u16
}

/// `d + floor((s - d) * a / 32)` in each channel.
#[inline(always)]
pub fn mix(d: u16, s: u16, a: u32) -> u16 {
    mix_spread(d, spread(s), a)
}

#[inline(always)]
pub fn mix_spread(d: u16, s: u32, a: u32) -> u16 {
    unspread((spread(d) * (OPAQUE - a) + s * a) >> 5)
}

/// Splits a run so the middle part's destination is 16-byte aligned and a
/// whole number of 8-pixel vectors.
#[cfg(target_arch = "xtensa")]
#[inline(always)]
fn aligned(dst: *const u16, n: usize) -> (usize, usize) {
    let head = ((dst as usize).wrapping_neg() & 15) / 2;
    if n < head + 16 { (n, 0) } else { (head, (n - head) / 8) }
}

macro_rules! ragged {
    ($dst:ident, $n:ident, |$i:ident| $each:expr, |$at:ident, $blocks:ident| $vector:expr) => {{
        #[cfg(target_arch = "xtensa")]
        {
            let (head, $blocks) = aligned($dst.as_ptr(), $n);
            for $i in 0..head {
                $each
            }
            if $blocks > 0 {
                let $at = head;
                $vector;
                for $i in head + $blocks * 8..$n {
                    $each
                }
            }
        }
        #[cfg(not(target_arch = "xtensa"))]
        for $i in 0..$n {
            $each
        }
    }};
}

#[inline]
pub fn fill(dst: &mut [u16], color: u16) {
    let n = dst.len();
    ragged!(dst, n, |i| dst[i] = color, |at, blocks| unsafe {
        knob_fill(dst.as_mut_ptr().add(at), &color, blocks)
    });
}

/// `src` must not overlap `dst`.
#[inline]
pub fn copy(dst: &mut [u16], src: &[u16]) {
    let n = dst.len();
    let src = &src[..n];
    ragged!(dst, n, |i| dst[i] = src[i], |at, blocks| unsafe {
        knob_copy(dst.as_mut_ptr().add(at), src.as_ptr().add(at), blocks)
    });
}

#[inline]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn blend_color(dst: &mut [u16], color: u16, a: u32) {
    if a >= OPAQUE {
        return fill(dst, color);
    }
    let n = dst.len();
    let s = spread(color) * a;
    ragged!(
        dst, n,
        |i| dst[i] = unspread((spread(dst[i]) * (OPAQUE - a) + s) >> 5),
        |at, blocks| unsafe {
            knob_blend_color(dst.as_mut_ptr().add(at), &color, blocks, &constants(a))
        }
    );
}

#[inline]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn blend_pixels(dst: &mut [u16], src: &[u16], a: u32) {
    if a >= OPAQUE {
        return copy(dst, src);
    }
    let n = dst.len();
    let src = &src[..n];
    ragged!(dst, n, |i| dst[i] = mix(dst[i], src[i], a), |at, blocks| unsafe {
        knob_blend_pixels(dst.as_mut_ptr().add(at), src.as_ptr().add(at), blocks, &constants(a))
    });
}

/// How a character gets its color: what the kernel walks through for every
/// eight pixels, and then `part`, the step rows take, and that of the coverage.
#[repr(C, align(16))]
pub struct Ink {
    #[cfg(target_arch = "xtensa")]
    walk: [[u16; 8]; 11],
    #[cfg(target_arch = "xtensa")]
    steps: [u32; 2],
    color: u32,
    part: u32,
}

impl Ink {
    pub fn new(color: u16, a: u32) -> Ink {
        let part = (a * 64 + 15) / 30;
        #[cfg(target_arch = "xtensa")]
        let (r, g, b) = (color >> 5 & 0x07c0, color & 0x07e0, color & 0x001f);
        Ink {
            #[cfg(target_arch = "xtensa")]
            walk: [
                [0; 8],
                core::array::from_fn(|i| if i & 1 == 0 { 0x0f } else { 0xf0 }),
                core::array::from_fn(|i| if i & 1 == 0 { part as u16 * 16 } else { part as u16 }),
                [8; 8], [2; 8], [b; 8], [g; 8], [1; 8], [r; 8], [1024; 8],
                [0x001f, 0x07e0, 0x07c0, 0, 0, 0, 0, 0],
            ],
            #[cfg(target_arch = "xtensa")]
            steps: [0; 2],
            color: spread(color),
            part,
        }
    }

    /// Alpha where the coverage is `level`, 0..16.
    #[inline(always)]
    pub fn alpha(&self, level: u32) -> u32 {
        ((level * self.part >> 1) + 8) >> 4
    }
}

/// Puts ink on `rows` rows of `w` pixels, the first from `px[at]` on and each
/// `stride` further. How much is in `coverage`, two pixels to a byte with the
/// left one low, from pixel `from` of each `pitch` bytes. `px` has to be aligned
/// to 16 bytes, and there have to be eight bytes after the last of `coverage`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn ink(px: &mut [u16], at: usize, stride: usize, coverage: &[u8], from: usize, pitch: usize, w: usize, rows: usize, ink: &mut Ink) {
    if rows == 0 || w == 0 {
        return;
    }
    assert!(at + (rows - 1) * stride + w <= px.len() && (rows - 1) * pitch + (from + w).div_ceil(2) <= coverage.len());
    #[cfg(target_arch = "xtensa")]
    {
        assert!(px.as_ptr() as usize & 15 == 0);
        ink.steps = [stride as u32 * 2, pitch as u32 * 2];
        unsafe { knob_ink(px.as_mut_ptr().add(at), coverage.as_ptr(), from, w, rows, ink) };
    }
    #[cfg(not(target_arch = "xtensa"))]
    for y in 0..rows {
        for (x, p) in px[at + y * stride..][..w].iter_mut().enumerate() {
            let level = crate::font::level(&coverage[y * pitch..], from + x) as u32;
            *p = mix_spread(*p, ink.color, ink.alpha(level));
        }
    }
}

/// `dst + src` in each channel, stopping at full.
#[inline]
pub fn add_pixels(dst: &mut [u16], src: &[u16]) {
    fn add(d: u16, s: u16) -> u16 {
        let (r, g) = ((d >> 11) + (s >> 11), (d >> 5 & 63) + (s >> 5 & 63));
        r.min(31) << 11 | g.min(63) << 5 | ((d & 31) + (s & 31)).min(31)
    }
    let n = dst.len();
    let src = &src[..n];
    // The vector loop reads whole vectors, so both have to line up.
    #[cfg(target_arch = "xtensa")]
    if (dst.as_ptr() as usize ^ src.as_ptr() as usize) & 15 != 0 {
        return dst.iter_mut().zip(src).for_each(|(d, s)| *d = add(*d, *s));
    }
    ragged!(dst, n, |i| dst[i] = add(dst[i], src[i]), |at, blocks| unsafe {
        knob_add(dst.as_mut_ptr().add(at), src.as_ptr().add(at), blocks, &ADD)
    });
}

/// A row of pixels wide enough for whole 32-pixel blocks, plus a vector the
/// kernels may read past the end.
#[repr(C, align(16))]
pub struct Line(pub [u16; 392]);

impl Line {
    #[inline(always)]
    pub fn new() -> Line {
        Line([0; 392])
    }
}

/// Bytes per row of the small blurred picture: one per 4 pixels, padded.
pub const CELLS: usize = 96;

/// One color channel of the small picture: this row and the next.
#[derive(Clone, Copy)]
pub struct Plane<'a> {
    pub upper: &'a [u8; CELLS],
    pub lower: &'a [u8; CELLS],
}

/// How a channel's 12-bit value lands in RGB565: scaled by `mul / 128` and
/// masked. `dither` is added first, one value per column of four.
#[repr(C)]
struct Pack {
    four: u16,
    mul: u16,
    mask: u16,
    dither: [u16; 4],
}

pub const EXPAND_BELOW: i32 = 246;

/// Blows up red, green and blue planes to one screen row, 32 pixels per
/// block, blending between the four nearest cells. `down` is how many quarter
/// steps the row is below `upper`. Values must stay below `EXPAND_BELOW`, or
/// the dither could carry into the next channel. The planes have to be aligned to 16
/// bytes. `rows` is for working in.
pub fn expand(
    line: &mut Line, rows: &mut Line, planes: [Plane; 3], down: u32, dither: &[u8; 4],
    blocks: core::ops::Range<usize>,
) {
    fill(&mut line.0[blocks.start * 32..blocks.end * 32], 0);
    for (channel, p) in planes.iter().enumerate() {
        assert!((p.upper.as_ptr() as usize | p.lower.as_ptr() as usize) & 15 == 0);
        let (mul, mask, step) = [(2048, 0xf800, 8), (64, 0x07e0, 4), (1, 0x001f, 8)][channel];
        let pack = Pack { four: 512, mul, mask, dither: dither.map(|d| d as u16 * step) };
        #[cfg(target_arch = "xtensa")]
        unsafe {
            let weights = [4 - down as u16, down as u16];
            // Sixteen cells at a time, and one more than the blocks cover.
            let (from, to) = (blocks.start / 2, blocks.end / 2 + 1);
            let at = from * 16;
            knob_rows(rows.0.as_mut_ptr().add(at), p.upper.as_ptr().add(at), p.lower.as_ptr().add(at), to.min(6) - from, &weights);
            knob_expand(line.0.as_mut_ptr().add(blocks.start * 32), rows.0.as_ptr().add(blocks.start * 8), blocks.len(), &pack);
        }
        #[cfg(not(target_arch = "xtensa"))]
        {
            for (i, v) in rows.0[..CELLS].iter_mut().enumerate() {
                *v = p.upper[i] as u16 * (4 - down as u16) + p.lower[i] as u16 * down as u16;
            }
            for x in blocks.start * 32..blocks.end * 32 {
                let (a, b) = (rows.0[x / 4] as i32, rows.0[x / 4 + 1] as i32);
                let v = a * pack.four as i32 / 128 + (b - a) * (x as i32 & 3);
                let v = (v as u32 + pack.dither[x & 3] as u32) * pack.mul as u32 >> 7;
                line.0[x] |= v as u16 & pack.mask;
            }
        }
    }
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_zip4(line.0.as_mut_ptr().add(blocks.start * 32), blocks.len())
    };
}

/// # Safety
/// Every `cell ^ flip` has to be inside `table`.
#[inline]
pub unsafe fn look_up(out: &mut [u16], cells: &[u16], back: bool, table: &[u16], flip: u16) {
    let n = out.len();
    let cells = &cells[..n];
    let each = |out: &mut [u16], from: usize| {
        for i in from..n {
            let cell = cells[if back { n - 1 - i } else { i }];
            out[i] = unsafe { *table.get_unchecked((cell ^ flip) as usize) };
        }
    };
    #[cfg(target_arch = "xtensa")]
    unsafe {
        let first = if back { cells.as_ptr().add(n).wrapping_sub(1) } else { cells.as_ptr() };
        knob_look_up(out.as_mut_ptr(), first, n / 2, table.as_ptr(), flip as u32, if back { -2 } else { 2 });
        each(out, n & !1);
    }
    #[cfg(not(target_arch = "xtensa"))]
    each(out, 0);
}

/// How a row of the sky gets its colors: for each of red, green and blue what's
/// under it, dither and all, then what clouds, their light and the glow add,
/// and how it's packed.
#[repr(C, align(16))]
pub struct Tint([[i16; 16]; 3]);

impl Tint {
    #[inline(always)]
    pub fn new() -> Tint {
        let mut t = Tint([[0; 16]; 3]);
        for (to, pack) in t.0.iter_mut().zip([(0x1f00, 1 << 13), (0x1f80, 1 << 8), (0x1f00, 1 << 2)]) {
            (to[11], to[12]) = pack;
        }
        t
    }

    #[inline(always)]
    pub fn set(&mut self, channel: usize, under: impl Fn(usize) -> i16, clouds: i16, light: i16, glow: i16) {
        let to = &mut self.0[channel];
        for x in 0..4 {
            let v = under(x);
            (to[x], to[x + 4]) = (v, v);
        }
        (to[8], to[9], to[10]) = (clouds, light, glow);
    }
}

/// Starts a row of the sky: no clouds, and the glow. Rows are eight places'
/// thickness, eight's light, eight's glow, and so on. `out` and `glow` have to
/// be aligned to 16 bytes, and there has to be room for a multiple of 16 places.
#[inline]
pub fn sky_glow(out: &mut [i16], glow: &[u8]) {
    let blocks = glow.len().div_ceil(16);
    assert!(out.len() >= blocks * 48 && (out.as_ptr() as usize | glow.as_ptr() as usize) & 15 == 0);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_sky_glow(out.as_mut_ptr(), glow.as_ptr(), blocks)
    };
    #[cfg(not(target_arch = "xtensa"))]
    for (to, glow) in out.as_chunks_mut::<24>().0.iter_mut().zip(glow.as_chunks::<8>().0) {
        to[..16].fill(0);
        to[16..].iter_mut().zip(glow).for_each(|(to, g)| *to = *g as i16);
    }
}

/// Puts a layer of clouds over that, `part` of 256 on the way to the next
/// place, or starts with them if they're the `first`. There have to be 24 more
/// of them than it needs.
#[inline]
pub fn sky_clouds(out: &mut [i16], clouds: &[u8], part: i32, first: bool) {
    let blocks = out.len() / 24;
    assert!(clouds.len() >= blocks * 8 + 24 && out.as_ptr() as usize & 15 == 0);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        let draw = if first { knob_sky_clouds_first } else { knob_sky_clouds };
        draw(out.as_mut_ptr(), clouds.as_ptr(), blocks, &[0xf0, part as u16, 1, 4096, 16, 256])
    };
    #[cfg(not(target_arch = "xtensa"))]
    for (i, to) in out.as_chunks_mut::<24>().0[..blocks].iter_mut().enumerate() {
        for k in 0..8 {
            let at = |up: u32| {
                let of = |i: usize| ((clouds[i] as i32) << up) & 0xf0;
                let (a, b) = (of(i * 8 + k), of(i * 8 + k + 1));
                a + ((b - a) * part >> 8)
            };
            let (thick, light) = (at(0), at(4));
            let left = 256 - thick;
            if first {
                to[k + 16] = 0;
            }
            let mut over = |plane: usize, v: i32| {
                let to = &mut to[k + plane * 8];
                *to = if first { v } else { v + (*to as i32 * left >> 8) } as i16;
            };
            over(0, thick);
            over(1, light);
            over(2, 0);
        }
    }
}

/// Twice as wide, halfway between rows `a` and `b`, and four times as much.
/// They're eight places longer than `out` needs. The glow only if it `shines`.
#[inline]
pub fn sky_widen(out: &mut [i16], a: &[i16], b: &[i16], shines: bool) {
    let blocks = out.len() / 48;
    assert!(a.len() >= (blocks + 1) * 24 && b.len() >= (blocks + 1) * 24);
    assert!((out.as_ptr() as usize | a.as_ptr() as usize | b.as_ptr() as usize) & 15 == 0);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        let draw = if shines { knob_sky_widen_glow } else { knob_sky_widen };
        draw(out.as_mut_ptr(), a.as_ptr(), b.as_ptr(), blocks)
    };
    #[cfg(not(target_arch = "xtensa"))]
    for x in 0..blocks * 16 {
        for plane in 0..2 + shines as usize {
            let of = |i: usize| {
                let i = i / 8 * 24 + plane * 8 + i % 8;
                a[i] + b[i]
            };
            out[x / 8 * 24 + plane * 8 + x % 8] = of(x / 2) + of(x.div_ceil(2));
        }
    }
}

/// Such a wide row in color.
#[inline]
pub fn sky_tint(out: &mut [u16], wide: &[i16], tint: &Tint, shines: bool) {
    let blocks = out.len() / 8;
    assert!(wide.len() >= blocks * 24 && (out.as_ptr() as usize | wide.as_ptr() as usize) & 15 == 0);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        let draw = if shines { knob_sky_tint_glow } else { knob_sky_tint };
        draw(out.as_mut_ptr(), wide.as_ptr(), blocks, tint, &8191)
    };
    #[cfg(not(target_arch = "xtensa"))]
    for (x, to) in out[..blocks * 8].iter_mut().enumerate() {
        *to = (tint.0.iter()).fold(0, |all, k| {
            let part = |plane: usize| wide[x / 8 * 24 + plane * 8 + x % 8] as i32 * k[8 + plane] as i32 >> 10;
            let v = (k[x % 8] as i32 + part(0) + part(1) + if shines { part(2) } else { 0 }).min(8191);
            all | ((v & k[11] as i32) * k[12] as i32 >> 10) as u16
        });
    }
}

/// Reads `row` at `u` and every `step` from there, 16.16, blending between the
/// two pixels on either side.
///
/// # Safety
/// Every place it reads, and the one after, has to be inside `row`.
#[inline]
pub unsafe fn resample(out: &mut [u16], row: *const u16, u: i32, step: i32) {
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_resample(out.as_mut_ptr(), row, u, step, out.len(), SPREAD)
    };
    #[cfg(not(target_arch = "xtensa"))]
    {
        let mut u = u;
        for o in out {
            let at = unsafe { row.add((u >> 16) as usize) };
            *o = unsafe { mix(*at, *at.add(1), u as u32 >> 11 & 31) };
            u += step;
        }
    }
}

/// To the panel's byte order, in place.
#[inline]
pub fn swap_bytes(px: &mut [u16]) {
    let n = px.len();
    ragged!(px, n, |i| px[i] = px[i].swap_bytes(), |at, blocks| {
        unsafe { knob_swap(px.as_mut_ptr().add(at), blocks / 2) };
        if blocks & 1 == 1 {
            for p in &mut px[at + (blocks - 1) * 8..at + blocks * 8] {
                *p = p.swap_bytes();
            }
        }
    });
}

/// What the blend kernels broadcast: channel masks, alpha, and the multiplier
/// that shifts red back up.
#[cfg(target_arch = "xtensa")]
#[inline(always)]
fn constants(a: u32) -> [u16; 5] {
    [0x001f, 0x07e0, 0x07c0, a as u16, 1024]
}

/// One, red's multiplier back up, and the full value of each channel.
#[cfg(target_arch = "xtensa")]
static ADD: [u16; 5] = [1, 1024, 0x001f, 0x07e0, 0x07c0];

#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    fn knob_fill(dst: *mut u16, color: *const u16, blocks: usize);
    fn knob_copy(dst: *mut u16, src: *const u16, blocks: usize);
    fn knob_blend_color(dst: *mut u16, color: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_ink(dst: *mut u16, coverage: *const u8, from: usize, w: usize, rows: usize, ink: *mut Ink);
    fn knob_blend_pixels(dst: *mut u16, src: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_swap(px: *mut u16, pairs: usize);
    fn knob_add(dst: *mut u16, src: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_rows(out: *mut u16, upper: *const u8, lower: *const u8, blocks: usize, weights: *const [u16; 2]);
    fn knob_expand(line: *mut u16, row: *const u16, blocks: usize, pack: *const Pack);
    fn knob_zip4(line: *mut u16, blocks: usize);
    fn knob_resample(out: *mut u16, row: *const u16, u: i32, step: i32, n: usize, spread: u32);
    fn knob_sky_glow(out: *mut i16, glow: *const u8, blocks: usize);
    fn knob_sky_clouds_first(out: *mut i16, clouds: *const u8, blocks: usize, k: *const [u16; 6]);
    fn knob_sky_clouds(out: *mut i16, clouds: *const u8, blocks: usize, k: *const [u16; 6]);
    fn knob_sky_widen(out: *mut i16, a: *const i16, b: *const i16, blocks: usize);
    fn knob_sky_widen_glow(out: *mut i16, a: *const i16, b: *const i16, blocks: usize);
    fn knob_sky_tint(out: *mut u16, wide: *const i16, blocks: usize, tint: *const Tint, most: *const i16);
    fn knob_sky_tint_glow(out: *mut u16, wide: *const i16, blocks: usize, tint: *const Tint, most: *const i16);
    fn knob_look_up(out: *mut u16, cells: *const u16, pairs: usize, table: *const u16, flip: u32, step: isize);
}

// Blending works on each channel where it sits instead of moving it down to
// bit 0: blue as is, green in place (its fraction falls below the mask), red
// shifted right by 5 so the signed arithmetic can't overflow. SAR stays at 5.
#[cfg(target_arch = "xtensa")]
core::arch::global_asm!(
    r#"
    .section .iram1.kernels, "ax"
    .align 4
    .global knob_fill
    .type knob_fill, @function
knob_fill:
    entry a1, 16
    ee.vldbc.16 q0, a3
    loopnez a4, 1f
    ee.vst.128.ip q0, a2, 16
1:  retw.n
    .size knob_fill, . - knob_fill

    .align 4
    .global knob_resample
    .type knob_resample, @function
knob_resample:
    entry a1, 16
    loopnez a6, 1f
    srai a8, a4, 16
    extui a12, a4, 11, 5
    addx2 a8, a8, a3
    l16ui a9, a8, 0
    l16ui a10, a8, 2
    add.n a4, a4, a5
    slli a11, a9, 16
    or a9, a9, a11
    slli a11, a10, 16
    or a10, a10, a11
    and a9, a9, a7
    and a10, a10, a7
    sub a10, a10, a9
    mull a10, a10, a12
    srli a10, a10, 5
    add.n a10, a10, a9
    and a10, a10, a7
    extui a11, a10, 16, 16
    or a10, a10, a11
    s16i a10, a2, 0
    addi.n a2, a2, 2
1:  retw.n
    .size knob_resample, . - knob_resample

    .align 4
    .global knob_copy
    .type knob_copy, @function
knob_copy:
    entry a1, 16
    extui a5, a3, 0, 4
    bnez a5, 2f
    loopnez a4, 1f
    ee.vld.128.ip q0, a3, 16
    ee.vst.128.ip q0, a2, 16
1:  retw.n
2:  ee.ld.128.usar.ip q0, a3, 16
    srli a5, a4, 1
    loopnez a5, 3f
    ee.vld.128.ip q1, a3, 16
    ee.vld.128.ip q2, a3, 16
    ee.src.q q3, q0, q1
    ee.vst.128.ip q3, a2, 16
    ee.src.q q4, q1, q2
    ee.vst.128.ip q4, a2, 16
    ee.orq q0, q2, q2
3:  bbci a4, 0, 4f
    ee.vld.128.ip q1, a3, 16
    ee.src.q q3, q0, q1
    ee.vst.128.ip q3, a2, 16
4:  retw.n
    .size knob_copy, . - knob_copy

    .align 4
    .global knob_blend_color
    .type knob_blend_color, @function
knob_blend_color:
    // The source's channels, spilled to the stack: q0..q7 hold the rest.
    entry a1, 80
    addi a8, a1, 16
    ssai 5
    ee.vldbc.16 q0, a3
    ee.vldbc.16.ip q4, a5, 2
    ee.vldbc.16.ip q5, a5, 2
    ee.vldbc.16.ip q6, a5, 2
    ee.vldbc.16.ip q7, a5, 2
    movi.n a9, 1
    s16i a9, a1, 12
    addi a9, a1, 12
    ee.vldbc.16 q3, a9
    ee.andq q1, q0, q4
    ee.vst.128.ip q1, a8, 16
    ee.andq q1, q0, q5
    ee.vst.128.ip q1, a8, 16
    ee.vmul.u16 q1, q0, q3
    ee.andq q1, q1, q6
    ee.vst.128.ip q1, a8, -32
    ee.vldbc.16 q6, a5
    addi a10, a1, 12
    addi a5, a5, -4
    loopnez a4, 1f
    ee.vld.128.ip q0, a2, 0
    ee.vld.128.ip q3, a8, 16
    ee.andq q1, q0, q4
    ee.vsubs.s16 q3, q3, q1
    ee.vmul.s16 q3, q3, q7
    ee.andq q2, q0, q5
    ee.vadds.s16 q1, q1, q3
    ee.vld.128.ip q3, a8, 16
    ee.vsubs.s16 q3, q3, q2
    ee.vmul.s16 q3, q3, q7
    ee.andq q1, q1, q4
    ee.vadds.s16 q2, q2, q3
    ee.vldbc.16 q3, a10
    ee.andq q2, q2, q5
    ee.vmul.u16 q0, q0, q3
    ee.orq q1, q1, q2
    ee.vldbc.16 q2, a5
    ee.vld.128.ip q3, a8, -32
    ee.andq q0, q0, q2
    ee.vsubs.s16 q3, q3, q0
    ee.vmul.s16 q3, q3, q7
    nop
    ee.vadds.s16 q0, q0, q3
    ee.andq q0, q0, q2
    ee.vmul.u16 q0, q0, q6
    nop
    ee.orq q0, q0, q1
    ee.vst.128.ip q0, a2, 16
1:  retw.n
    .size knob_blend_color, . - knob_blend_color

    .align 4
    .global knob_ink
    .type knob_ink, @function
knob_ink:
    entry a1, 16
    addx2 a3, a3, a4
    movi a8, 160
    add.n a8, a7, a8
    ee.vldbc.16.ip q4, a8, 2
    ee.vldbc.16.ip q5, a8, 2
    ee.vldbc.16 q6, a8
1:  // Whole vectors of pixels, from `a8` before the first. `a3` counts in
    // pixels of coverage: eight to a word.
    extui a8, a2, 1, 3
    sub a9, a2, a8
    sub a9, a9, a8
    sub a10, a3, a8
    extui a12, a10, 0, 3
    slli a12, a12, 2
    srli a11, a10, 3
    slli a11, a11, 2
    l32i a10, a11, 0
    // Nothing before the first one and after the last.
    movi.n a4, -1
    slli a13, a8, 2
    ssl a13
    sll a13, a4
    add.n a15, a8, a5
    neg a14, a15
    extui a14, a14, 0, 3
    slli a14, a14, 2
    ssr a14
    srl a14, a4
    addi.n a15, a15, 7
    srli a15, a15, 3
    addi.n a8, a15, -1
    bnez a8, 2f
    and a13, a13, a14
2:  l32i a4, a11, 4
    addi.n a11, a11, 4
    ssr a12
    src a8, a4, a10
    mov.n a10, a4
    and a8, a8, a13
    movi.n a13, -1
    addi.n a15, a15, -1
    addi.n a4, a15, -1
    moveqz a13, a14, a4
    beqz a8, 3f
    s32i a8, a7, 0
    ssai 5
    ee.vldbc.32.ip q0, a7, 16
    ee.vld.128.ip q7, a7, 16
    ee.orq q2, q0, q0
    ee.vzip.8 q0, q2
    ee.vld.128.ip q1, a9, 0
    ee.orq q2, q0, q0
    ee.vzip.16 q0, q2
    ee.andq q0, q0, q7
    ee.vld.128.ip q7, a7, 16
    ee.vld.128.ip q3, a7, 16
    ee.vmul.u16 q0, q0, q7
    ee.vld.128.ip q7, a7, 16
    ee.vadds.s16 q0, q0, q3
    ee.vmul.u16 q0, q0, q7
    ee.vld.128.ip q7, a7, 16
    ee.andq q2, q1, q4
    ee.vsubs.s16 q7, q7, q2
    ee.vmul.s16 q7, q7, q0
    ee.andq q3, q1, q5
    ee.vadds.s16 q2, q2, q7
    ee.vld.128.ip q7, a7, 16
    ee.andq q2, q2, q4
    ee.vsubs.s16 q7, q7, q3
    ee.vmul.s16 q7, q7, q0
    nop
    ee.vadds.s16 q3, q3, q7
    ee.vld.128.ip q7, a7, 16
    ee.andq q3, q3, q5
    ee.vmul.u16 q1, q1, q7
    ee.vld.128.ip q7, a7, 16
    ee.andq q1, q1, q6
    ee.vsubs.s16 q7, q7, q1
    ee.vmul.s16 q7, q7, q0
    ee.orq q2, q2, q3
    ee.vadds.s16 q1, q1, q7
    ee.vld.128.ip q7, a7, 16
    ee.andq q1, q1, q6
    ee.vmul.u16 q1, q1, q7
    addi a7, a7, -80
    ee.orq q1, q1, q2
    ee.vst.128.ip q1, a9, 0
    addi a7, a7, -80
3:  addi a9, a9, 16
    bnez a15, 2b
    l32i a4, a7, 176
    l32i a8, a7, 180
    add.n a2, a2, a4
    add.n a3, a3, a8
    addi.n a6, a6, -1
    bnez a6, 1b
    retw.n
    .size knob_ink, . - knob_ink

    .align 4
    .global knob_blend_pixels
    .type knob_blend_pixels, @function
knob_blend_pixels:
    entry a1, 32
    ssai 5
    movi.n a9, 1
    s16i a9, a1, 12
    addi a10, a1, 12
    ee.vldbc.16.ip q4, a5, 2
    ee.vldbc.16.ip q5, a5, 2
    mov.n a11, a5
    ee.vldbc.16.ip q6, a5, 2
    ee.vldbc.16.ip q7, a5, 2
    ee.ld.128.usar.ip q0, a3, 16
    s32i a5, a1, 8
    loopnez a4, 1f
    // Unaligned source: join two neighboring vectors.
    ee.vld.128.ip q1, a3, -16
    ee.vld.128.ip q0, a3, 32
    ee.src.q q0, q0, q1
    ee.vld.128.ip q1, a2, 0
    ee.andq q2, q0, q4
    ee.andq q3, q1, q4
    ee.vsubs.s16 q2, q2, q3
    ee.vmul.s16 q2, q2, q7
    ee.andq q6, q0, q5
    ee.vadds.s16 q2, q2, q3
    ee.andq q3, q1, q5
    ee.vsubs.s16 q6, q6, q3
    ee.vmul.s16 q6, q6, q7
    ee.andq q2, q2, q4
    ee.vadds.s16 q6, q6, q3
    ee.vldbc.16 q3, a10
    ee.andq q6, q6, q5
    ee.vmul.u16 q0, q0, q3
    ee.orq q6, q6, q2
    ee.vmul.u16 q1, q1, q3
    ee.vldbc.16 q3, a11
    ee.andq q0, q0, q3
    ee.andq q1, q1, q3
    ee.vsubs.s16 q0, q0, q1
    ee.vmul.s16 q0, q0, q7
    ee.vldbc.16 q2, a5
    ee.vadds.s16 q0, q0, q1
    ee.andq q0, q0, q3
    ee.vmul.u16 q0, q0, q2
    nop
    ee.orq q0, q0, q6
    ee.vst.128.ip q0, a2, 16
1:  retw.n
    .size knob_blend_pixels, . - knob_blend_pixels

    .align 4
    .global knob_swap
    .type knob_swap, @function
knob_swap:
    // Unzip into low and high bytes, then zip back the other way round.
    entry a1, 16
    mov.n a4, a2
    loopnez a3, 1f
    ee.vld.128.ip q0, a2, 16
    ee.vld.128.ip q1, a2, 16
    nop
    ee.vunzip.8 q0, q1
    ee.vzip.8 q1, q0
    ee.vst.128.ip q1, a4, 16
    ee.vst.128.ip q0, a4, 16
1:  retw.n
    .size knob_swap, . - knob_swap

    .align 4
    .global knob_add
    .type knob_add, @function
knob_add:
    entry a1, 16
    ssai 5
    addi a8, a5, 4
    ee.vldbc.16.ip q4, a8, 2
    ee.vldbc.16.ip q5, a8, 2
    ee.vldbc.16 q6, a8
    addi a9, a5, 2
    loopnez a4, 1f
    ee.vld.128.ip q0, a2, 0
    ee.vld.128.ip q1, a3, 16
    ee.vldbc.16 q7, a5
    ee.andq q2, q0, q4
    ee.andq q3, q1, q4
    ee.vadds.s16 q2, q2, q3
    ee.vmul.u16 q3, q0, q7
    ee.vmul.u16 q7, q1, q7
    ee.vmin.s16 q2, q2, q4
    ee.andq q3, q3, q6
    ee.andq q7, q7, q6
    ee.vadds.s16 q3, q3, q7
    ee.vldbc.16 q7, a9
    ee.vmin.s16 q3, q3, q6
    ee.vmul.u16 q3, q3, q7
    ee.andq q0, q0, q5
    ee.andq q1, q1, q5
    ee.vadds.s16 q0, q0, q1
    ee.vmin.s16 q0, q0, q5
    ee.orq q2, q2, q3
    ee.orq q0, q0, q2
    ee.vst.128.ip q0, a2, 16
1:  retw.n
    .size knob_add, . - knob_add

    .align 4
    .global knob_rows
    .type knob_rows, @function
knob_rows:
    // out = upper * weights[0] + lower * weights[1], bytes to halfwords.
    entry a1, 16
    ssai 0
    ee.vldbc.16.ip q6, a6, 2
    ee.vldbc.16 q7, a6
    loopnez a5, 1f
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q2, a4, 16
    ee.zero.q q1
    ee.zero.q q3
    ee.vzip.8 q0, q1
    ee.vzip.8 q2, q3
    ee.vmul.u16 q0, q0, q6
    ee.vmul.u16 q2, q2, q7
    ee.vmul.u16 q1, q1, q6
    ee.vmul.u16 q3, q3, q7
    ee.vadds.s16 q0, q0, q2
    ee.vst.128.ip q0, a2, 16
    ee.vadds.s16 q1, q1, q3
    ee.vst.128.ip q1, a2, 16
1:  retw.n
    .size knob_rows, . - knob_rows

    .align 4
    .global knob_expand
    .type knob_expand, @function
knob_expand:
    // Eight cells become 32 pixels: all the first of four, then all the
    // second, and so on; knob_zip4 puts them in order.
    entry a1, 16
    ssai 7
    addi a7, a5, 2
    ee.vldbc.16.ip q5, a7, 2
    ee.vldbc.16.ip q6, a7, 2
    addi a8, a3, 2
    ee.ld.128.usar.ip q0, a8, 0
    ee.vld.128.ip q0, a3, 16
    loopnez a4, 1f
    ee.vld.128.ip q1, a3, 16
    ee.vldbc.16 q3, a5
    ee.src.q q2, q0, q1
    ee.vmul.u16 q3, q0, q3
    ee.vsubs.s16 q2, q2, q0
    ee.orq q0, q1, q1
    .rept 4
    ee.vldbc.16.ip q7, a7, 2
    ee.vld.128.ip q1, a2, 0
    ee.vadds.s16 q4, q3, q7
    ee.vmul.u16 q4, q4, q5
    ee.vadds.s16 q3, q3, q2
    ee.andq q4, q4, q6
    ee.orq q4, q4, q1
    ee.vst.128.ip q4, a2, 16
    .endr
    addi a7, a7, -8
1:  retw.n
    .size knob_expand, . - knob_expand

    .align 4
    .global knob_zip4
    .type knob_zip4, @function
knob_zip4:
    entry a1, 16
    mov.n a4, a2
    loopnez a3, 1f
    ee.vld.128.ip q0, a2, 16
    ee.vld.128.ip q1, a2, 16
    ee.vld.128.ip q2, a2, 16
    ee.vld.128.ip q3, a2, 16
    nop
    ee.vzip.16 q0, q2
    ee.vzip.16 q1, q3
    nop
    ee.vzip.16 q0, q1
    ee.vzip.16 q2, q3
    ee.vst.128.ip q0, a4, 16
    ee.vst.128.ip q1, a4, 16
    ee.vst.128.ip q2, a4, 16
    ee.vst.128.ip q3, a4, 16
1:  retw.n
    .size knob_zip4, . - knob_zip4

    .align 4
    .global knob_look_up
    .type knob_look_up, @function
knob_look_up:
    // Two at a time, so that no load waits for the one before it.
    entry a1, 16
    loopnez a4, 1f
    l16ui a8, a3, 0
    add.n a3, a3, a7
    l16ui a9, a3, 0
    add.n a3, a3, a7
    xor a8, a8, a6
    xor a9, a9, a6
    addx2 a8, a8, a5
    addx2 a9, a9, a5
    l16ui a8, a8, 0
    l16ui a9, a9, 0
    s16i a8, a2, 0
    s16i a9, a2, 2
    addi.n a2, a2, 4
1:  retw.n
    .size knob_look_up, . - knob_look_up

    // Rows of the sky: thickness, light and glow, a vector of each.
    .align 4
    .global knob_sky_glow
    .type knob_sky_glow, @function
knob_sky_glow:
    entry a1, 16
    ee.zero.q q2
    loopnez a4, 1f
    ee.vld.128.ip q0, a3, 16
    ee.zero.q q1
    ee.vzip.8 q0, q1
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q0, a2, 16
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q1, a2, 16
1:  retw.n
    .size knob_sky_glow, . - knob_sky_glow

    .align 4
    .global knob_sky_clouds_first
    .type knob_sky_clouds_first, @function
knob_sky_clouds_first:
    entry a1, 16
    ssai 8
    ee.vldbc.16.ip q7, a5, 2
    ee.vldbc.16.ip q6, a5, 2
    addi a8, a3, 1
    ee.zero.q q4
    loopnez a4, 1f
    // Eight places in the low bytes, those one further in the high ones.
    ee.ld.128.usar.ip q0, a3, 16
    ee.vld.128.ip q1, a3, -16
    ee.src.q q0, q0, q1
    ee.ld.128.usar.ip q1, a8, 16
    ee.vld.128.ip q2, a8, -16
    ee.src.q q1, q1, q2
    addi a3, a3, 8
    addi a8, a8, 8
    ee.vzip.8 q0, q1
    ee.vldbc.16.ip q5, a5, 2
    ee.andq q1, q0, q7
    ee.vmul.u16 q2, q0, q5
    ee.vldbc.16.ip q5, a5, 2
    ee.andq q2, q2, q7
    ee.vsubs.s16 q2, q2, q1
    ee.vmul.s16 q2, q2, q6
    ee.vmul.u16 q3, q0, q5
    ee.vldbc.16.ip q5, a5, 2
    ee.vadds.s16 q1, q1, q2
    ee.andq q2, q3, q7
    ee.vmul.u16 q3, q0, q5
    ee.vldbc.16.ip q5, a5, 0
    addi a5, a5, -6
    ee.andq q3, q3, q7
    ee.vsubs.s16 q3, q3, q2
    ee.vmul.s16 q3, q3, q6
    nop
    ee.vadds.s16 q2, q2, q3
    ee.vst.128.ip q1, a2, 16
    ee.vst.128.ip q2, a2, 16
    ee.vst.128.ip q4, a2, 16
1:  retw.n
    .size knob_sky_clouds_first, . - knob_sky_clouds_first

    .align 4
    .global knob_sky_clouds
    .type knob_sky_clouds, @function
knob_sky_clouds:
    entry a1, 16
    ssai 8
    ee.vldbc.16.ip q7, a5, 2
    ee.vldbc.16.ip q6, a5, 2
    addi a8, a3, 1
    loopnez a4, 1f
    // Eight places in the low bytes, those one further in the high ones.
    ee.ld.128.usar.ip q0, a3, 16
    ee.vld.128.ip q1, a3, -16
    ee.src.q q0, q0, q1
    ee.ld.128.usar.ip q1, a8, 16
    ee.vld.128.ip q2, a8, -16
    ee.src.q q1, q1, q2
    addi a3, a3, 8
    addi a8, a8, 8
    ee.vzip.8 q0, q1
    ee.vldbc.16.ip q5, a5, 2
    ee.andq q1, q0, q7
    ee.vmul.u16 q2, q0, q5
    ee.vldbc.16.ip q5, a5, 2
    ee.andq q2, q2, q7
    ee.vsubs.s16 q2, q2, q1
    ee.vmul.s16 q2, q2, q6
    ee.vmul.u16 q3, q0, q5
    ee.vldbc.16.ip q5, a5, 2
    ee.vadds.s16 q1, q1, q2
    ee.andq q2, q3, q7
    ee.vmul.u16 q3, q0, q5
    ee.vldbc.16.ip q5, a5, 0
    addi a5, a5, -6
    ee.andq q3, q3, q7
    ee.vsubs.s16 q3, q3, q2
    ee.vmul.s16 q3, q3, q6
    ee.vsubs.s16 q5, q5, q1
    ee.vld.128.ip q0, a2, 0
    ee.vadds.s16 q2, q2, q3
    ee.vmul.s16 q0, q0, q5
    nop
    ee.vadds.s16 q0, q0, q1
    ee.vst.128.ip q0, a2, 16
    ee.vld.128.ip q0, a2, 16
    ee.vld.128.ip q1, a2, 0
    ee.vmul.s16 q0, q0, q5
    ee.vmul.s16 q1, q1, q5
    ee.vadds.s16 q0, q0, q2
    ee.vst.128.ip q1, a2, -16
    ee.vst.128.ip q0, a2, 32
1:  retw.n
    .size knob_sky_clouds, . - knob_sky_clouds

    .align 4
    .global knob_sky_widen
    .type knob_sky_widen, @function
knob_sky_widen:
    entry a1, 16
    // One lane on, for all of it.
    addi a8, a3, 2
    ee.ld.128.usar.ip q0, a8, 0
    .irp to, q5, q6
    ee.vld.128.ip \to, a3, 16
    ee.vld.128.ip q1, a4, 16
    nop
    ee.vadds.s16 \to, \to, q1
    .endr
    addi a3, a3, 16
    addi a4, a4, 16
    loopnez a5, 1f
    .irp to, q5, q6
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q1, a4, 16
    ee.vadds.s16 q2, \to, \to
    ee.vadds.s16 q0, q0, q1
    ee.src.q q1, \to, q0
    ee.vadds.s16 q1, \to, q1
    ee.orq \to, q0, q0
    ee.vzip.16 q2, q1
    ee.vst.128.ip q2, a2, 48
    ee.vst.128.ip q1, a2, -32
    .endr
    addi a3, a3, 16
    addi a4, a4, 16
    addi a2, a2, 64
1:  retw.n
    .size knob_sky_widen, . - knob_sky_widen

    .align 4
    .global knob_sky_widen_glow
    .type knob_sky_widen_glow, @function
knob_sky_widen_glow:
    entry a1, 16
    // One lane on, for all of it.
    addi a8, a3, 2
    ee.ld.128.usar.ip q0, a8, 0
    .irp to, q5, q6, q7
    ee.vld.128.ip \to, a3, 16
    ee.vld.128.ip q1, a4, 16
    nop
    ee.vadds.s16 \to, \to, q1
    .endr
    loopnez a5, 1f
    .irp to, q5, q6, q7
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q1, a4, 16
    ee.vadds.s16 q2, \to, \to
    ee.vadds.s16 q0, q0, q1
    ee.src.q q1, \to, q0
    ee.vadds.s16 q1, \to, q1
    ee.orq \to, q0, q0
    ee.vzip.16 q2, q1
    ee.vst.128.ip q2, a2, 48
    ee.vst.128.ip q1, a2, -32
    .endr
    addi a2, a2, 48
1:  retw.n
    .size knob_sky_widen_glow, . - knob_sky_widen_glow

    .align 4
    .global knob_sky_tint
    .type knob_sky_tint, @function
knob_sky_tint:
    entry a1, 16
    ssai 10
    ee.vldbc.16 q7, a6
    loopnez a4, 1f
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q1, a3, 32
    ee.vld.128.ip q6, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 4
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q6, q6, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q6, q6, q4
    ee.orq q4, q3, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q6, q6, q7
    ee.andq q6, q6, q4
    ee.vmul.u16 q6, q6, q3
    ee.vld.128.ip q5, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 4
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q5, q5, q4
    ee.orq q4, q3, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q5, q5, q7
    ee.andq q5, q5, q4
    ee.vmul.u16 q5, q5, q3
    nop
    ee.orq q6, q6, q5
    ee.vld.128.ip q5, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 4
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q5, q5, q4
    ee.orq q4, q3, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q5, q5, q7
    ee.andq q5, q5, q4
    ee.vmul.u16 q5, q5, q3
    addi a5, a5, -96
    ee.orq q6, q6, q5
    ee.vst.128.ip q6, a2, 16
1:  retw.n
    .size knob_sky_tint, . - knob_sky_tint

    .align 4
    .global knob_sky_tint_glow
    .type knob_sky_tint_glow, @function
knob_sky_tint_glow:
    entry a1, 16
    ssai 10
    ee.vldbc.16 q7, a6
    loopnez a4, 1f
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q1, a3, 16
    ee.vld.128.ip q2, a3, 16
    ee.vld.128.ip q6, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 2
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q6, q6, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q6, q6, q4
    ee.vmul.s16 q3, q2, q3
    ee.vldbc.16.ip q4, a5, 2
    ee.vadds.s16 q6, q6, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q6, q6, q7
    ee.andq q6, q6, q4
    ee.vmul.u16 q6, q6, q3
    ee.vld.128.ip q5, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 2
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q5, q5, q4
    ee.vmul.s16 q3, q2, q3
    ee.vldbc.16.ip q4, a5, 2
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q5, q5, q7
    ee.andq q5, q5, q4
    ee.vmul.u16 q5, q5, q3
    nop
    ee.orq q6, q6, q5
    ee.vld.128.ip q5, a5, 16
    ee.vldbc.16.ip q3, a5, 2
    ee.vldbc.16.ip q4, a5, 2
    ee.vmul.s16 q3, q0, q3
    ee.vmul.s16 q4, q1, q4
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 2
    ee.vadds.s16 q5, q5, q4
    ee.vmul.s16 q3, q2, q3
    ee.vldbc.16.ip q4, a5, 2
    ee.vadds.s16 q5, q5, q3
    ee.vldbc.16.ip q3, a5, 8
    ee.vmin.s16 q5, q5, q7
    ee.andq q5, q5, q4
    ee.vmul.u16 q5, q5, q3
    addi a5, a5, -96
    ee.orq q6, q6, q5
    ee.vst.128.ip q6, a2, 16
1:  retw.n
    .size knob_sky_tint_glow, . - knob_sky_tint_glow
"#
);
