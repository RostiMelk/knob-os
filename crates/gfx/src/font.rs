//! Baked fonts: `[glyphs u16][line height u8]`, a record per glyph, then 4-bit
//! coverage. Rows are padded to a byte, the left pixel in the low half.
//! Printable ASCII comes first and is complete, so it's found without searching;
//! the rest is in order.

/// A font in flash.
#[derive(Clone, Copy)]
pub struct Font {
    data: &'static [u8],
}

impl PartialEq for Font {
    fn eq(&self, o: &Font) -> bool {
        core::ptr::eq(self.data, o.data)
    }
}

#[derive(Clone, Copy)]
pub struct Glyph {
    pub code: u16,
    /// Advance in 1/16 px, so words don't drift from their true width.
    pub advance: u16,
    pub w: u8,
    pub h: u8,
    pub x: i8,
    /// Rows from the top of the line.
    pub y: i8,
    pub at: u32,
}

const HEADER: usize = 3;
const RECORD: usize = 12;
const ASCII: core::ops::Range<u32> = 32..127;

/// How dark pixel `x` of a row is, 0..=15.
#[inline(always)]
pub fn level(row: &[u8], x: usize) -> usize {
    (row[x >> 1] >> ((x & 1) * 4) & 15) as usize
}

impl Font {
    pub const fn new(data: &'static [u8]) -> Font {
        Font { data }
    }

    pub fn line_height(&self) -> i32 {
        self.data[2] as i32
    }

    fn count(&self) -> usize {
        u16::from_le_bytes([self.data[0], self.data[1]]) as usize
    }

    fn record(&self, i: usize) -> Glyph {
        let r = &self.data[HEADER + i * RECORD..][..RECORD];
        Glyph {
            code: u16::from_le_bytes([r[0], r[1]]),
            advance: u16::from_le_bytes([r[2], r[3]]),
            w: r[4],
            h: r[5],
            x: r[6] as i8,
            y: r[7] as i8,
            at: u32::from_le_bytes([r[8], r[9], r[10], r[11]]),
        }
    }

    /// Whether there's a glyph for it. Else a question mark is drawn.
    pub fn has(&self, c: char) -> bool {
        c == '?' || self.glyph(c).code != self.glyph('?').code
    }

    #[inline(never)]
    #[cfg_attr(target_arch = "xtensa", unsafe(link_section = ".iram1.draw"))]
    pub fn glyph(&self, c: char) -> Glyph {
        let code = c as u32;
        if ASCII.contains(&code) {
            return self.record((code - ASCII.start) as usize);
        }
        let (mut lo, mut hi) = (ASCII.len(), self.count());
        while lo < hi {
            let mid = (lo + hi) / 2;
            let g = self.record(mid);
            match (g.code as u32).cmp(&code) {
                core::cmp::Ordering::Equal => return g,
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
            }
        }
        self.record((u32::from('?') - ASCII.start) as usize)
    }

    pub fn coverage(&self, g: &Glyph) -> &'static [u8] {
        let from = HEADER + self.count() * RECORD + g.at as usize;
        &self.data[from..from + (g.w as usize).div_ceil(2) * g.h as usize]
    }

    /// How far ink can lean out of its line, at the sides and on top: rings on
    /// capitals do.
    pub const LEAN: i32 = 5;

    pub fn measure(&self, text: &str) -> i32 {
        let sum: i32 = text.chars().map(|c| self.glyph(c).advance as i32).sum();
        (sum + 8) >> 4
    }

    /// Where a character's ink is: from its left and the top of the line.
    pub fn ink(&self, c: char) -> crate::Rect {
        let g = self.glyph(c);
        crate::Rect::sized(g.x as i32, g.y as i32, g.w as i32, g.h as i32)
    }
}

/// A character for `pack`.
#[cfg(not(target_arch = "xtensa"))]
pub struct Drawn {
    pub code: char,
    /// In 1/16 px.
    pub advance: u16,
    pub w: usize,
    pub h: usize,
    pub x: i32,
    pub y: i32,
    /// Row by row, 0..=255.
    pub coverage: Vec<u8>,
}

/// Makes the file a `Font` reads. ASCII that isn't there is left blank.
#[cfg(not(target_arch = "xtensa"))]
pub fn pack(line: i32, mut drawn: Vec<Drawn>) -> Vec<u8> {
    drawn.extend(ASCII.filter_map(char::from_u32).filter(|c| !drawn.iter().any(|g| g.code == *c)).map(|code| {
        Drawn { code, advance: 0, w: 0, h: 0, x: 0, y: 0, coverage: vec![] }
    }).collect::<Vec<_>>());
    drawn.sort_by_key(|g| g.code);
    let mut out = (drawn.len() as u16).to_le_bytes().to_vec();
    out.push(u8::try_from(line).unwrap());
    let mut at = 0u32;
    for g in &drawn {
        let (right, bottom) = (g.x + g.w as i32, g.y + g.h as i32);
        let fits = g.x.min(g.y) >= -Font::LEAN && right <= (g.advance as i32 >> 4) + Font::LEAN && bottom <= line;
        assert!(fits, "{:?} would be cut off", g.code);
        out.extend(u16::try_from(g.code as u32).unwrap().to_le_bytes());
        out.extend(g.advance.to_le_bytes());
        out.extend([g.w as u8, g.h as u8, g.x as i8 as u8, g.y as i8 as u8]);
        out.extend(at.to_le_bytes());
        at += (g.w.div_ceil(2) * g.h) as u32;
    }
    for row in drawn.iter().flat_map(|g| g.coverage.chunks(g.w.max(1))) {
        for pair in row.chunks(2) {
            let half = |v: Option<&u8>| (v.copied().unwrap_or(0) as u32 * 15 + 127) / 255;
            out.push((half(pair.first()) | half(pair.get(1)) << 4) as u8);
        }
    }
    // The kernel reads whole words.
    out.extend([0; 8]);
    out
}
