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

/// The same, but rounded up.
#[inline(always)]
fn mix_up(d: u16, s: u16, a: u32) -> u16 {
    !mix(!d, !s, a)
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
    if color == 0 {
        return shade(dst, a);
    }
    let s = spread(color) * a;
    ragged!(
        dst, n,
        |i| dst[i] = unspread((spread(dst[i]) * (OPAQUE - a) + s) >> 5),
        |at, blocks| unsafe {
            knob_blend_color(dst.as_mut_ptr().add(at), &color, blocks, &constants(a))
        }
    );
}

/// Black rounds up, or the least of it would take away most of what there is of a
/// dark color.
#[inline]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
fn shade(dst: &mut [u16], a: u32) {
    let n = dst.len();
    ragged!(dst, n, |i| dst[i] = mix_up(dst[i], 0, a), |at, blocks| unsafe {
        knob_shade(dst.as_mut_ptr().add(at), blocks, &constants(a))
    });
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
        knob_blend_pixels(dst.as_mut_ptr().add(at), src.as_ptr().add(at), blocks, &constants(a), dst.as_ptr().add(at))
    });
}

/// From one row to another, `part` of 32 of the way.
#[inline]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn between(out: &mut [u16], from: &[u16], to: &[u16], part: u32) {
    let n = out.len();
    // The vector loop reads whole vectors, so those two have to line up.
    if (out.as_ptr().addr() ^ from.as_ptr().addr()) & 15 != 0 || part == 0 {
        copy(out, &from[..n]);
        return if part > 0 { blend_pixels(out, to, part) };
    }
    let (from, to) = (&from[..n], &to[..n]);
    ragged!(out, n, |i| out[i] = mix(from[i], to[i], part), |at, blocks| unsafe {
        knob_blend_pixels(out.as_mut_ptr().add(at), to.as_ptr().add(at), blocks, &constants(part), from.as_ptr().add(at))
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

/// Where in a row of a picture eight pixels on the screen come from, and how far
/// each is on the way to the next one there, of 32.
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct From {
    at: [u16; 8],
    part: [u16; 8],
}

/// For a whole row, which is the same in every row of a picture.
pub struct Across([From; BLOCKS]);

const BLOCKS: usize = crate::W as usize / 8 + 1;

impl Across {
    #[inline(always)]
    pub fn new() -> Across {
        Across([From { at: [0; 8], part: [0; 8] }; BLOCKS])
    }

    /// `u` and every `step` from there, 16.16, for the first `blocks`.
    pub fn put(&mut self, mut u: i32, step: i32, blocks: usize) {
        for from in &mut self.0[..blocks] {
            for (at, part) in from.at.iter_mut().zip(&mut from.part) {
                // Past either end nobody looks at it.
                *at = (u >> 16).clamp(0, PAIRS as i32 - 1) as u16;
                *part = (u as u32 >> 11 & 31) as u16;
                u += step;
            }
        }
    }
}

/// As many neighbors as there are in a `Line`, without what's past its end.
const PAIRS: usize = 384;

/// Every pixel of a row with the one after it. Only what `resample` has just
/// put there is ever read.
#[repr(C, align(16))]
pub struct Pairs(#[cfg(target_arch = "xtensa")] core::mem::MaybeUninit<[u32; PAIRS]>);

impl Pairs {
    #[inline(always)]
    pub fn new() -> Pairs {
        Pairs(#[cfg(target_arch = "xtensa")] core::mem::MaybeUninit::uninit())
    }
}

/// Blocks `to` of a row on the screen, from what `across` says of `row`. That's in
/// its blocks `of`; `pairs` is for working in. It rounds up where `between` rounds
/// down, so a picture that's put through both is as light as it was.
#[inline]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn resample(out: &mut Line, to: core::ops::Range<usize>, row: &Line, of: core::ops::Range<usize>, across: &Across, pairs: &mut Pairs) {
    assert!(to.start <= to.end && to.end <= BLOCKS && of.start <= of.end && of.end <= PAIRS / 8);
    #[cfg(target_arch = "xtensa")]
    unsafe {
        knob_pair(pairs.0.as_mut_ptr().cast::<u32>().add(of.start * 8), row.0.as_ptr().add(of.start * 8), of.len());
        knob_resample(out.0.as_mut_ptr().add(to.start * 8), pairs.0.as_ptr().cast(), across.0.as_ptr().add(to.start), to.len(), &constants(1));
    };
    #[cfg(not(target_arch = "xtensa"))]
    for (out, from) in out.0.chunks_exact_mut(8).zip(&across.0).take(to.end).skip(to.start) {
        for ((o, at), part) in out.iter_mut().zip(from.at).zip(from.part) {
            *o = mix_up(row.0[at as usize], row.0[at as usize + 1], part as u32);
        }
    }
    _ = (pairs, of);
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

#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    fn knob_fill(dst: *mut u16, color: *const u16, blocks: usize);
    fn knob_copy(dst: *mut u16, src: *const u16, blocks: usize);
    fn knob_blend_color(dst: *mut u16, color: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_shade(dst: *mut u16, blocks: usize, k: *const [u16; 5]);
    fn knob_ink(dst: *mut u16, coverage: *const u8, from: usize, w: usize, rows: usize, ink: *mut Ink);
    fn knob_blend_pixels(out: *mut u16, src: *const u16, blocks: usize, k: *const [u16; 5], dst: *const u16);
    fn knob_swap(px: *mut u16, pairs: usize);
    fn knob_rows(out: *mut u16, upper: *const u8, lower: *const u8, blocks: usize, weights: *const [u16; 2]);
    fn knob_expand(line: *mut u16, row: *const u16, blocks: usize, pack: *const Pack);
    fn knob_zip4(line: *mut u16, blocks: usize);
    fn knob_pair(out: *mut u32, row: *const u16, blocks: usize);
    fn knob_resample(out: *mut u16, pairs: *const u32, across: *const From, blocks: usize, k: *const [u16; 5]);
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
    .global knob_pair
    .type knob_pair, @function
knob_pair:
    entry a1, 16
    addi.n a5, a3, 2
    ee.ld.128.usar.ip q1, a5, 16
    loopnez a4, 1f
    ee.vld.128.ip q0, a3, 16
    ee.vld.128.ip q2, a5, 16
    ee.src.q q3, q1, q2
    ee.orq q1, q2, q2
    // So that what rounds down from here on has rounded up in the end.
    ee.notq q0, q0
    ee.notq q3, q3
    ee.vzip.16 q0, q3
    ee.vst.128.ip q0, a2, 16
    ee.vst.128.ip q3, a2, 16
1:  retw.n
    .size knob_pair, . - knob_pair

    .align 4
    .global knob_resample
    .type knob_resample, @function
knob_resample:
    entry a1, 32
    ssai 5
    movi.n a9, 1
    s16i a9, a1, 12
    addi a10, a1, 12
    ee.vldbc.16.ip q4, a6, 2
    ee.vldbc.16.ip q5, a6, 2
    mov.n a11, a6
    addi.n a6, a6, 4
    loopnez a5, 1f
    ee.vld.128.ip q7, a4, 16
    ee.vldbc.16 q3, a10
    ee.ldxq.32 q0, q7, a3, 0, 0
    ee.ldxq.32 q1, q7, a3, 0, 4
    ee.ldxq.32 q0, q7, a3, 1, 1
    ee.ldxq.32 q1, q7, a3, 1, 5
    ee.ldxq.32 q0, q7, a3, 2, 2
    ee.ldxq.32 q1, q7, a3, 2, 6
    ee.ldxq.32 q0, q7, a3, 3, 3
    ee.ldxq.32 q1, q7, a3, 3, 7
    ee.vld.128.ip q7, a4, 16
    ee.vunzip.16 q0, q1
    ee.andq q6, q0, q4
    ee.andq q2, q1, q4
    ee.vsubs.s16 q2, q2, q6
    ee.vmul.s16 q2, q2, q7
    nop.n
    ee.vadds.s16 q2, q2, q6
    ee.andq q2, q2, q4
    ee.vmul.u16 q6, q0, q3
    ee.vmul.u16 q3, q1, q3
    ee.andq q0, q0, q5
    ee.andq q1, q1, q5
    ee.vsubs.s16 q1, q1, q0
    ee.vmul.s16 q1, q1, q7
    nop.n
    ee.vadds.s16 q1, q1, q0
    ee.andq q1, q1, q5
    ee.orq q2, q2, q1
    ee.vldbc.16 q1, a11
    ee.vldbc.16 q0, a6
    ee.andq q6, q6, q1
    ee.andq q3, q3, q1
    ee.vsubs.s16 q3, q3, q6
    ee.vmul.s16 q3, q3, q7
    nop.n
    ee.vadds.s16 q3, q3, q6
    ee.andq q3, q3, q1
    ee.vmul.u16 q3, q3, q0
    nop.n
    ee.orq q2, q2, q3
    ee.notq q2, q2
    ee.vst.128.ip q2, a2, 16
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
    .global knob_shade
    .type knob_shade, @function
knob_shade:
    // From each channel, what `a` takes of it.
    entry a1, 32
    ssai 5
    movi.n a9, 1
    s16i a9, a1, 12
    addi a10, a1, 12
    ee.vldbc.16.ip q4, a4, 2
    ee.vldbc.16.ip q5, a4, 2
    ee.vldbc.16.ip q6, a4, 2
    ee.vldbc.16.ip q7, a4, 2
    loopnez a3, 1f
    ee.vld.128.ip q0, a2, 0
    ee.vldbc.16 q3, a10
    ee.andq q1, q0, q4
    ee.vmul.u16 q3, q0, q3
    ee.vmul.s16 q2, q1, q7
    ee.andq q0, q0, q5
    ee.andq q3, q3, q6
    ee.vsubs.s16 q1, q1, q2
    ee.vmul.s16 q2, q0, q7
    nop.n
    ee.andq q2, q2, q5
    ee.vsubs.s16 q0, q0, q2
    ee.vmul.s16 q2, q3, q7
    ee.orq q0, q0, q1
    ee.andq q2, q2, q6
    ee.vldbc.16 q1, a4
    ee.vsubs.s16 q3, q3, q2
    ee.vmul.u16 q3, q3, q1
    nop.n
    ee.orq q0, q0, q3
    ee.vst.128.ip q0, a2, 16
1:  retw.n
    .size knob_shade, . - knob_shade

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
    ee.vld.128.ip q1, a6, 16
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
"#
);
