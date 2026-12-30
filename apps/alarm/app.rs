use gfx::{List, W};

use crate::alarms::{Alarm, DAY, Days, MOST_ALARMS, Set};
use crate::anim::{Spring, Step};
use crate::app::{App, Stays};
use crate::host::{Haptic, Preferences};
use crate::services::Services;
use crate::stage::{self, End, FAINT, ORANGE, QUIET, Row, Rows};
use crate::text::Str;
use crate::touch::Swipe;
use crate::{WHITE, assets};

const MINUTE: u32 = 60_000;
/// How many minutes a detent is.
const DETENT: i32 = 5;
const USUAL: Alarm = Alarm { minute: 7 * 60, days: Days::ONCE, on: true };

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Hour,
    Minute,
    Days,
}

/// An alarm someone is setting. Nothing counts until they're through.
#[derive(Clone, Copy)]
struct Draft {
    /// Which one it was before, unless it's new.
    of: Option<usize>,
    part: Part,
    minute: u16,
    /// Which of `Days::CHOICES`. The one after those is never.
    days: usize,
}

impl Draft {
    fn new(of: Option<usize>, from: Alarm) -> Draft {
        let days = Days::CHOICES.iter().position(|d| *d == from.days).unwrap_or(0);
        Draft { of, part: Part::Hour, minute: from.minute, days }
    }

    fn turn(&mut self, by: i32) {
        let (hour, minute) = (self.minute as i32 / 60, self.minute as i32 % 60);
        match self.part {
            Part::Hour => self.minute = ((hour + by).rem_euclid(24) * 60 + minute) as u16,
            Part::Minute => self.minute = (hour * 60 + (minute / DETENT * DETENT + by * DETENT).rem_euclid(60)) as u16,
            Part::Days => {
                let most = Days::CHOICES.len() as i32 - self.of.is_none() as i32;
                self.days = (self.days as i32 + by).clamp(0, most) as usize;
            }
        }
    }
}

enum Page {
    List,
    One(usize),
    Set(Draft),
    Snoozed,
}

pub struct AppMain {
    page: Page,
    rows: Rows,
    /// How many of the sixty marks are lit.
    lit: Spring,
}

fn count(set: &Set) -> usize {
    set.iter().flatten().count()
}

fn keep(set: Set, s: &mut Services) {
    s.prefer(Preferences { alarms: set, ..s.preferences });
}

/// `Rings in 7 h 20 min`
fn rings_in(ms: u32, s: &Services) -> Str<48> {
    const NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let mut out = Str::from("Rings ");
    if ms > DAY {
        out.push("on ");
        out.push(NAMES[((s.week().unwrap_or(0) + ms) / DAY) as usize % 7]);
        return out;
    }
    let minutes = ms.div_ceil(MINUTE);
    out.push("in ");
    if minutes >= 60 {
        out.number(minutes / 60);
        out.push(" h ");
    }
    if minutes % 60 > 0 || minutes == 0 {
        out.number(minutes % 60);
        out.push(" min");
    }
    out
}

