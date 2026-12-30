//! Fine marks all around a clock. They're the same on both sides, above and
//! below, so only the quarter to the lower right is kept.

use crate::kernels::{Ink, mix_spread, spread};
use crate::tile::Target;
use crate::{Rect, W};

/// How many pixels a quarter has either way.
pub const QUARTER: usize = W as usize / 2;
const WORDS: usize = QUARTER.div_ceil(8);
/// Eight pixels to a number, 4 bits each, as most of them are nothing.
pub type DialInk = [[u32; WORDS]; QUARTER];

#[derive(Clone, Copy)]
pub struct Dial(pub &'static DialInk);

impl PartialEq for Dial {
    fn eq(&self, o: &Dial) -> bool {
        core::ptr::eq(self.0, o.0)
    }
}

impl Dial {
    pub const fn read(file: &[u8; WORDS * 4 * QUARTER]) -> DialInk {
        let mut ink = [[0; WORDS]; QUARTER];
        let mut i = 0;
        while i < WORDS * QUARTER {
            ink[i / WORDS][i % WORDS] = u32::from_le_bytes([file[i * 4], file[i * 4 + 1], file[i * 4 + 2], file[i * 4 + 3]]);
            i += 1;
        }
        ink
    }
}

/// Its middle is `at`, in 1/16 px.
#[inline(never)]
pub fn draw(t: &mut Target, area: Rect, dial: &Dial, at: (i32, i32), zoom: i32, color: u16, a: u32) {
    let ink = Ink::new(color, a);
    let alphas: [u32; 16] = core::array::from_fn(|level| ink.alpha(level as u32));
    let ink = spread(color);
    if zoom != 256 {
        return small(t, area, dial, at, zoom, ink, &alphas);
    }
    let mid = W / 2;
    for y in area.y0..area.y1 {
        let down = if y < mid { mid - 1 - y } else { y - mid } as usize;
        let out = t.row(y, area.x0, area.x1);
        // Outwards from the middle on either side.
        let halves = [((area.x0 - mid).max(0), area.x1 - mid, mid, 1), ((mid - area.x1).max(0), mid - area.x0, mid - 1, -1)];
        for (from, to, start, way) in halves {
            if from >= to {
                continue;
            }
            for (n, &word) in dial.0[down].iter().enumerate().take((to as usize).div_ceil(8)).skip(from as usize / 8) {
                let (mut left, mut i) = (word, n as i32 * 8);
                while left != 0 {
                    let level = (left & 15) as usize;
                    if level > 0 && i >= from && i < to {
                        let p = &mut out[(start + way * i - area.x0) as usize];
                        *p = mix_spread(*p, ink, alphas[level]);
                    }
                    left >>= 4;
                    i += 1;
                }
            }
        }
    }
}

/// Four looks at each pixel, as lines this thin would come and go.
#[inline(never)]
fn small(t: &mut Target, area: Rect, dial: &Dial, at: (i32, i32), zoom: i32, ink: u32, alphas: &[u32; 16]) {
    // 1/16 px of the screen in 1/256 px of the dial.
    let step = (16 << 8) / zoom;
    let places = |p: i32, at: i32| [4, 12].map(|part| (((p * 16 + part - at) * step).abs() >> 8) as usize);
    // There's room for this many in its words, and nothing in the last.
    const LAST: usize = WORDS * 8 - 1;
    let mut columns = [[0u8; 2]; W as usize];
    // Which words every eight pixels need, a bit for each.
    let mut words = [0u32; WORDS * 2];
    for (n, (x, column)) in (area.x0..area.x1).zip(&mut columns).enumerate() {
        *column = places(x, at.0).map(|i| i.min(LAST) as u8);
        words[n / 8] |= 1 << (column[0] >> 3) | 1 << (column[1] >> 3);
    }
    let mut any = [0; 32];
    for y in area.y0..area.y1 {
        let [Some(a), Some(b)] = places(y, at.1).map(|down| dial.0.get(down)) else { continue };
        for (any, (a, b)) in any.iter_mut().zip(a.iter().zip(b)) {
            *any = a | b;
        }
        let some = (0..WORDS).fold(0, |some, n| some | ((any[n] != 0) as u32) << n);
        for ((words, columns), out) in words.iter().zip(columns.chunks(8)).zip(t.row(y, area.x0, area.x1).chunks_mut(8)) {
            if words & some == 0 {
                continue;
            }
            for ([i, j], p) in columns.iter().zip(out) {
                let (m, n) = ((i >> 3) as usize, (j >> 3) as usize);
                let level = |word: u32, i: u8| word.wrapping_shr(i as u32 * 4) & 15;
                if level(any[m], *i) | level(any[n], *j) != 0 {
                    let sum = level(a[m], *i) + level(b[m], *i) + level(a[n], *j) + level(b[n], *j);
                    *p = mix_spread(*p, ink, alphas[(sum as usize + 2) >> 2]);
                }
            }
        }
    }
}
