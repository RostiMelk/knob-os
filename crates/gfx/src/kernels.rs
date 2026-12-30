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
    fn knob_blend_pixels(dst: *mut u16, src: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_swap(px: *mut u16, pairs: usize);
    fn knob_add(dst: *mut u16, src: *const u16, blocks: usize, k: *const [u16; 5]);
    fn knob_rows(out: *mut u16, upper: *const u8, lower: *const u8, blocks: usize, weights: *const [u16; 2]);
    fn knob_expand(line: *mut u16, row: *const u16, blocks: usize, pack: *const Pack);
    fn knob_zip4(line: *mut u16, blocks: usize);
    fn knob_resample(out: *mut u16, row: *const u16, u: i32, step: i32, n: usize, spread: u32);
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
    ee.vld.128.ip q0, a3, 16
    ee.src.q q0, q0, q1
    ee.vld.128.ip q1, a2, 0
    ee.andq q2, q0, q4
    ee.andq q3, q1, q4
    ee.vsubs.s16 q2, q2, q3
    ee.vmul.s16 q2, q2, q7
    addi a3, a3, 16
    ee.vadds.s16 q2, q2, q3
    ee.andq q6, q2, q4
    ee.andq q2, q0, q5
    ee.andq q3, q1, q5
    ee.vsubs.s16 q2, q2, q3
    ee.vmul.s16 q2, q2, q7
    nop
    ee.vadds.s16 q2, q2, q3
    ee.andq q2, q2, q5
    ee.orq q6, q6, q2
    ee.vldbc.16 q3, a10
    ee.vmul.u16 q0, q0, q3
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
"#
);
