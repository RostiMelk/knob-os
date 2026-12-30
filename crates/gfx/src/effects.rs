//! Glass. The effects share one 64 KB block of internal SRAM:
//!
//! ```text
//! words 0..8100      frost: the small picture while it's being blurred,
//!                    then the rim's light table
//! words 8192..14744  frost: the finished color planes
//! ```

use crate::engine::TILE_PX;
use crate::kernels::{CELLS, Line, Plane, add_pixels, expand, look_up, mix};
use crate::list::{List, Rim};
use crate::raster::{self, Disc, Target};
use crate::swarm::Dots;
use crate::{H, Rect, W, rgb, trig};

/// The rim's light reaches no further in than this distance from the middle.
pub const RIM_INNER: i32 = 138;

const SMALL: usize = 90;
/// Bytes in one color plane. The last row is there twice, to blend towards.
const PLANE: usize = CELLS * (SMALL + 1);

/// `captured` counts rows, then the three times it's blurred.
const BLURRED: i32 = H + 3;
const SCRATCH: usize = 15000;
const PLANES_AT: usize = 8192;

/// Vector loads round their address down to 16 bytes without a word, so
/// `scratch` comes first and the whole thing is aligned.
#[repr(C, align(16))]
pub struct Effects {
    scratch: [u32; SCRATCH],
    /// The color planes are ready, letting this much light through.
    frost: Option<i32>,
    /// How far along the next picture for them is, up to `BLURRED`.
    captured: i32,
    /// Things behind the frost changed after it was captured.
    outdated: bool,
    /// `scratch` still holds last frame's light table.
    lit: bool,
    /// Which half of the rim's directions is up next.
    odd: bool,
    /// Zero from 256 on, for colors that run out before the others.
    falloff: [u8; 768],
    ready: bool,
}

/// 4x4 ordered dither, 0..16, hiding the steps RGB565 shows in smooth light.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

fn halves(words: &mut [u32]) -> &mut [u16] {
    unsafe { words.align_to_mut::<u16>().1 }
}

impl Effects {
    pub const fn new() -> Effects {
        Effects {
            scratch: [0; SCRATCH],
            frost: None,
            captured: 0,
            outdated: false,
            lit: false,
            odd: false,
            falloff: [0; 768],
            ready: false,
        }
    }

    fn init(&mut self) {
        if self.ready {
            return;
        }
        self.ready = true;
        for i in 0..256 {
            // Falls off fast near the edge, then lingers.
            let x = 255 - i as i32;
            self.falloff[i] = (x * x / 255 * (x + 255) / 510) as u8;
        }
    }

    /// Nothing is frosted this frame, so what's behind may change unseen.
    pub fn no_frost(&mut self) {
        self.frost = None;
        self.captured = 0;
    }

    /// No rim is lit this frame, so its next one starts afresh.
    pub fn no_rim(&mut self) {
        self.lit = false;
    }

    /// Whether it would use another frame, even if nothing changes.
    pub fn unfinished(&self) -> bool {
        self.captured > 0
    }

    pub fn ready(&self) -> bool {
        self.frost.is_some()
    }

