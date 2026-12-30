//! What time it is somewhere, and roughly where that is. The list comes from the
//! IANA time zone database; `crates/bake` writes it.

/// Where a knob is until a phone says otherwise.
pub const HOME: &str = "Europe/Oslo";

const ZONES: &str = include_str!("zones.txt");
const DAY: i64 = 86_400;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Zone {
    /// Degrees north and east.
    pub place: (f32, f32),
    /// Seconds ahead of universal time.
    plain: i32,
    /// The same in summer, and when that starts and ends.
    summer: Option<(i32, Change, Change)>,
}

/// The `week`th such weekday of a month, the 5th being its last. `time` is in
/// seconds after midnight, by the clock as it was until then.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Change {
    month: u8,
    week: u8,
    /// 0 is Sunday.
    weekday: u8,
    time: i32,
}

pub fn find(name: &str) -> Option<Zone> {
    let about = ZONES.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '))?;
    if let Some(other) = about.strip_prefix('=') {
        return find(other);
    }
    let mut words = about.splitn(3, ' ');
    let place = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
    let (plain, summer) = rule(words.next()?)?;
    Some(Zone { place, plain, summer })
}

/// `CET-1CEST,M3.5.0,M10.5.0/3`, as POSIX has it.
fn rule(s: &str) -> Option<(i32, Option<(i32, Change, Change)>)> {
    let mut parts = s.split(',');
    let names = parts.next()?;
    let (plain, rest) = ahead(after_name(names)?)?;
    if rest.is_empty() {
        return Some((plain, None));
    }
    let after = after_name(rest)?;
    let summer = if after.is_empty() { plain + 3600 } else { ahead(after)?.0 };
    Some((plain, Some((summer, change(parts.next()?)?, change(parts.next()?)?))))
}

fn after_name(s: &str) -> Option<&str> {
    match s.strip_prefix('<') {
        Some(rest) => rest.split_once('>').map(|(_, rest)| rest),
        None => Some(s.trim_start_matches(|c: char| c.is_ascii_alphabetic())),
    }
}

/// `-5:30` is ahead of universal time, for historical reasons.
fn ahead(s: &str) -> Option<(i32, &str)> {
    let end = s.find(|c: char| !matches!(c, '0'..='9' | ':' | '+' | '-')).unwrap_or(s.len());
    Some((-seconds(&s[..end])?, &s[end..]))
}

/// `-1`, `5:30` or `24`, in hours.
fn seconds(s: &str) -> Option<i32> {
    let (sign, s) = match s.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, s.trim_start_matches('+')),
    };
    let mut unit = 3600;
    let mut sum = 0;
    for part in s.split(':') {
        sum += part.parse::<i32>().ok()? * unit;
        unit /= 60;
    }
    Some(sign * sum)
}

fn change(s: &str) -> Option<Change> {
    let (day, time) = s.split_once('/').unwrap_or((s, "2"));
    let mut n = day.strip_prefix('M')?.split('.').map(|n| n.parse::<u8>().ok());
    Some(Change { month: n.next()??, week: n.next()??, weekday: n.next()??, time: seconds(time)? })
}

impl Change {
    /// Seconds since 1970, by the clock on the wall.
    fn at(&self, year: i32) -> i64 {
        let first = days(year, self.month, 1);
        let ahead = (self.weekday as i64 - (first + 4)).rem_euclid(7);
        let mut day = first + ahead + (self.week as i64 - 1) * 7;
        let next = if self.month == 12 { days(year + 1, 1, 1) } else { days(year, self.month + 1, 1) };
        while day >= next {
            day -= 7;
        }
        day * DAY + self.time as i64
    }
}

impl Zone {
    /// How many seconds the clocks here are ahead at `utc`, in seconds since 1970.
    pub fn ahead(&self, utc: i64) -> i32 {
        let Some((summer, starts, ends)) = self.summer else { return self.plain };
        let year = Date::of((utc + self.plain as i64).div_euclid(DAY)).year;
        let (from, to) = (starts.at(year) - self.plain as i64, ends.at(year) - summer as i64);
        // South of the equator it's the winter that's inside of a year.
        let is = if from < to { (from..to).contains(&utc) } else { !(to..from).contains(&utc) };
        if is { summer } else { self.plain }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    /// 0 is Monday.
    pub weekday: u8,
}

// Both by Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms". A year
// starts in March there, so that a leap day is its last.

/// Since 1970.
pub fn days(year: i32, month: u8, day: u8) -> i64 {
    let year = if month <= 2 { year - 1 } else { year } as i64;
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month as i64 + 9) % 12) + 2) / 5 + day as i64 - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

impl Date {
    /// `days` since 1970.
    pub fn of(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let of_era = z.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let m = (5 * of_year + 2) / 153;
        let month = (if m < 10 { m + 3 } else { m - 9 }) as u8;
        Date {
            year: (year + era * 400) as i32 + (month <= 2) as i32,
            month,
            day: (of_year - (153 * m + 2) / 5 + 1) as u8,
            weekday: (days + 3).rem_euclid(7) as u8,
        }
    }
}

/// `2026-12-30T18:04:59.123Z`, in seconds since 1970.
pub fn moment(text: &str) -> Option<i64> {
    let part = |range: core::ops::Range<usize>| text.get(range)?.parse::<u8>().ok();
    let day = days(text.get(..4)?.parse().ok()?, part(5..7)?, part(8..10)?);
    Some(((day * 24 + part(11..13)? as i64) * 60 + part(14..16)? as i64) * 60 + part(17..19)? as i64)
}
