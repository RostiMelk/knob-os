//! Fixed-point trigonometry. Angles are `u16` turns: 65536 is a full circle,
//! 0 points up, and they grow clockwise, the way a knob is described.

/// One quarter of a sine wave, Q14, at 64 steps plus the end point.
#[rustfmt::skip]
static QUARTER: [i16; 65] = [
    0, 402, 804, 1205, 1606, 2006, 2404, 2801, 3196, 3590, 3981, 4370, 4756, 5139, 5520, 5897,
    6270, 6639, 7005, 7366, 7723, 8076, 8423, 8765, 9102, 9434, 9760, 10080, 10394, 10702, 11003, 11297,
    11585, 11866, 12140, 12406, 12665, 12916, 13160, 13395, 13623, 13842, 14053, 14256, 14449, 14635, 14811, 14978,
    15137, 15286, 15426, 15557, 15679, 15791, 15893, 15986, 16069, 16143, 16207, 16261, 16305, 16340, 16364, 16379,
    16384,
];

/// Sine in Q14.
pub fn sin(turn: u16) -> i32 {
    let t = turn as usize & 0x3fff;
    let quarter = |t: usize| {
        let (i, f) = (t >> 8, (t & 255) as i32);
        let a = QUARTER[i] as i32;
        if f == 0 { a } else { a + ((QUARTER[i + 1] as i32 - a) * f >> 8) }
    };
    match turn >> 14 {
        0 => quarter(t),
        1 => quarter(0x4000 - t),
        2 => -quarter(t),
        _ => -quarter(0x4000 - t),
    }
}

pub fn cos(turn: u16) -> i32 {
    sin(turn.wrapping_add(0x4000))
}

/// Unit vector from the center of a dial: x right, y down, Q14.
pub fn direction(turn: u16) -> (i32, i32) {
    (sin(turn), -cos(turn))
}

/// Where a place is around the middle, as an angle, to a quarter of a degree.
/// It's less than 16 away.
pub fn turn(x: f32, y: f32) -> u16 {
    let (wide, high) = (x.abs(), y.abs());
    // The chip divides whole numbers itself, and others in software.
    let (less, more) = ((wide.min(high) * 65536.0) as u32, (wide.max(high) * 65536.0) as u32);
    if more == 0 {
        return 0;
    }
    // An eighth of a circle, in parts of one.
    let t = ((less << 12) / more) as f32 * (1.0 / 4096.0);
    let eighth = t * (0.125 + 0.0434 * (1.0 - t));
    let quarter = if wide <= high { eighth } else { 0.25 - eighth };
    let half = if y <= 0.0 { quarter } else { 0.5 - quarter };
    ((if x >= 0.0 { half } else { 1.0 - half }) * 65536.0) as i32 as u16
}

/// Square roots of numbers that change little from one to the next, found by
/// walking on from the last.
pub struct Root(i32);

impl Root {
    pub fn new(v: i32) -> Root {
        Root(root(v.max(0) as u32))
    }

    #[inline(always)]
    pub fn of(&mut self, v: i32) -> i32 {
        let v = v.max(0);
        while self.0 * self.0 > v {
            self.0 -= 1;
        }
        while (self.0 + 1) * (self.0 + 1) <= v {
            self.0 += 1;
        }
        self.0
    }
}

/// `leading_zeros`, which the compiler doesn't know that the chip can do.
#[inline(always)]
fn zeros(v: u32) -> u32 {
    #[cfg(target_arch = "xtensa")]
    {
        let n;
        // SAFETY: it only looks at one register and sets another.
        unsafe { core::arch::asm!("nsau {}, {}", out(reg) n, in(reg) v, options(pure, nomem, nostack)) };
        n
    }
    #[cfg(not(target_arch = "xtensa"))]
    v.leading_zeros()
}

/// Square roots of 2^24 times each, in half.
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.trig"))]
static ROOTS: [u16; 258] = {
    let mut roots = [0; 258];
    let mut i = 0;
    while i < 258 {
        let v = (i as u64) << 24;
        let (mut root, mut bit) = (0u64, 1 << 17);
        while bit > 0 {
            if (root + bit) * (root + bit) <= v {
                root += bit;
            }
            bit >>= 1;
        }
        roots[i] = (root >> 1) as u16;
        i += 1;
    }
    roots
};

/// As good as exact, and a lot quicker.
#[inline(always)]
pub fn root(v: u32) -> i32 {
    if v < 1 << 8 {
        return isqrt(v) as i32;
    }
    let up = zeros(v) & !1;
    let v = v << up;
    let (a, b) = (ROOTS[(v >> 24) as usize] as u32, ROOTS[(v >> 24) as usize + 1] as u32);
    ((a + ((b - a) * (v >> 8 & 0xffff) >> 16)) >> (up / 2)) as i32 * 2
}

/// Exact, for tables.
pub const fn isqrt(v: u32) -> u32 {
    if v == 0 {
        return 0;
    }
    let mut bit = 1u32 << ((31 - v.leading_zeros()) & !1);
    let (mut v, mut root) = (v, 0);
    while bit != 0 {
        if v >= root + bit {
            v -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}