/// The time it is in `ms`, as the minute of the day.
fn minute_in(ms: u32, s: &Services) -> u16 {
    ((s.time().unwrap_or(0) + ms) % DAY / MINUTE) as u16
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { page: Page::List, rows: Rows::new(102, 4), lit: Spring::new(0.0, 24.0) }
    }

    /// A step back, without what's been set since.
    fn back(&mut self) {
        self.page = match self.page {
            Page::Set(d @ Draft { part: Part::Minute, .. }) => Page::Set(Draft { part: Part::Hour, ..d }),
            Page::Set(d @ Draft { part: Part::Days, .. }) => Page::Set(Draft { part: Part::Minute, ..d }),
            Page::Set(Draft { of: Some(i), .. }) => Page::One(i),
            _ => Page::List,
        };
    }

    fn save(&mut self, d: Draft, s: &mut Services) {
        let mut set = s.preferences.alarms;
        let i = d.of.unwrap_or(count(&set)).min(MOST_ALARMS - 1);
        let Some(&days) = Days::CHOICES.get(d.days) else {
            set[i..].rotate_left(1);
            set[MOST_ALARMS - 1] = None;
            self.page = Page::List;
            return keep(set, s);
        };
        set[i] = Some(Alarm { minute: d.minute, days, on: true });
        self.page = Page::One(i);
        self.rows.jump(i);
        keep(set, s);
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, s: &mut Services) {
        self.page = if s.alarms.snoozed(s.now()).is_some() { Page::Snoozed } else { Page::List };
        self.rows.jump(0);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        let all = count(&s.preferences.alarms);
        match &mut self.page {
            Page::List => self.rows.turn(by, (all + 1).min(MOST_ALARMS), s),
            Page::One(i) => {
                let to = (*i as i32 + by).clamp(0, all.max(1) as i32 - 1) as usize;
                if to != *i {
                    *i = to;
                    self.rows.jump(to);
                    s.act(Haptic::Tick);
                }
            }
            Page::Set(draft) => {
                draft.turn(by);
                s.act(Haptic::Tick);
            }
            Page::Snoozed => {}
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let set = s.preferences.alarms;
        let all = count(&set);
        match self.page {
            Page::List if all == 0 => self.page = Page::Set(Draft::new(None, USUAL)),
            Page::List => match self.rows.tap(y, (all + 1).min(MOST_ALARMS)) {
                Some(i) if i < all => self.page = Page::One(i),
                Some(_) => self.page = Page::Set(Draft::new(None, USUAL)),
                None => {}
            },
            Page::One(i) => {
                let Some(Some(alarm)) = set.get(i).copied() else { return self.back() };
                match stage::on_button(x, y, &stage::ANSWERS) {
                    Some(stage::RIGHT) => {
                        let mut set = set;
                        set[i] = Some(Alarm { on: !alarm.on, ..alarm });
                        keep(set, s);
                    }
                    Some(_) => self.page = Page::Set(Draft::new(Some(i), alarm)),
                    None => {}
                }
            }
            Page::Set(d @ Draft { part: Part::Hour, .. }) => self.page = Page::Set(Draft { part: Part::Minute, ..d }),
            Page::Set(d @ Draft { part: Part::Minute, .. }) => self.page = Page::Set(Draft { part: Part::Days, ..d }),
            Page::Set(d) => self.save(d, s),
            Page::Snoozed => {
                let Some(answer) = stage::on_button(x, y, &stage::ANSWERS) else { return };
                if answer == stage::RIGHT {
                    s.alarms.stop();
                }
                self.page = Page::List;
            }
        }
    }

    fn swipe(&mut self, to: Swipe, _s: &mut Services) {
        if to == Swipe::Right {
            self.back();
        }
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if matches!(self.page, Page::One(_) | Page::Set(_)) { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn stays(&self, _s: &Services) -> Stays {
        if matches!(self.page, Page::Set(_)) { Stays::Long } else { Stays::Briefly }
    }

    fn status(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if let Some(ms) = s.next_alarm().filter(|ms| *ms <= DAY) {
            out.push(if s.alarms.snoozed(s.now()).is_some() { "Snoozed, " } else { "Next at " });
            out.hours(minute_in(ms, s));
        }
        out
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if matches!(self.page, Page::Snoozed) && s.alarms.snoozed(s.now()).is_none() {
            self.page = Page::List;
        }
        self.lit.to = match &self.page {
            // What's left of a day until it rings.
            Page::One(i) => {
                let alarm = s.preferences.alarms[*i].filter(|a| a.on);
                let left = alarm.zip(s.week()).map_or(0, |(a, at)| a.after(at).min(DAY));
                (left / (DAY / 480)) as f32 / 8.0
            }
            Page::Set(Draft { part: Part::Hour, minute, .. }) => (minute / 60) as f32 * 2.5,
            Page::Set(Draft { minute, .. }) => (minute % 60) as f32,
            _ => 0.0,
        };
        if (self.lit.to - self.lit.at).abs() <= 0.25 {
            self.lit.jump(self.lit.to);
        }
        self.lit.step(by) | self.rows.tick(by)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let set = &s.preferences.alarms;
        match &self.page {
            Page::List if count(set) == 0 => {
                stage::icon(l, W / 2, 112, assets::ICONS_38, assets::BELL, WHITE, 32);
                stage::note(l, 168, "No alarms", ["Tap to set one", ""]);
            }
            Page::List => {
                stage::line(l, 46, assets::TEXT_22, "Alarms", WHITE, 32);
                let mut times = [Str::<8>::new(); MOST_ALARMS];
                for (time, alarm) in times.iter_mut().zip(set.iter().flatten()) {
                    time.hours(alarm.minute);
                }
                self.rows.draw(l, (count(set) + 1).min(MOST_ALARMS), |i| match set[i] {
                    Some(a) => Row {
                        icon: if a.on { assets::BELL } else { assets::BELL_OFF },
                        name: times[i].as_str(),
                        end: End::Value(Str::from(if a.on { a.days.name() } else { "Off" })),
                    },
                    None => Row { icon: assets::PLUS, name: "New alarm", end: End::Value(Str::new()) },
                });
            }
            Page::One(i) => {
                let Some(alarm) = set[*i] else { return };
                stage::ticks(l, self.lit.at, ORANGE, 32);
                stage::line(l, 108, assets::TEXT_16, alarm.days.name(), WHITE, QUIET);
                stage::hours(l, stage::CLOCK_Y, alarm.minute, [if alarm.on { 32 } else { FAINT }; 2]);
                stage::LEFT.draw(l, "", "Change", None);
                stage::RIGHT.draw(l, "", if alarm.on { "Turn off" } else { "Turn on" }, (!alarm.on).then_some(ORANGE));
                let says = match s.week() {
                    _ if !alarm.on => return,
                    _ if !s.can_ring() => Str::from("No speaker, only buzzes"),
                    Some(at) => rings_in(alarm.after(at), s),
                    None => Str::from("Waiting for the time"),
                };
                stage::line(l, 284, assets::TEXT_16, says.as_str(), WHITE, QUIET);
            }
            Page::Set(d) => {
                stage::ticks(l, self.lit.at, ORANGE, 32);
                let strong = |part| if d.part == part { 32 } else { FAINT };
                stage::hours(l, stage::CLOCK_Y, d.minute, [strong(Part::Hour), strong(Part::Minute)]);
                let days = Days::CHOICES.get(d.days);
                if d.part == Part::Days {
                    stage::line(l, 231, assets::TEXT_22, days.map_or("Never", |d| d.name()), WHITE, 32);
                }
                let says = match d.part {
                    Part::Hour => "Tap to set the minutes",
                    Part::Minute => "Tap to set the days",
                    Part::Days if days.is_none() => "Tap to delete it",
                    Part::Days => "Tap when it's right",
                };
                stage::line(l, if d.part == Part::Days { 262 } else { 231 }, assets::TEXT_16, says, WHITE, QUIET);
            }
            Page::Snoozed => {
                stage::icon(l, W / 2, 96, assets::ICONS_38, assets::BELL, WHITE, 32);
                let mut again = Str::<32>::from("Rings again at ");
                again.hours(minute_in(s.alarms.snoozed(s.now()).unwrap_or(0), s));
                stage::note(l, 146, "Snoozed", [again.as_str(), ""]);
                stage::LEFT.draw(l, "", "Alarms", None);
                stage::RIGHT.draw(l, "", "Stop", Some(ORANGE));
            }
        }
    }
}
