mod heavens;

use gfx::{Burn, Glow, List, Rect, Ring, Tick, W, rgb};

use crate::alarms::{Alarm, DAY, Days, MOST_ALARMS, Set};
use crate::anim::{Step, lerp};
use crate::app::{App, Stays};
use crate::ground::Ground;
use crate::host::{Haptic, Preferences};
use crate::services::Services;
use crate::stage::{self, FAINT, ORANGE, QUIET, Roll, Row, Rows, live};
use crate::text::{DAYS, Str};
use crate::{BLACK, WHITE, assets};

const MINUTE: u32 = 60_000;
/// How many minutes a detent is.
const DETENT: i32 = 5;
/// How long a finger has to stay on it to delete one, and how fast that runs
/// out again.
const HOLD_MS: f32 = 1150.0;
const DRAIN_MS: f32 = 380.0;
/// Until it catches fire, until nothing's left of it, and for how long it can be
/// had back.
const CATCH_MS: u32 = 350;
const BURN_MS: u32 = 1500;
const UNDO_MS: u32 = 4200;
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
    /// Which of `Days::CHOICES`.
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
            Part::Days => self.days = (self.days as i32 + by).clamp(0, Days::CHOICES.len() as i32 - 1) as usize,
        }
    }
}

enum Page {
    List,
    One(usize),
    Set(Draft),
    Snoozed,
    /// It was the one at that place, so many ms ago.
    Deleted(Alarm, usize, u32),
}

pub struct AppMain {
    page: Page,
    rows: Rows,
    heavens: heavens::Heavens,
    roll: Roll,
    /// How long a finger has been on "Delete", of what it takes.
    held: f32,
    /// Someone only tapped it.
    told: bool,
}

fn count(set: &Set) -> usize {
    set.iter().flatten().count()
}

fn keep(set: Set, s: &mut Services) {
    s.prefer(Preferences { alarms: set, ..s.preferences });
}

