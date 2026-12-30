//! Light in the glass rim, drifting around it.

use crate::kernels::{Line, add_pixels, look_up};
use crate::tile::Target;
use crate::{BAYER, H, Rect, W, trig};

/// `t` moves it, `energy` (0..=256) is how alive it is. It wanders between the
/// two colors.
#[derive(Clone, Copy, PartialEq)]
pub struct Rim {
    pub t: u32,
    pub energy: u16,
    pub colors: [u32; 2],
}

/// The light reaches no further in than this distance from the middle.
const INNER: i32 = 138;
const DEPTH: usize = (H / 2 - INNER) as usize;
const STEPS: usize = 256;

/// A color for each distance from the edge and each direction.
pub type Table = [[u16; STEPS]; DEPTH];

/// The band it's in, whatever it looks like.
pub fn pieces(mut each: impl FnMut(Rect)) {
    const ROWS: i32 = 24;
    let mut y = 0;
    while y < H {
        let far = (y - H / 2).abs().max((y + ROWS - H / 2).abs());
        let hole = trig::isqrt((INNER * INNER - far * far).max(0) as u32) as i32 & !7;
        if hole < 24 {
            each(Rect { x0: 0, y0: y, x1: W, y1: y + ROWS });
        } else {
            each(Rect { x0: 0, y0: y, x1: W / 2 - hole, y1: y + ROWS });
            each(Rect { x0: W / 2 + hole, y0: y, x1: W, y1: y + ROWS });
        }
        y += ROWS;
    }
}

/// How bright it still is, of 255, on its way in. Falls off fast near the edge,
/// then lingers. Zero from 256 on, for colors that run out before the others.
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.rim"))]
static FALLOFF: [u8; 768] = {
    let mut t = [0; 768];
    let mut i = 0;
    while i < 256 {
        let x = 255 - i as i32;
        t[i] = (x * x / 255 * (x + 255) / 510) as u8;
        i += 1;
    }
    t
};

/// Works out the light for this frame, for every other direction from `first`
/// on. Each is written to `copies` neighbors.
pub fn light(table: &mut Table, rim: &Rim, alpha: i32, first: usize, copies: usize) {
    let e = rim.energy as i32;
    let t = rim.t as u16;
    let [warm, cool] = rim.colors.map(|c| [c >> 16, c >> 8 & 255, c & 255].map(|v| v as i32));
    let table = table.as_flattened_mut();
    for angle in (first..STEPS).step_by(2) {
        let turn = (angle as u16) << 8;
        let wave = |times: u16, shift: u16| trig::sin(turn.wrapping_mul(times).wrapping_add(shift)) >> 6;
        // Waves drifting at different speeds never quite repeat.
        let a = wave(1, t);
        let b = wave(2, 9000u16.wrapping_sub(t.wrapping_mul(3)));
        let c = wave(3, t.wrapping_mul(2));
        let bright = (130 + (a + b) * (100 + e / 4) / 512 + e / 4).clamp(14, 255) * alpha >> 5;
        let reach = (15 + ((c + a + 512) * (e + 70) >> 13)).min(DEPTH as i32 - 2);
        let hue = (b + 256) >> 1;
        let tone = |k: usize| (warm[k] * hue + cool[k] * (256 - hue) >> 8) * bright >> 8;
        let tone = [tone(0), tone(1), tone(2)];
        // Glass splits the light: one end of the rainbow reaches deeper,
        // and which one follows the wave.
        let split = a >> 1;
        let speed = 65536 / reach;
        let step = [speed * (256 + split) >> 8, speed, speed * (256 - split) >> 8].map(|s| s as usize);
        let lit = (65536 / step[0].min(step[2]).min(step[1]) + 1).min(DEPTH);
        let mut at = [0usize; 3];
        let column = &mut table[angle..];
        for (depth, out) in column.chunks_mut(STEPS).enumerate() {
            if depth >= lit {
                out[..copies].fill(0);
                continue;
            }
            // A thin white-hot line right at the edge.
            let line = if depth < 4 { [150, 84, 30, 6][depth] * bright >> 8 } else { 0 };
            let d = BAYER[angle & 3][depth & 3] as i32;
            let glow = |k: usize| FALLOFF[(at[k] >> 8).min(767)] as i32 * tone[k] >> 8;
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

#[inline(never)]
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
pub fn draw(table: &Table, t: &mut Target) {
    let table = table.as_flattened();
    let area = t.rect;
    let mut line = Line::new();
    for y in area.y0..area.y1 {
        // One quadrant is stored; the others are its mirror images.
        let below = y >= H / 2;
        let row = &MAP.rows[if below { y - H / 2 } else { H / 2 - 1 - y } as usize];
        let cells = &MAP.cells[row.at as usize..][..(row.to - row.from) as usize];
        let (from, to) = (row.from as i32, row.to as i32);
        // Flipping bits of the direction mirrors it: 0..64 becomes
        // 64..128, 128..192 or 192..256.
        let (left_flip, right_flip) = if below { (128, 127) } else { (255, 0) };
        let right = ((W / 2 + from).max(area.x0), (W / 2 + to).min(area.x1), right_flip, false);
        let left = ((W / 2 - to).max(area.x0), (W / 2 - from).min(area.x1), left_flip, true);
        for (x0, x1, flip, back) in [right, left] {
            if x0 >= x1 {
                continue;
            }
            let skipped = if back { W / 2 - x1 - from } else { x0 - W / 2 - from };
            let cells = &cells[skipped as usize..][..(x1 - x0) as usize];
            // `map` keeps every cell inside the table, and flipping
            // stays within a row of it.
            unsafe { look_up(&mut line.0[x0 as usize..x1 as usize], cells, back, table, flip) };
            // Widened with black to whole vectors.
            let (wide0, wide1) = ((x0 & !7).max(area.x0), ((x1 + 7) & !7).min(area.x1));
            line.0[wide0 as usize..x0 as usize].fill(0);
            line.0[x1 as usize..wide1 as usize].fill(0);
            add_pixels(t.row(y, wide0, wide1), &line.0[wide0 as usize..wide1 as usize]);
        }
    }
}

struct Row {
    at: u16,
    from: u8,
    to: u8,
}

struct Map {
    rows: [Row; 180],
    /// Which entry of the light table each pixel shows, for one quadrant.
    cells: [u16; CELL_COUNT],
}

const CELL_COUNT: usize = 11_200;

/// Worked out by the compiler. Neighboring entries are dithered into each
/// other here, once, so that no frame has to blend them.
#[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".data.rim"))]
static MAP: Map = map();

const fn map() -> Map {
    const NO_ROW: Row = Row { at: 0, from: 0, to: 0 };
    let mut m = Map { rows: [NO_ROW; 180], cells: [0; CELL_COUNT] };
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
            let inner = 2 * INNER as i64;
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
                let depth = if depth < 0 { 0 } else if depth >= DEPTH as i64 { DEPTH as i64 - 1 } else { depth };
                let angle = (quarter_angle(u, v) + dither) >> 4;
                let angle = if angle > 63 { 63 } else { angle };
                m.cells[at] = (depth as u16) << 8 | angle as u16;
                at += 1;
            }
            x += 1;
        }
        m.rows[y] = Row { at: first as u16, from: if from < 0 { 0 } else { from as u8 }, to: to as u8 };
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