    /// Blurs everything behind the sheet at quarter size, and says whether
    /// glass that's on screen has to be drawn again. `same` is whether what's
    /// behind it looks like last frame, `free` whether there's time to spare.
    /// `px` holds a tile and is drawn over.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_frost(
        &mut self,
        list: &List,
        at: usize,
        light: i32,
        visible: bool,
        same: bool,
        free: bool,
        dots: &Dots,
        px: &mut [u16],
    ) -> bool {
        const ROWS: i32 = (TILE_PX / W as usize) as i32;
        self.outdated |= !same;
        let ready = self.frost == Some(light);
        let now = visible && !ready;
        // What it has will do until things stand still. The rim's light is
        // worked out in the same memory.
        if !now && (ready && !(self.outdated && same) || !free || self.lit) {
            return false;
        }
        self.lit = false;
        if self.captured == 0 {
            self.outdated = false;
        }
        let (map, planes) = self.scratch.split_at_mut(PLANES_AT);
        let map: &mut [[u32; SMALL]] = map.as_chunks_mut().0;
        let map = &mut map[..SMALL];

        // All of it takes longer than a frame, so it's done a part at a time:
        // smaller parts when other things need the time too.
        if self.captured < H {
            let part = if now { H } else if same { 5 * ROWS } else { 2 * ROWS };
            let to = (self.captured + part).min(H);
            for y0 in (self.captured..to).step_by(ROWS as usize) {
                let rect = Rect { x0: 0, y0, x1: W, y1: (y0 + ROWS).min(H) };
                let mut t = Target { px, stride: W as usize, rect };
                raster::draw(&mut t, list, &list.cmds()[..at], dots, None);
                for y in (y0..rect.y1).step_by(4) {
                    shrink(t.px, (y - y0) as usize, &mut map[y as usize / 4]);
                }
            }
            self.captured = to;
            if !now {
                return false;
            }
        }
        if self.captured < BLURRED {
            let passes = if now || same { BLURRED - self.captured } else { 1 };
            for _ in 0..passes {
                map.iter_mut().for_each(blur_row);
                blur_columns(map);
            }
            self.captured += passes;
            if !now {
                return false;
            }
        }
        self.captured = 0;
        self.frost = Some(light);

        let (_, planes, _) = unsafe { planes.align_to_mut::<u8>() };
        let (red, rest) = planes.split_at_mut(PLANE);
        let (green, blue) = rest.split_at_mut(PLANE);
        for y in 0..=SMALL {
            let row = &map[y.min(SMALL - 1)];
            for x in 0..CELLS {
                let [r, g, b] = tint(row[x.min(SMALL - 1)], light);
                let i = y * CELLS + x;
                (red[i], green[i], blue[i]) = (r, g, b);
            }
        }
        visible
    }

    pub fn draw_frost(&self, t: &mut Target, area: Rect, edge: i32, hangs: bool, radius: i32) {
        let disc = Disc::new(radius * 16);
        let (_, planes, _) = unsafe { self.scratch[PLANES_AT..].align_to::<u8>() };
        let rows = |channel: usize| planes[channel * PLANE..][..PLANE].as_chunks::<CELLS>().0;
        let rows = [rows(0), rows(1), rows(2)];
        let blocks = area.x0 as usize / 32..(area.x1 as usize).div_ceil(32);
        let (mut line, mut work) = (Line::new(), Line::new());
        for y in area.y0..area.y1 {
            let cell = y as usize / 4;
            expand(
                &mut line,
                &mut work,
                rows.map(|r| Plane { upper: &r[cell], lower: &r[cell + 1] }),
                y as u32 & 3,
                &BAYER[y as usize & 3],
                blocks.clone(),
            );
            let (mut x0, mut x1) = (area.x0, area.x1);
            let depth = if hangs { edge - 1 - y } else { y - edge };
            if depth < radius {
                let dy = (radius - depth) * 16 - 8;
                let cover = |x: i32| {
                    let dx = ((radius - x.min(W - 1 - x)) * 16 - 8).max(0);
                    disc.cover(dx * dx + dy * dy)
                };
                let row = t.row(y, area.x0, area.x1);
                let mut part = |x: i32, c: i32| {
                    let p = &mut row[(x - area.x0) as usize];
                    *p = mix(*p, line.0[x as usize], c as u32);
                };
                while x0 < x1 && cover(x0) < 32 {
                    part(x0, cover(x0));
                    x0 += 1;
                }
                while x1 > x0 && cover(x1 - 1) < 32 {
                    part(x1 - 1, cover(x1 - 1));
                    x1 -= 1;
                }
            }
            crate::kernels::copy(t.row(y, x0, x1), &line.0[x0 as usize..x1 as usize]);
        }
    }

    /// Works out the light around the dial for this frame: one color for each
    /// of 256 directions and `RIM_DEPTH` distances from the edge. It drifts so
    /// slowly that every other direction can wait a frame.
    pub fn prepare_rim(&mut self, rim: &Rim, alpha: i32) {
        self.init();
        self.odd &= self.lit;
        let first = self.odd as usize;
        // To start with, each direction stands in for its neighbor.
        let copies = if self.lit { 1 } else { 2 };
        self.odd ^= true;
        self.lit = true;
        let e = rim.energy as i32;
        let t = rim.t as u16;
        let [warm, cool] = PALETTES[rim.palette as usize % PALETTES.len()];
        let falloff = &self.falloff;
        let table = &mut halves(&mut self.scratch[..RIM_STEPS * RIM_DEPTH / 2])[..RIM_STEPS * RIM_DEPTH];
        for angle in (first..RIM_STEPS).step_by(2) {
            let turn = (angle as u16) << 8;
            let wave = |times: u16, shift: u16| trig::sin(turn.wrapping_mul(times).wrapping_add(shift)) >> 6;
            // Waves drifting at different speeds never quite repeat.
            let a = wave(1, t);
            let b = wave(2, 9000u16.wrapping_sub(t.wrapping_mul(3)));
            let c = wave(3, t.wrapping_mul(2));
            let bright = (130 + (a + b) * (100 + e / 4) / 512 + e / 4).clamp(14, 255) * alpha >> 5;
            let reach = (15 + ((c + a + 512) * (e + 70) >> 13)).min(RIM_DEPTH as i32 - 2);
            let hue = (b + 256) >> 1;
            let tone = |k: usize| (warm[k] * hue + cool[k] * (256 - hue) >> 8) * bright >> 8;
            let tone = [tone(0), tone(1), tone(2)];
            // Glass splits the light: one end of the rainbow reaches deeper,
            // and which one follows the wave.
            let split = a >> 1;
            let speed = 65536 / reach;
            let step = [speed * (256 + split) >> 8, speed, speed * (256 - split) >> 8].map(|s| s as usize);
            let lit = (65536 / step[0].min(step[2]).min(step[1]) + 1).min(RIM_DEPTH);
            let mut at = [0usize; 3];
            let column = &mut table[angle..];
            for (depth, out) in column.chunks_mut(RIM_STEPS).enumerate() {
                if depth >= lit {
                    out[..copies].fill(0);
                    continue;
                }
                // A thin white-hot line right at the edge.
                let line = if depth < 4 { [150, 84, 30, 6][depth] * bright >> 8 } else { 0 };
                let d = BAYER[angle & 3][depth & 3] as i32;
                let glow = |k: usize| falloff[(at[k] >> 8).min(767)] as i32 * tone[k] >> 8;
                let r = ((glow(0) + line + d / 2) >> 3).min(31);
                let g = ((glow(1) + line + d / 4) >> 2).min(63);
                let b = ((glow(2) + line + d / 2) >> 3).min(31);
                out[..copies].fill((r << 11 | g << 5 | b) as u16);
                at[0] += step[0];
                at[1] += step[1];
                at[2] += step[2];
            }
        }
    }

    pub fn draw_rim(&self, t: &mut Target) {
        let (_, table, _) = unsafe { self.scratch[..RIM_STEPS * RIM_DEPTH / 2].align_to::<u16>() };
        let area = t.rect;
        let mut line = Line::new();
        for y in area.y0..area.y1 {
            // One quadrant is stored; the others are its mirror images.
            let below = y >= H / 2;
            let row = &RIM_MAP.rows[if below { y - H / 2 } else { H / 2 - 1 - y } as usize];
            let cells = &RIM_MAP.cells[row.at as usize..][..(row.to - row.from) as usize];
            let (from, to) = (row.from as i32, row.to as i32);
            // Flipping bits of the direction mirrors it: 0..64 becomes
            // 64..128, 128..192 or 192..256.
            let (left_flip, right_flip) = if below { (128, 127) } else { (255, 0) };
            let mut half = |x0: i32, x1: i32, flip: u16, back: bool, cells: &[u16]| {
                // `rim_map` keeps every cell inside the table, and flipping
                // stays within a row of it.
                unsafe { look_up(&mut line.0[x0 as usize..x1 as usize], cells, back, table, flip) };
                // Widened with black to whole vectors.
                let (wide0, wide1) = ((x0 & !7).max(area.x0), ((x1 + 7) & !7).min(area.x1));
                line.0[wide0 as usize..x0 as usize].fill(0);
                line.0[x1 as usize..wide1 as usize].fill(0);
                add_pixels(t.row(y, wide0, wide1), &line.0[wide0 as usize..wide1 as usize]);
            };
            let (x0, x1) = ((W / 2 + from).max(area.x0), (W / 2 + to).min(area.x1));
            if x0 < x1 {
                half(x0, x1, right_flip, false, &cells[(x0 - W / 2 - from) as usize..]);
            }
            let (x0, x1) = ((W / 2 - to).max(area.x0), (W / 2 - from).min(area.x1));
            if x0 < x1 {
                half(x0, x1, left_flip, true, &cells[(W / 2 - x1 - from) as usize..][..(x1 - x0) as usize]);
            }
        }
    }
}