/// `Rings in 7 h 20 min`
fn rings_in(ms: u32, s: &Services) -> Str<48> {
    let mut out = Str::from("Rings ");
    if ms > DAY {
        out.push("on ");
        out.push(DAYS[((s.week().unwrap_or(0) + ms) / DAY) as usize % 7]);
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
        AppMain { page: Page::List, rows: Rows::new(102, 4), heavens: heavens::Heavens::new(), roll: Roll::new(), held: 0.0, told: false }
    }

    /// What it's about, if that's just one.
    fn alarm(&self, s: &Services) -> Option<Alarm> {
        match &self.page {
            Page::One(i) => s.preferences.alarms.get(*i).copied().flatten(),
            Page::Set(d) => Some(Alarm { minute: d.minute, days: Days::CHOICES[d.days], on: true }),
            _ => None,
        }
    }

    /// Its button says "Delete" then.
    fn deletes(&self, s: &Services) -> bool {
        matches!(self.page, Page::One(_)) && self.alarm(s).is_some_and(|a| !a.on)
    }

    fn delete(&mut self, i: usize, s: &mut Services) {
        let mut set = s.preferences.alarms;
        let Some(alarm) = set[i] else { return };
        set[i..].rotate_left(1);
        set[MOST_ALARMS - 1] = None;
        keep(set, s);
        s.act(Haptic::Bump);
        self.held = 0.0;
        self.page = Page::Deleted(alarm, i, 0);
    }

    fn save(&mut self, d: Draft, s: &mut Services) {
        let mut set = s.preferences.alarms;
        let i = d.of.unwrap_or(count(&set)).min(MOST_ALARMS - 1);
        set[i] = Some(Alarm { minute: d.minute, days: Days::CHOICES[d.days], on: true });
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
        match &mut self.page {
            Page::List => self.rows.turn(by, count(&s.preferences.alarms) + 1, s),
            Page::Set(draft) => {
                draft.turn(by);
                s.act(Haptic::Tick);
            }
            Page::One(_) | Page::Snoozed | Page::Deleted(..) => {}
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        let set = s.preferences.alarms;
        let all = count(&set);
        match self.page {
            Page::List if all == 0 => self.page = Page::Set(Draft::new(None, USUAL)),
            Page::List => match self.rows.tap(y, all + 1) {
                Some(i) if i < all => self.page = Page::One(i),
                Some(_) if all < MOST_ALARMS => self.page = Page::Set(Draft::new(None, USUAL)),
                _ => {}
            },
            Page::One(i) => {
                let Some(Some(alarm)) = set.get(i).copied() else { return self.back(s) };
                match stage::on_button(x, y, &stage::ANSWERS) {
                    Some(stage::RIGHT) => {
                        let mut set = set;
                        set[i] = Some(Alarm { on: !alarm.on, ..alarm });
                        keep(set, s);
                    }
                    Some(_) if alarm.on => self.page = Page::Set(Draft::new(Some(i), alarm)),
                    Some(_) => self.told = true,
                    None => {}
                }
            }
            Page::Set(d @ Draft { part: Part::Hour, .. }) => self.page = Page::Set(Draft { part: Part::Minute, ..d }),
            Page::Set(d @ Draft { part: Part::Minute, .. }) => self.page = Page::Set(Draft { part: Part::Days, ..d }),
            Page::Set(d) => self.save(d, s),
            Page::Deleted(alarm, i, _) => {
                let mut set = set;
                if all < MOST_ALARMS {
                    set[i..].rotate_right(1);
                    set[i] = Some(alarm);
                    keep(set, s);
                    self.page = Page::One(i);
                }
            }
            Page::Snoozed => {
                let Some(answer) = stage::on_button(x, y, &stage::ANSWERS) else { return };
                if answer == stage::RIGHT {
                    s.alarms.stop();
                }
                self.page = Page::List;
            }
        }
    }

    /// A step back, without what's been set since.
    fn back(&mut self, _s: &mut Services) {
        self.page = match self.page {
            Page::Set(d @ Draft { part: Part::Minute, .. }) => Page::Set(Draft { part: Part::Hour, ..d }),
            Page::Set(d @ Draft { part: Part::Days, .. }) => Page::Set(Draft { part: Part::Minute, ..d }),
            Page::Set(Draft { of: Some(i), .. }) => Page::One(i),
            _ => Page::List,
        };
    }

    fn keeps(&self, x: i32, y: i32, s: &Services) -> bool {
        self.deletes(s) && stage::on_button(x, y, &stage::ANSWERS) == Some(stage::LEFT)
    }

    fn ground(&self, s: &Services) -> Option<Ground> {
        if self.held > 0.0 {
            return Some(Ground::Live(warning(self.held)));
        }
        if let Page::Deleted(_, _, since) = self.page {
            return Some(Ground::Live(warning(1.0 - since as f32 / CATCH_MS as f32)));
        }
        self.alarm(s).map(|a| if a.on { Ground::Live(self.heavens.sky()) } else { Ground::Plain(stage::PLAIN) })
    }

    fn list(&mut self, s: &Services) -> Option<(&mut Rows, usize)> {
        matches!(self.page, Page::List).then_some((&mut self.rows, count(&s.preferences.alarms) + 1))
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if matches!(self.page, Page::One(_) | Page::Set(_) | Page::Deleted(..)) { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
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

    fn pictured(&self, _s: &Services) -> bool {
        false
    }

    fn live(&self, l: &mut List, s: &Services) {
        // The sun where it is then, or the moon over a night without one.
        let rings = s.next_alarm().map(|ms| minute_in(ms, s));
        let sky = heavens::Heavens::at(rings.unwrap_or(0));
        live::light(l, sky.shine(), if rings.is_some() { 0.85 } else { 0.5 });
        live::ring(l, 0.0, WHITE, WHITE);
        sky.draw_body(l, BLACK);
        let mut text = Str::<8>::from("Off");
        if let Some(minute) = rings {
            text = Str::new();
            text.hours(minute);
        }
        live::says(l, text.as_str(), WHITE);
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if matches!(self.page, Page::Snoozed) && s.alarms.snoozed(s.now()).is_none() {
            self.page = Page::List;
        }
        let mut moving = self.rows.tick(by);
        if let Some(alarm) = self.alarm(s) {
            moving |= self.heavens.tick(alarm.minute, by) | self.roll.hours(alarm.minute, by);
        }
        let deletes = self.deletes(s);
        let (x, y) = s.finger;
        if deletes && s.held && self.keeps(x, y, s) {
            self.held += by.ms as f32 / HOLD_MS;
            if self.held >= 1.0 && let Page::One(i) = self.page {
                self.delete(i, s);
            }
            return true;
        }
        self.told &= deletes;
        self.held = if deletes { (self.held - by.ms as f32 / DRAIN_MS).max(0.0) } else { 0.0 };
        if let Page::Deleted(_, _, since) = &mut self.page {
            *since += by.ms;
            if *since > UNDO_MS {
                self.page = Page::List;
            }
            return true;
        }
        moving | (self.held > 0.0)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let set = &s.preferences.alarms;
        match &self.page {
            Page::List if count(set) == 0 => {
                stage::icon(l, W / 2, 112, assets::ICONS_38, assets::BELL, WHITE, 32);
                stage::note(l, 168, "No alarms", ["Tap to set one", ""]);
            }
            Page::List => {
                stage::title(l, "Alarms");
                let mut times = [Str::<8>::new(); MOST_ALARMS];
                for (time, alarm) in times.iter_mut().zip(set.iter().flatten()) {
                    time.hours(alarm.minute);
                }
                self.rows.draw(l, count(set) + 1, |i| match set.get(i).copied().flatten() {
                    Some(a) => {
                        let (icon, days) = if a.on { (assets::BELL, a.days.name()) } else { (assets::BELL_OFF, "Off") };
                        Row::new(times[i].as_str()).icon(icon).value(Str::from(days))
                    }
                    None if i < MOST_ALARMS => Row::new("New alarm").icon(assets::PLUS),
                    None => Row::new("That’s the most").icon(assets::PLUS).about(Str::from("Delete one to add another")),
                });
            }
            Page::One(i) => {
                let Some(alarm) = set[*i] else { return };
                if alarm.on {
                    self.heavens.draw(l);
                } else {
                    draw_hold(l, self.held, 0.0);
                }
                stage::line(l, 108, assets::TEXT_16, alarm.days.name(), WHITE, QUIET);
                stage::hours(l, stage::CLOCK_Y, alarm.minute, [if alarm.on { 32 } else { lerp(FAINT as f32, 32.0, self.held) as u32 }; 2], &self.roll);
                stage::LEFT.draw(l, s, "", if alarm.on { "Change" } else { "Delete" }, None);
                if self.held > 0.0 {
                    stage::LEFT.pour(l, s, self.held, RED, "Delete");
                }
                stage::RIGHT.draw(l, s, "", if alarm.on { "Turn off" } else { "Turn on" }, (!alarm.on).then_some(ORANGE));
                let says = match s.week() {
                    _ if !alarm.on && self.told => Str::from("Hold to delete"),
                    _ if !alarm.on => return,
                    _ if !s.can_ring() => Str::from("No speaker, only buzzes"),
                    Some(at) => rings_in(alarm.after(at), s),
                    None => Str::from("Waiting for the time"),
                };
                stage::line(l, 84, assets::TEXT_16, says.as_str(), WHITE, QUIET);
            }
            Page::Set(d) => {
                self.heavens.draw(l);
                let strong = |part| if d.part == part { 32 } else { FAINT };
                stage::hours(l, stage::CLOCK_Y, d.minute, [strong(Part::Hour), strong(Part::Minute)], &self.roll);
                stage::line(l, 108, assets::TEXT_16, part_of_day(d.minute), WHITE, QUIET);
                if d.part == Part::Days {
                    stage::line(l, 231, assets::TEXT_22, Days::CHOICES[d.days].name(), WHITE, 32);
                }
                let says = match d.part {
                    Part::Hour => "Tap to set the minutes",
                    Part::Minute => "Tap to set the days",
                    Part::Days => "Tap to save",
                };
                stage::line(l, if d.part == Part::Days { 262 } else { 231 }, assets::TEXT_16, says, WHITE, QUIET);
            }
            Page::Deleted(alarm, _, since) => {
                let burnt = since.saturating_sub(CATCH_MS) as f32 / (BURN_MS - CATCH_MS) as f32;
                if *since < 420 {
                    draw_hold(l, 1.0, *since as f32 / 420.0);
                }
                if burnt < 1.0 {
                    stage::hours(l, stage::CLOCK_Y, alarm.minute, [32; 2], stage::STILL);
                    if burnt > 0.0 {
                        let edge = lerp(318.0, 30.0, burnt) as i32;
                        l.burn(Rect { x0: 44, y0: 124, x1: 316, y1: 222 }, Burn { edge, wave: (*since * 24) as u16, ground: stage::PLAIN });
                    }
                } else {
                    let seen = ((*since - BURN_MS) as f32 / 200.0).min((UNDO_MS - since.min(&UNDO_MS)) as f32 / 200.0).min(1.0);
                    l.alpha = (l.alpha as f32 * seen) as u8;
                    stage::note(l, 168, "Deleted", ["Tap to undo", ""]);
                }
            }
            Page::Snoozed => {
                stage::icon(l, W / 2, 96, assets::ICONS_38, assets::BELL, WHITE, 32);
                let mut again = Str::<32>::from("Rings again at ");
                again.hours(minute_in(s.alarms.snoozed(s.now()).unwrap_or(0), s));
                stage::note(l, 146, "Snoozed", [again.as_str(), ""]);
                stage::LEFT.draw(l, s, "", "Alarms", None);
                stage::RIGHT.draw(l, s, "", "Stop", Some(ORANGE));
            }
        }
    }
}

const RED: u16 = rgb(0xff453a);

/// What's behind it while it's about to go.
fn warning(t: f32) -> Glow {
    Glow::halo(W / 2, 246, 320, 0x101010, 0x6a1214, t.clamp(0.0, 1.0))
}

/// The marks around it fill up, and fly off at the end.
fn draw_hold(l: &mut List, held: f32, flown: f32) {
    let mut ring = Ring { width: 86, ..Ring::NONE };
    for (i, tick) in ring.ticks.iter_mut().enumerate() {
        let (color, alpha) = if (i as f32) < held * 60.0 { (RED, 32.0) } else { (WHITE, 5.0) };
        *tick = Tick { out: lerp(86.0, 10.0, flown) as u16, long: lerp(112.0, 20.0, flown) as u16, color, alpha: (alpha * (1.0 - flown)) as u8 };
    }
    l.ring(&ring, 32);
}

fn part_of_day(minute: u16) -> &'static str {
    match minute / 60 {
        5..10 => "In the morning",
        10..17 => "During the day",
        17..22 => "In the evening",
        _ => "At night",
    }
}
