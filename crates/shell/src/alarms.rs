//! When the alarms ring.

const MINUTE: u32 = 60_000;
pub const DAY: u32 = 24 * 60 * MINUTE;
pub const WEEK: u32 = 7 * DAY;

pub const MOST_ALARMS: usize = 4;

/// A clock that's set further ahead than this was wrong before, and what lies
/// in between never happened. Summer time takes an hour.
const LEAP: u32 = 65 * MINUTE;
/// When summer time ends the same hour comes twice.
const AGAIN: u32 = 90 * MINUTE;
const SNOOZE: u32 = 9 * MINUTE;

/// The days of the week it rings on, Monday first. None of them is the first
/// time it can, and then not again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Days(u8);

impl Days {
    pub const ONCE: Days = Days(0);
    pub const WEEKDAYS: Days = Days(0b001_1111);
    pub const WEEKENDS: Days = Days(0b110_0000);
    pub const DAILY: Days = Days(0b111_1111);
    pub const CHOICES: [Days; 4] = [Days::ONCE, Days::WEEKDAYS, Days::WEEKENDS, Days::DAILY];

    pub const fn from_bits(bits: u8) -> Days {
        Days(bits & Days::DAILY.0)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    fn has(self, day: u32) -> bool {
        self == Days::ONCE || self.0 >> day & 1 == 1
    }

    pub fn name(self) -> &'static str {
        match self {
            Days::ONCE => "Once",
            Days::WEEKDAYS => "Weekdays",
            Days::WEEKENDS => "Weekends",
            Days::DAILY => "Every day",
            _ => "Some days",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Alarm {
    /// Of the day.
    pub minute: u16,
    pub days: Days,
    pub on: bool,
}

impl Alarm {
    /// How long until it rings, `at` ms into the week. If that's now, it's the
    /// next time.
    pub fn after(&self, at: u32) -> u32 {
        (0..7)
            .filter(|day| self.days.has(*day))
            .map(|day| (day * DAY + self.minute as u32 * MINUTE + WEEK - at - 1) % WEEK + 1)
            .min()
            .unwrap_or(WEEK)
    }
}

pub type Set = [Option<Alarm>; MOST_ALARMS];

/// What it takes to not miss one, nor ring it twice.
pub struct Alarms {
    /// How far into the week it was, last time anyone looked.
    looked: Option<u32>,
    /// The minute of the last one, and when that was.
    last: Option<(u16, u32)>,
    /// Until when.
    snoozed: Option<u32>,
}

impl Alarms {
    pub const fn new() -> Alarms {
        Alarms { looked: None, last: None, snoozed: None }
    }

    /// Whether one of them has to ring now, `at` ms into the week.
    pub(crate) fn due(&mut self, at: Option<u32>, now: u32, set: &mut Set) -> bool {
        let mut rings = false;
        if self.snoozed(now) == Some(0) {
            self.snoozed = None;
            rings = true;
        }
        let Some(at) = at else { return rings };
        let was = self.looked.replace(at).unwrap_or(at);
        let passed = (at + WEEK - was) % WEEK;
        if passed > LEAP {
            return rings;
        }
        for alarm in set.iter_mut().flatten().filter(|a| a.on) {
            if alarm.after(was) > passed || self.last.is_some_and(|(m, t)| m == alarm.minute && now.wrapping_sub(t) < AGAIN) {
                continue;
            }
            alarm.on = alarm.days != Days::ONCE;
            self.last = Some((alarm.minute, now));
            // It's the same one, or as good as.
            self.snoozed = None;
            rings = true;
        }
        rings
    }

    pub(crate) fn snooze(&mut self, now: u32) {
        self.snoozed = Some(now.wrapping_add(SNOOZE));
    }

    /// How long until it rings again, if someone snoozed it.
    pub fn snoozed(&self, now: u32) -> Option<u32> {
        self.snoozed.map(|until| (until.wrapping_sub(now) as i32).max(0) as u32)
    }

    pub fn stop(&mut self) {
        self.snoozed = None;
    }
}

/// How long until the next of them rings.
pub fn next(set: &Set, at: u32) -> Option<u32> {
    set.iter().flatten().filter(|a| a.on).map(|a| a.after(at)).min()
}
