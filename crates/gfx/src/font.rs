//! Baked fonts: 4-bit coverage per pixel, rows padded to a byte. Layout is
//! in the header of `crates/bake`, which writes them.

/// A font in flash: `[count u16][ascent u8][line u8]`, then `count` glyph
/// records sorted by code point, then the coverage.
#[derive(Clone, Copy)]
pub struct Font {
    data: &'static [u8],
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

const RECORD: usize = 12;

impl Font {
    pub const fn new(data: &'static [u8]) -> Font {
        Font { data }
    }

    pub fn line_height(&self) -> i32 {
        self.data[3] as i32
    }

    pub fn ascent(&self) -> i32 {
        self.data[2] as i32
    }

    fn count(&self) -> usize {
        u16::from_le_bytes([self.data[0], self.data[1]]) as usize
    }

    fn record(&self, i: usize) -> Glyph {
        let r = &self.data[4 + i * RECORD..][..RECORD];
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

    pub fn glyph(&self, c: char) -> Glyph {
        // Fonts carry all of printable ASCII first, so those need no search.
        let code = c as u32;
        if (32..127).contains(&code) {
            return self.record(code as usize - 32);
        }
        let (mut lo, mut hi) = (95, self.count());
        while lo < hi {
            let mid = (lo + hi) / 2;
            let g = self.record(mid);
            match (g.code as u32).cmp(&code) {
                core::cmp::Ordering::Equal => return g,
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
            }
        }
        self.record('?' as usize - 32)
    }

    pub fn coverage(&self, g: &Glyph) -> &'static [u8] {
        let from = 4 + self.count() * RECORD + g.at as usize;
        &self.data[from..from + (g.w as usize).div_ceil(2) * g.h as usize]
    }

    /// How far ink can lean out of its line, at the sides and on top: rings on
    /// capitals do.
    pub const LEAN: i32 = 5;

    /// Width in pixels.
    pub fn measure(&self, text: &str) -> i32 {
        let sum: i32 = text.chars().map(|c| self.glyph(c).advance as i32).sum();
        (sum + 8) >> 4
    }

    /// Where a character's ink is: from its left and the top of the line.
    pub fn ink(&self, c: char) -> crate::Rect {
        let g = self.glyph(c);
        crate::Rect::sized(g.x as i32, g.y as i32, g.w as i32, g.h as i32)
    }

    pub fn id(&self) -> usize {
        self.data.as_ptr() as usize
    }
}
