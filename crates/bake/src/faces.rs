//! What the clocks are made of: fine marks around them, and numerals drawn for
//! a round edge.

use std::f32::consts::TAU;
use std::path::Path;

use gfx::font::{Drawn, pack};
use gfx::{H, W};

type Point = (f32, f32);

const MID: f32 = 180.0;

/// How far a place is from a line.
fn away(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// So many marks around, between two distances from the middle. `tone` is how
/// bright, 0..=1.
struct Marks {
    count: usize,
    /// Leaves room for the ones that stand out.
    but_every: usize,
    from: f32,
    to: f32,
    width: f32,
    tone: f32,
}

/// The lower right quarter as `gfx::Dial` reads it: 4 bits per pixel, and every
/// row on whole words.
fn dial(all: &[Marks]) -> Vec<u8> {
    const QUARTER: usize = 180;
    let mut ink = vec![0.0f32; QUARTER * QUARTER];
    for marks in all {
        for i in (0..marks.count).filter(|i| marks.but_every == 0 || i % marks.but_every != 0) {
            let turn = i as f32 / marks.count as f32 * TAU;
            let at = |r: f32| (turn.sin() * r, -turn.cos() * r);
            let (a, b) = (at(marks.from), at(marks.to));
            for (n, px) in ink.iter_mut().enumerate() {
                let p = ((n % QUARTER) as f32 + 0.5, (n / QUARTER) as f32 + 0.5);
                // Straight ends, so it's cut off along the circles.
                let r = p.0.hypot(p.1);
                let end = (r - marks.from + 0.5).min(marks.to - r + 0.5).clamp(0.0, 1.0);
                if end > 0.0 {
                    let side = (marks.width / 2.0 - away(p, a, b) + 0.5).clamp(0.0, marks.width.min(1.0));
                    *px = px.max(side * end * marks.tone);
                }
            }
        }
    }
    let level = |v: Option<&f32>| (v.copied().unwrap_or(0.0) * 15.0).round() as u32;
    let words = ink.chunks(QUARTER).flat_map(|row| row.chunks(8));
    words.flat_map(|eight| (0..8).map(|i| level(eight.get(i)) << (i * 4)).sum::<u32>().to_le_bytes()).collect()
}

/// A gray picture as large as the screen.
fn gray(folder: &Path, name: &str) -> Vec<u8> {
    let file = std::fs::File::open(folder.join(name).with_extension("png")).unwrap();
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    let mut px = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut px).unwrap();
    assert_eq!((info.width, info.height, info.color_type), (W as u32, H as u32, png::ColorType::Grayscale), "{name}");
    px
}

/// As `gfx::Sand` reads it: smooth, with the hours, and raked.
pub fn sand(folder: &Path) -> Vec<u8> {
    let kinds = ["sand", "sand-hours", "sand-raked"].map(|name| gray(folder, name));
    let level = |px: &[u8], at: usize| {
        let (x, y) = ((at % W as usize) as f32 + 0.5 - MID, (at / W as usize) as f32 + 0.5 - MID);
        // Nobody sees the corners, and they'd take room.
        if x.hypot(y) > MID + 1.0 { 0 } else { px[at] / 17 }
    };
    let row = W as usize;
    let bytes = (0..H as usize).flat_map(|y| {
        kinds.iter().flat_map(move |px| (y * row..(y + 1) * row).step_by(2).map(move |at| level(px, at) | level(px, at + 1) << 4))
    });
    bytes.collect()
}

/// The fat numerals as a font, the 12 in place of a 1, and where each goes.
pub fn bubbles(folder: &Path) -> (Vec<u8>, String) {
    let row = W as usize;
    let mut places = String::from("[\n");
    let drawn: Vec<_> = [("12", '1'), ("3", '3'), ("6", '6'), ("9", '9')].map(|(name, code)| {
        let px = gray(folder, &format!("bubble-{name}"));
        let ink = || px.iter().enumerate().filter(|(_, v)| **v > 8).map(|(i, _)| (i % row, i / row));
        let (x0, x1) = (ink().map(|p| p.0).min().unwrap(), ink().map(|p| p.0).max().unwrap() + 1);
        let (y0, y1) = (ink().map(|p| p.1).min().unwrap(), ink().map(|p| p.1).max().unwrap() + 1);
        places += &format!("    ({:?}, {x0}, {y0}),\n", code.to_string());
        let coverage = (y0..y1).flat_map(|y| px[y * row + x0..y * row + x1].to_vec()).collect();
        Drawn { code, advance: ((x1 - x0) * 16) as u16, w: x1 - x0, h: y1 - y0, x: 0, y: 0, coverage }
    }).into();
    let line = drawn.iter().map(|d| d.h).max().unwrap();
    (pack(line as i32, drawn), places + "]\n")
}

