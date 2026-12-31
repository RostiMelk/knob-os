use gfx::Font;

/// Text that needs no heap, up to 255 bytes of it. What doesn't fit is dropped,
/// whole characters only.
#[derive(Clone, Copy, PartialEq)]
pub struct Str<const N: usize> {
    bytes: [u8; N],
    len: u8,
}

impl<const N: usize> Str<N> {
    pub const fn new() -> Str<N> {
        const { assert!(N < 256) };
        Str { bytes: [0; N], len: 0 }
    }

    pub fn from(s: &str) -> Str<N> {
        let mut out = Str::new();
        out.push(s);
        out
    }

    /// The words that fit, and an ellipsis if that isn't all of them.
    pub fn cut(s: &str) -> Str<N> {
        if s.len() <= N {
            return Str::from(s);
        }
        let mut n = N - "…".len();
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        let words = &s[..n];
        let mut out = Str::from(words.rsplit_once(' ').map_or(words, |(all, _)| all));
        out.push("…");
        out
    }

    pub fn as_str(&self) -> &str {
        // Only `push` writes, and it copies whole characters.
        unsafe { core::str::from_utf8_unchecked(&self.bytes[..self.len as usize]) }
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push(&mut self, s: &str) {
        let len = self.len as usize;
        let mut n = s.len().min(N - len);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        self.bytes[len..len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len = (len + n) as u8;
    }

    pub fn number(&mut self, v: u32) {
        if v >= 10 {
            self.number(v / 10);
        }
        self.push(DIGITS[(v % 10) as usize]);
    }

    /// `40%`
    pub fn percent(v: u8) -> Str<N> {
        let mut out = Str::new();
        out.number(v as u32);
        out.push("%");
        out
    }

    pub fn signed(&mut self, v: i32) {
        if v < 0 {
            self.push("-");
        }
        self.number(v.unsigned_abs());
    }

    /// How long before `today` that was, both in days since 1970.
    pub fn ago(&mut self, date: u32, today: u32) {
        let days = today.saturating_sub(date);
        let (n, unit) = match days {
            0 => return self.push("Today"),
            1 => return self.push("Yesterday"),
            2..7 => return self.push(DAYS[(date as usize + 3) % 7]),
            7..14 => return self.push("Last week"),
            14..60 => (days / 7, " weeks ago"),
            60..730 => (days / 30, " months ago"),
            _ => (days / 365, " years ago"),
        };
        self.number(n);
        self.push(unit);
    }

    /// `09:05`, from the minute of the day.
    pub fn hours(&mut self, minute: u16) {
        if minute < 600 {
            self.push("0");
        }
        self.clock(minute as u32);
    }

    /// `9:05`
    pub fn clock(&mut self, seconds: u32) {
        self.number(seconds / 60);
        self.push(COLON);
        self.push(DIGITS[(seconds % 60 / 10) as usize]);
        self.push(DIGITS[(seconds % 10) as usize]);
    }
}

/// The one for times, which is as high as the digits. A normal one hangs low.
const COLON: &str = "∶";
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// Without what there are no letters for, such as emoji, if that leaves some.
fn legible(font: &Font, text: &str) -> Option<Str<96>> {
    if text.is_ascii() || text.chars().all(|c| font.has(c)) {
        return None;
    }
    let mut out = Str::new();
    for c in text.chars().filter(|c| font.has(*c)) {
        if c != ' ' || !matches!(out.as_str().chars().last(), None | Some(' ')) {
            out.push(c.encode_utf8(&mut [0; 4]));
        }
    }
    (!out.as_str().trim_end().is_empty()).then_some(out)
}

/// Broken at spaces into lines of up to `width` px.
pub fn wrap<'a>(font: Font, text: &'a str, width: i32) -> impl Iterator<Item = &'a str> {
    let mut rest = text;
    core::iter::from_fn(move || {
        let mut end = 0;
        for at in rest.match_indices(' ').map(|(at, _)| at).chain([rest.len()]) {
            if end > 0 && font.measure(&rest[..at]) > width {
                break;
            }
            end = at;
        }
        let (line, more) = rest.split_at(end);
        rest = more.trim_start();
        (!line.is_empty()).then_some(line)
    })
}

/// Cut to `width` px with an ellipsis if it's longer.
pub fn fit(font: &Font, text: &str, width: i32) -> Str<64> {
    let legible = legible(font, text);
    let text = legible.as_ref().map_or(text, |t| t.as_str().trim_end());
    if font.measure(text) <= width {
        return Str::from(text);
    }
    let room = width - font.measure("…");
    let mut end = 0;
    for (i, c) in text.char_indices() {
        let next = i + c.len_utf8();
        if font.measure(&text[..next]) > room {
            break;
        }
        end = next;
    }
    let mut out = Str::from(text[..end].trim_end());
    out.push("…");
    out
}