/// The two colors the rim's light wanders between.
const PALETTES: [[[i32; 3]; 2]; 3] = [
    [[255, 120, 60], [60, 110, 255]],
    [[90, 255, 150], [0, 190, 140]],
    [[255, 50, 60], [230, 30, 120]],
];

const CELL_MASK: u32 = 0x07f1_fc7f;

/// Every fourth pixel averaged from four samples, as 7-bit channels in 10-bit
/// lanes, so eight cells can be summed at once without spilling over.
fn shrink(px: &[u16], y: usize, out: &mut [u32; SMALL]) {
    let w = W as usize;
    let (a, b) = (&px[y * w..][..w], &px[(y + 2) * w..][..w]);
    let lanes = |c: u16| {
        let c = c as u32;
        (c & 0xf800) << 9 | (c & 0x07e0) << 5 | c & 0x001f
    };
    for ((o, a), b) in out.iter_mut().zip(a.as_chunks::<4>().0).zip(b.as_chunks::<4>().0) {
        let sum = lanes(a[0]) + lanes(a[2]) + lanes(b[1]) + lanes(b[3]);
        // Red and blue sum to 7 bits already, green to 8.
        *o = sum & 0x07f0_007f | sum >> 1 & 0x0001_fc00;
    }
}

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
fn blur_columns(map: &mut [[u32; SMALL]]) {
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

/// Richer, and dim enough for white text, as 8-bit channels.
fn tint(c: u32, light: i32) -> [u8; 3] {
    let (r, g, b) = ((c >> 20) as i32, (c >> 10 & 127) as i32, (c & 127) as i32);
    let gray = (r * 77 + g * 150 + b * 29) >> 8;
    [r, g, b].map(|v| {
        let rich = gray * 256 + (v - gray) * 400;
        ((rich * light >> 13) + 20).clamp(8, 160) as u8
    })
}

/// What glass over just this color looks like.
pub fn tinted(c: u16, light: i32) -> u16 {
    let c = c as u32;
    // The same lanes as `shrink` and what follows it.
    let [r, g, b] = tint((c >> 11 << 2) << 20 | (c >> 5 & 63) << 1 << 10 | (c & 31) << 2, light);
    rgb((r as u32) << 16 | (g as u32) << 8 | b as u32)
}

const RIM_STEPS: usize = 256;
const RIM_DEPTH: usize = (H / 2 - RIM_INNER) as usize;

struct RimRow {
    at: u16,
    from: u8,
    to: u8,
}

struct RimMap {
    rows: [RimRow; 180],
    /// Which entry of the light table each pixel shows, for one quadrant.
    cells: [u16; RIM_CELLS],
}

const RIM_CELLS: usize = 11_200;

/// Worked out by the compiler. Neighboring entries are dithered into each
/// other here, once, so that no frame has to blend them.
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.rim"))]
static RIM_MAP: RimMap = rim_map();

const fn rim_map() -> RimMap {
    const NO_ROW: RimRow = RimRow { at: 0, from: 0, to: 0 };
    let mut m = RimMap { rows: [NO_ROW; 180], cells: [0; RIM_CELLS] };
    let mut at = 0;
    let mut y = 0;
    while y < 180 {
        let v = 2 * y as i64 + 1;
        let (mut from, mut to) = (-1i64, 0i64);
        let first = at;
        let mut x = 0i64;
        while x < 180 {
            let u = 2 * x + 1;
            let d2 = u * u + v * v;
            let inner = 2 * RIM_INNER as i64;
            if d2 >= inner * inner && d2 <= 361 * 361 {
                if from < 0 {
                    from = x;
                }
                to = x + 1;
                let dither = BAYER[y & 3][x as usize & 3] as i64;
                // Sixteen times the distance to the edge.
                let depth = 2880 - const_sqrt(d2 * 64);
                // The first pixels are a crisp line; dithering would fray it.
                let depth = if depth < 80 { depth + 8 } else { depth + dither } >> 4;
                let depth = if depth < 0 { 0 } else if depth >= RIM_DEPTH as i64 { RIM_DEPTH as i64 - 1 } else { depth };
                let angle = (quarter_angle(u, v) + dither) >> 4;
                let angle = if angle > 63 { 63 } else { angle };
                m.cells[at] = (depth as u16) << 8 | angle as u16;
                at += 1;
            }
            x += 1;
        }
        m.rows[y] = RimRow { at: first as u16, from: if from < 0 { 0 } else { from as u8 }, to: to as u8 };
        y += 1;
    }
    m
}

const fn const_sqrt(v: i64) -> i64 {
    let mut r = 0;
    let mut bit = 1 << 13;
    while bit > 0 {
        if (r + bit) * (r + bit) <= v {
            r += bit;
        }
        bit >>= 1;
    }
    r
}

/// atan(x / y) over a quarter turn, as 0..=1024: atan(z) is close to
/// z * (pi/4 + 0.273 * (1 - z)) for z up to 1.
const fn quarter_angle(x: i64, y: i64) -> i64 {
    let steep = x > y;
    let z = if steep { y * 65536 / x } else { x * 65536 / y };
    let a = z * (51472 + 17891 * (65536 - z) / 65536) / 65536;
    let q = a * 512 / 51472;
    if steep { 1024 - q } else { q }
}