pub fn track() -> Vec<u8> {
    dial(&[
        Marks { count: 60, but_every: 5, from: 167.0, to: 174.0, width: 1.8, tone: 0.55 },
        Marks { count: 12, but_every: 0, from: 161.0, to: 174.0, width: 3.4, tone: 1.0 },
    ])
}

pub fn sunburst() -> Vec<u8> {
    dial(&[
        Marks { count: 300, but_every: 5, from: 168.0, to: 174.0, width: 0.9, tone: 0.36 },
        Marks { count: 60, but_every: 5, from: 164.0, to: 174.0, width: 1.5, tone: 0.8 },
        Marks { count: 12, but_every: 0, from: 163.0, to: 174.0, width: 2.4, tone: 1.0 },
        Marks { count: 60, but_every: 5, from: 124.0, to: 134.0, width: 1.4, tone: 0.5 },
        Marks { count: 12, but_every: 0, from: 78.0, to: 134.0, width: 2.0, tone: 0.9 },
    ])
}

/// A line through these, each corner as round as it says.
fn soft(corners: &[(f32, f32, f32)], closed: bool) -> Vec<Point> {
    let n = corners.len();
    let mut out = vec![];
    for (i, &(x, y, r)) in corners.iter().enumerate() {
        if r == 0.0 || !closed && (i == 0 || i == n - 1) {
            out.push((x, y));
            continue;
        }
        let toward = |i: usize| {
            let (dx, dy) = (corners[i].0 - x, corners[i].1 - y);
            let far = dx.hypot(dy);
            (dx / far, dy / far, far)
        };
        let (a, b) = (toward((i + n - 1) % n), toward((i + 1) % n));
        let half = (a.0 * b.0 + a.1 * b.1).clamp(-1.0, 1.0).acos() / 2.0;
        let cut = (r / half.tan()).min(a.2 / 2.0).min(b.2 / 2.0);
        let r = cut * half.tan();
        let (mx, my) = (a.0 + b.0, a.1 + b.1);
        let far = r / half.sin() / mx.hypot(my);
        let (cx, cy) = (x + mx * far, y + my * far);
        let angle = |to: (f32, f32, f32)| (y + to.1 * cut - cy).atan2(x + to.0 * cut - cx);
        let (from, to) = (angle(a), angle(b));
        let sweep = (to - from + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        out.extend((0..=14).map(|t| {
            let at = from + sweep * t as f32 / 14.0;
            (cx + r * at.cos(), cy + r * at.sin())
        }));
    }
    if closed {
        out.push(out[0]);
    }
    out
}

/// The line a digit is drawn along, `w` wide and `h` high, with corners of `r`.
fn digit(d: u32, w: f32, h: f32, r: f32) -> Vec<Vec<Point>> {
    let mid = h / 2.0;
    let sharp = |x, y| (x, y, 0.0);
    let round = |x, y| (x, y, r);
    match d {
        0 => vec![soft(&[round(0.0, 0.0), round(w, 0.0), round(w, h), round(0.0, h)], true)],
        1 => vec![soft(&[sharp(0.0, (h * 0.2).min(w * 0.9)), sharp(w, 0.0), sharp(w, h)], false)],
        2 => vec![soft(
            &[sharp(0.0, h * 0.2), round(0.0, 0.0), round(w, 0.0), round(w, h * 0.44), (0.0, h, 1.5), sharp(w, h)],
            false,
        )],
        3 => {
            let hook = (h * 0.17).min(r);
            let waist = sharp(w * 0.36, mid);
            vec![
                soft(&[sharp(0.0, hook), round(0.0, 0.0), round(w, 0.0), (w, mid, r * 0.8), waist], false),
                soft(&[waist, (w, mid, r * 0.8), round(w, h), round(0.0, h), sharp(0.0, h - hook)], false),
            ]
        }
        4 => vec![
            soft(&[sharp(w * 0.12, 0.0), (0.0, h * 0.68, 2.0), sharp(w, h * 0.68)], false),
            vec![(w * 0.8, h * 0.36), (w * 0.8, h)],
        ],
        5 => vec![soft(
            &[sharp(w, 0.0), sharp(0.0, 0.0), sharp(0.0, mid), round(w, mid), round(w, h), round(0.0, h), sharp(0.0, h - (h * 0.14).min(r))],
            false,
        )],
        6 => vec![
            soft(&[(0.0, mid, r * 0.8), round(w, mid), round(w, h), round(0.0, h)], true),
            soft(&[sharp(0.0, h * 0.675), round(0.0, 0.0), round(w, 0.0), sharp(w, (h * 0.16).min(r))], false),
        ],
        7 => vec![soft(&[sharp(0.0, 0.0), (w, 0.0, 3.0), sharp(w * 0.42, h)], false)],
        8 => {
            let (in_, waist) = (w * 0.06, r * 0.9);
            vec![
                soft(&[round(in_, 0.0), round(w - in_, 0.0), (w - in_, mid, waist), (in_, mid, waist)], true),
                soft(&[(0.0, mid, waist), (w, mid, waist), round(w, h), round(0.0, h)], true),
            ]
        }
        _ => digit(6, w, h, r).into_iter().map(|line| line.into_iter().map(|(x, y)| (w - x, h - y)).collect()).collect(),
    }
}

/// The middle of the ring the numerals are in, and how wide that is.
const RING: f32 = 151.0;
const ACROSS: f32 = 30.0;
/// At the top and bottom they lie on their side in it, and need more.
const LYING: f32 = 36.0;
/// How far from its line there can be ink.
const REACH: f32 = 10.0;

/// The lines of an hour, on the screen. Those at the sides stand along the edge,
/// with their feet down.
fn hour(n: u32) -> Vec<Vec<Point>> {
    let long = [60.0, 54.0, 55.0, 56.0, 57.0, 58.0, 58.0, 56.0, 56.0, 56.0, 54.0, 52.0][n as usize % 12];
    let middle = n as f32 / 12.0 * TAU;
    // Clockwise along the ring and outwards from its middle.
    let place = |along: f32, out: f32| {
        let (turn, r) = (middle + along / RING, RING + out);
        (MID + turn.sin() * r, MID - turn.cos() * r)
    };
    let half = ACROSS / 2.0;
    let mut lines = vec![];
    let mut put = |d: u32, w: f32, h: f32, r: f32, x0: f32| {
        for line in digit(d, w, h, r) {
            let mut bent = vec![];
            for two in line.windows(2) {
                // In short steps, as straight lines bend too.
                let ((ax, ay), (bx, by)) = (two[0], two[1]);
                let steps = ((bx - ax).hypot(by - ay) / 2.0).ceil().max(1.0) as usize;
                bent.extend((0..=steps).map(|i| {
                    let t = i as f32 / steps as f32;
                    let (x, y) = (ax + (bx - ax) * t + x0, ay + (by - ay) * t);
                    match n {
                        12 => place(x - long / 2.0, half - y),
                        1..=4 => place(y - long / 2.0, x - half),
                        5 | 6 => place(long / 2.0 - x, y - LYING + half),
                        _ => place(long / 2.0 - y, half - x),
                    }
                }));
            }
            lines.push(bent);
        }
    };
    match n {
        1 => put(1, ACROSS * 0.55, long, 0.0, ACROSS * 0.3),
        5 | 6 => put(n, long, LYING, 9.0, 0.0),
        8 => put(8, ACROSS, long, 12.0, 0.0),
        10 => {
            put(1, 6.0, long, 0.0, -1.0);
            put(0, 16.0, long, 8.0, 22.5);
        }
        11 => {
            put(1, 6.0, long, 0.0, -1.0);
            put(1, 6.0, long, 0.0, ACROSS - 7.0);
        }
        12 => {
            put(1, 9.0, LYING, 0.0, 0.0);
            put(2, long - 26.0, LYING, 9.0, 26.0);
        }
        _ => put(n, ACROSS, long, 13.0, 0.0),
    }
    lines
}

/// How far each pixel around an hour is from its line, for `gfx::Mark`, and Rust
/// that says where each is. From 12 on.
pub fn contour() -> (Vec<u8>, String) {
    let (mut far, mut list) = (vec![], String::from("[\n"));
    for n in [12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] {
        let lines = hour(n);
        let points = || lines.iter().flatten();
        let edge = |v: f32, by: f32| (v + by).round().clamp(0.0, 360.0) as usize;
        let x0 = edge(points().map(|p| p.0).fold(f32::MAX, f32::min), -REACH);
        let x1 = edge(points().map(|p| p.0).fold(0.0, f32::max), REACH);
        let y0 = edge(points().map(|p| p.1).fold(f32::MAX, f32::min), -REACH);
        let y1 = edge(points().map(|p| p.1).fold(0.0, f32::max), REACH);
        let at = far.len();
        for y in y0..y1 {
            for x in x0..x1 {
                let p = (x as f32 + 0.5, y as f32 + 0.5);
                let near = lines.iter().flat_map(|l| l.windows(2)).map(|two| away(p, two[0], two[1])).fold(f32::MAX, f32::min);
                far.push((near * 16.0).round().min(255.0) as u8);
            }
        }
        list += &format!("    ({x0}, {y0}, Mark {{ w: {}, h: {}, far: ALL.split_at({}).0.split_at({at}).1 }}),\n", x1 - x0, y1 - y0, far.len());
    }
    (far, list + "]\n")
}
