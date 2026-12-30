//! Frosted glass: what's behind it at quarter size, blurred, darkened, and blown
//! up again.

use crate::kernels::{CELLS, EXPAND_BELOW, Line, Plane, copy, expand, mix};
use crate::tile::{Disc, Target, rounded_row};
use crate::{BAYER, H, Rect, W, rgb};

/// Of 32, how much comes through.
const LIGHT: i32 = 20;
/// Dim enough for white text.
const BRIGHTEST: i32 = 160;
const _: () = assert!(BRIGHTEST < EXPAND_BELOW);

const SMALL: usize = W as usize / 4;
/// How often it's blurred.
pub const BLURS: i32 = 3;

/// The small picture while it's being worked on, 7-bit channels in 10-bit lanes.
pub type Map = [[u32; SMALL]; H as usize / 4];

/// The finished picture: red, green and blue apart. The last row is there twice,
/// to blend towards.
#[repr(C, align(16))]
pub struct Planes([[[u8; CELLS]; SMALL + 1]; 3]);

impl Planes {
    pub const fn new() -> Planes {
        Planes([[[0; CELLS]; SMALL + 1]; 3])
    }

    pub fn finish(&mut self, map: &Map) {
        let [red, green, blue] = &mut self.0;
        for y in 0..=SMALL {
            let row = &map[y.min(SMALL - 1)];
            for x in 0..CELLS {
                (red[y][x], green[y][x], blue[y][x]) = tint(row[x.min(SMALL - 1)]).into();
            }
        }
    }

    pub fn draw(&self, t: &mut Target, area: Rect, rect: Rect, radius: i32) {
        let disc = Disc::new(radius * 16);
        let blocks = area.x0 as usize / 32..(area.x1 as usize).div_ceil(32);
        let (mut line, mut work) = (Line::new(), Line::new());
        for y in area.y0..area.y1 {
            let cell = y as usize / 4;
            expand(
                &mut line,
                &mut work,
                self.0.each_ref().map(|rows| Plane { upper: &rows[cell], lower: &rows[cell + 1] }),
                y as u32 & 3,
                &BAYER[y as usize & 3],
                blocks.clone(),
            );
            let row = core::cell::RefCell::new(t.row(y, area.x0, area.x1));
            rounded_row(
                y, area, rect, radius, &disc,
                |x, cover| {
                    let p = &mut row.borrow_mut()[(x - area.x0) as usize];
                    *p = mix(*p, line.0[x as usize], cover);
                },
                |x0, x1| {
                    let part = (x0 - area.x0) as usize..(x1 - area.x0) as usize;
                    copy(&mut row.borrow_mut()[part], &line.0[x0 as usize..x1 as usize]);
                },
            );
        }
    }
}

/// In lanes, so that eight can be summed at once without spilling over.
fn lanes(c: u16) -> u32 {
    let c = c as u32;
    (c & 0xf800) << 9 | (c & 0x07e0) << 5 | c & 0x001f
}

/// What four of those come to.
fn average(sum: u32) -> u32 {
    // Red and blue sum to 7 bits already, green to 8.
    sum & 0x07f0_007f | sum >> 1 & 0x0001_fc00
}

/// Shrinks the first four rows in `px` to one, each pixel from four samples.
pub fn shrink(px: &[u16], out: &mut [u32; SMALL]) {
    let w = W as usize;
    let (a, b) = (&px[..w], &px[2 * w..][..w]);
    for ((o, a), b) in out.iter_mut().zip(a.as_chunks::<4>().0).zip(b.as_chunks::<4>().0) {
        *o = average(lanes(a[0]) + lanes(a[2]) + lanes(b[1]) + lanes(b[3]));
    }
}

pub fn blur(map: &mut Map) {
    map.iter_mut().for_each(blur_row);
    blur_columns(map);
}

const CELL_MASK: u32 = 0x07f1_fc7f;

const HALF: u32 = 4 << 20 | 4 << 10 | 4;

/// A box eight cells wide, slid along.
fn blur_row(row: &mut [u32; SMALL]) {
    let mut from = [0; SMALL + 8];
    from[4..SMALL + 4].copy_from_slice(row);
    from[..4].fill(row[0]);
    from[SMALL + 4..].fill(row[SMALL - 1]);
    let mut sum = from[..8].iter().sum::<u32>();
    for ((out, enter), leave) in row.iter_mut().zip(&from[8..]).zip(&from) {
        *out = (sum + HALF) >> 3 & CELL_MASK;
        sum = sum + enter - leave;
    }
}

/// The same, down the columns, off center the other way so that the picture
/// doesn't drift.
fn blur_columns(map: &mut Map) {
    let last = map.len() - 1;
    // Rows the box still needs after they've been written over.
    let mut kept = [map[0]; 4];
    let mut sum = map[0].map(|c| c * 3);
    for row in &map[..5] {
        sum.iter_mut().zip(row).for_each(|(s, c)| *s += c);
    }
    for y in 0..=last {
        // Row y - 3 leaves; before the top that's a copy of the first.
        let slot = y & 3;
        let (out, below) = map[y..].split_first_mut().unwrap();
        let enter = below.get(4).or(below.last());
        for x in 0..SMALL {
            let c = out[x];
            let enter = enter.map_or(c, |row| row[x]);
            kept[slot][x] = c;
            let leave = if y < 3 { kept[0][x] } else { kept[(y + 1) & 3][x] };
            let s = sum[x];
            out[x] = (s + HALF) >> 3 & CELL_MASK;
            sum[x] = s + enter - leave;
        }
    }
}

/// Richer and darker, as 8-bit channels.
fn tint(c: u32) -> [u8; 3] {
    let (r, g, b) = ((c >> 20) as i32, (c >> 10 & 127) as i32, (c & 127) as i32);
    let gray = (r * 77 + g * 150 + b * 29) >> 8;
    [r, g, b].map(|v| {
        let rich = gray * 256 + (v - gray) * 400;
        ((rich * LIGHT >> 13) + 20).clamp(8, BRIGHTEST) as u8
    })
}

/// What glass over just this color looks like.
pub fn tinted(c: u16) -> u16 {
    let [r, g, b] = tint(average(lanes(c) * 4));
    rgb((r as u32) << 16 | (g as u32) << 8 | b as u32)
}
