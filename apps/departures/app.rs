mod way;

use gfx::{Align, List, W, rgb};

use crate::alarms::DAY;
use crate::anim::Step;
use crate::app::{App, Stays};
use crate::ground::Ground;
use crate::host::{Action, Event, MAX_LEAVING, MAX_NEXT, MAX_STOPS};
use crate::services::Services;
use crate::stage::{self, NOTE_Y, QUIET, Roll, Row, Rows, live};
use crate::text::{Str, fit};
use crate::{WHITE, assets};

const MINUTE: u32 = 60_000;
/// How long a timetable is good for while someone looks at it.
const FRESH_MS: u32 = 30_000;
/// And while the clock shows the next one: they say when several leave.
const GLANCED_MS: u32 = 4 * MINUTE;
/// What they said then may have changed since.
const OLD_MS: u32 = 5 * MINUTE;
const PAPER: stage::Paper = stage::Paper { card: rgb(0xFFEBCB), ink: rgb(0x4A2A05), around: rgb(0x1A1206) };
const PILL_Y: i32 = 46;

#[derive(Clone, Copy)]
struct Line {
    name: Str<8>,
    to: Str<40>,
    color: u16,
    ink: u16,
    /// Milliseconds since midnight, the soonest first.
    at: [Option<u32>; MAX_NEXT],
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    List,
    /// One line, for as long as they wait for it.
    One,
    Stops,
    /// For a phone to add stops, or take them away.
    Scan,
}

pub struct AppMain {
    page: Page,
    stops: [Str<32>; MAX_STOPS],
    count: usize,
    /// Which of them it's about.
    stop: usize,
    /// The one they wait for.
    line: Line,
    lines: [Line; MAX_LEAVING],
    known: usize,
    /// Nobody could say, last time.
    lost: bool,
    /// When it asked last.
    asked: Option<u32>,
    rows: Rows,
    places: Rows,
    way: way::Way,
    roll: Roll,
}

/// How long until then, unless it has been.
fn left(at: u32, now: u32) -> Option<u32> {
    // Nothing is known half a day ahead.
    Some((at + DAY - now) % DAY).filter(|left| *left < DAY / 2)
}

impl Line {
    const NONE: Line = Line { name: Str::new(), to: Str::new(), color: 0, ink: 0, at: [None; MAX_NEXT] };

    /// When they leave from now on.
    fn next(&self, now: u32) -> impl Iterator<Item = (u32, u32)> {
        self.at.into_iter().flatten().filter_map(move |at| Some((at, left(at, now)?)))
    }
}

/// `4 min`, `Now` or, further ahead, `19:42`.
fn soon(at: u32, left: u32) -> Str<48> {
    let mut out = Str::new();
    match left / MINUTE {
        0 => out.push("Now"),
        minutes @ 1..60 => {
            out.number(minutes);
            out.push(" min");
        }
        _ => out.hours((at / MINUTE) as u16),
    }
    out
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            page: Page::List,
            stops: [Str::new(); MAX_STOPS],
            count: 0,
            stop: 0,
            line: Line::NONE,
            lines: [Line::NONE; MAX_LEAVING],
            known: 0,
            lost: false,
            asked: None,
            rows: Rows::new(102, 4),
            places: Rows::new(102, 4),
            way: way::Way::new(),
            roll: Roll::new(),
        }
    }

    /// The soonest first, whichever line that is. Those at the same time stay in
    /// the order they came in.
    fn sort(&mut self, now: u32) {
        let when = |l: &Line| l.next(now).next().map_or(u32::MAX, |(_, left)| left);
        for i in 1..self.known {
            for j in (1..=i).rev() {
                if when(&self.lines[j - 1]) <= when(&self.lines[j]) {
                    break;
                }
                self.lines.swap(j - 1, j);
            }
        }
    }

    /// Those that something still leaves on.
    fn lines(&self, s: &Services) -> impl Iterator<Item = &Line> {
        let now = s.time();
        self.lines[..self.known].iter().filter(move |l| now.is_some_and(|now| l.next(now).next().is_some()))
    }

    /// The next of all of them, and how long until then.
    fn soonest(&self, s: &Services) -> Option<(&Line, u32, u32)> {
        let now = s.time().filter(|_| self.asked.is_some_and(|t| s.now().wrapping_sub(t) < OLD_MS))?;
        self.lines(s).filter_map(|l| l.next(now).next().map(|(at, left)| (l, at, left))).min_by_key(|(.., left)| *left)
    }

    /// Unless it did in the last `every` ms.
    fn ask(&mut self, every: u32, s: &mut Services) {
        let now = s.now();
        if self.count > 0 && self.asked.is_none_or(|t| now.wrapping_sub(t) > every) {
            self.asked = Some(now);
            s.act(Action::Leaving(self.stop as u8));
        }
    }

    /// Which of those they wait for. Others come and go around it.
    fn place(&self, s: &Services) -> Option<usize> {
        self.lines(s).position(|l| l.name == self.line.name && l.to == self.line.to)
    }

    fn change(&mut self, to: usize) {
        (self.stop, self.known, self.asked, self.lost) = (to, 0, None, false);
        self.rows.jump(0);
        self.page = Page::List;
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, _s: &mut Services) {
        match *e {
            Event::Stops(names) => {
                let more = self.count > 0 && names.len() > self.count;
                let on = self.stops[self.stop];
                self.count = names.len().min(MAX_STOPS);
                self.stops.iter_mut().zip(names).for_each(|(to, name)| *to = Str::from(name));
                let still = self.stops[..self.count].iter().position(|name| *name == on);
                match still {
                    _ if self.page == Page::Scan && self.count > 0 && !more => self.change(still.unwrap_or(0)),
                    // The one they just added is what they want to see.
                    _ if self.page == Page::Scan && more => self.change(self.count - 1),
                    Some(i) => self.stop = i,
                    None => self.change(0),
                }
                if self.count == 0 {
                    self.page = Page::Scan;
                }
            }
            Event::Leaving(stop, all) if stop as usize == self.stop => {
                self.lost = all.is_none();
                let Some(all) = all else { return };
                self.known = all.len().min(MAX_LEAVING);
                for (to, l) in self.lines.iter_mut().zip(all) {
                    *to = Line { name: Str::from(l.line), to: Str::from(l.to), color: l.color, ink: l.ink, at: l.at };
                }
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, _s: &mut Services) {
        self.page = if self.count == 0 { Page::Scan } else { Page::List };
        self.rows.jump(0);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        let count = self.lines(s).count();
        match self.page {
            Page::List => self.rows.turn(by, count, s),
            Page::One => {
                let at = self.place(s).unwrap_or(0);
                let to = stage::step(at, by, count, s);
                if let Some(line) = to.and_then(|to| self.lines(s).nth(to).copied()) {
                    self.line = line;
                }
            }
            Page::Stops => self.places.turn(by, self.count + 1, s),
            Page::Scan => {}
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        match self.page {
            Page::List => {
                let count = self.lines(s).count();
                match self.rows.tap(y, count).and_then(|i| self.lines(s).nth(i).copied()) {
                    Some(line) => (self.line, self.page) = (line, Page::One),
                    None if stage::on_pill(x, y) => {
                        self.places.jump(self.stop);
                        self.page = Page::Stops;
                    }
                    None => {}
                }
            }
            Page::Stops => match self.places.tap(y, self.count + 1) {
                Some(i) if i < self.count && i != self.stop => self.change(i),
                Some(i) if i < self.count => self.page = Page::List,
                Some(_) => self.page = Page::Scan,
                None => {}
            },
            Page::One | Page::Scan => self.back(s),
        }
    }

    fn list(&mut self, s: &Services) -> Option<(&mut Rows, usize)> {
        let count = self.lines(s).count();
        match self.page {
            Page::List => Some((&mut self.rows, count)),
            Page::Stops => Some((&mut self.places, self.count + 1)),
            _ => None,
        }
    }

    fn back(&mut self, _s: &mut Services) {
        self.page = match self.page {
            Page::Scan if self.count > 0 => Page::Stops,
            page if self.count == 0 => page,
            _ => Page::List,
        };
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if self.page == Page::One { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn stays(&self, _s: &Services) -> Stays {
        if self.page == Page::Stops { Stays::Briefly } else { Stays::Long }
    }

    fn status(&self, _s: &Services) -> Str<48> {
        Str::from(self.stops[..self.count].get(self.stop).map_or("", |name| name.as_str()))
    }

    fn glance(&mut self, s: &mut Services) {
        self.ask(GLANCED_MS, s);
        s.leaves = self.soonest(s).map(|(_, at, left)| (left / MINUTE, (at / MINUTE) as u16));
    }

    fn on_icon(&mut self, s: &mut Services) {
        self.ask(FRESH_MS, s);
    }

    fn pictured(&self, _s: &Services) -> bool {
        false
    }

    fn live(&self, l: &mut List, s: &Services) {
        let soonest = self.soonest(s).filter(|(_, _, left)| *left < 60 * MINUTE);
        live::light(l, 0x1c62d8, if soonest.is_some() { 0.95 } else { 0.5 });
        way::draw_small(l, soonest.map(|(_, _, left)| left), soonest.map_or(WHITE, |(line, ..)| line.color));
        match soonest.map(|(_, _, left)| left / MINUTE) {
            Some(0) => live::says(l, "Now", WHITE),
            Some(minutes) => {
                let mut text = Str::<8>::new();
                text.number(minutes);
                live::says(l, text.as_str(), WHITE);
            }
            None => live::symbol(l, assets::TRAM, WHITE),
        }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        self.ask(FRESH_MS, s);
        if let Some(now) = s.time() {
            self.sort(now);
        }
        let place = self.place(s);
        if self.page == Page::One {
            match place {
                Some(at) => self.rows.jump(at),
                // The last one of the day can leave while they look at it.
                None => self.page = Page::List,
            }
        }
        let next = place.filter(|_| self.page == Page::One).and_then(|i| self.lines(s).nth(i)).zip(s.time());
        let next = next.and_then(|(line, now)| Some((line.name, line.next(now).next()?)));
        let mut moving = false;
        match next {
            Some((name, (at, left))) => {
                moving |= self.way.tick(name, at, left, by);
                moving |= self.roll.amount(left / MINUTE, by);
            }
            None => self.way.restart(),
        }
        moving | self.rows.tick(by) | self.places.tick(by)
    }

    fn ground(&self, _s: &Services) -> Option<Ground> {
        (self.page == Page::Scan).then_some(Ground::Plain(PAPER.around))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        match self.page {
            Page::Scan => {
                let (title, about) = match self.count {
                    0 => ("Scan to add a stop", "Buses, trams, trains and boats"),
                    _ => ("Scan for other stops", "Tap to go back"),
                };
                stage::scan(l, s.codes.map(|c| c.stops), PAPER, title, about, "Departures need Wi-Fi");
            }
            Page::Stops => {
                stage::title(l, "Stops");
                self.places.draw(l, self.count + 1, |i| match self.stops[..self.count].get(i) {
                    Some(name) => Row::new(name.as_str()).chosen(i == self.stop),
                    None => Row::new("Add or remove").icon(assets::PLUS),
                });
            }
            Page::List => {
                stage::pill_at(l, PILL_Y, assets::PIN, fit(&assets::TEXT_16, self.stops[self.stop].as_str(), 144).as_str());
                let count = self.lines(s).count();
                let Some(now) = s.time().filter(|_| count > 0) else {
                    let (title, about) = match self.lost {
                        true => ("No answer", "Trying again"),
                        false if self.known > 0 || self.asked.is_some_and(|t| s.now().wrapping_sub(t) > 8000) => ("Nothing leaves", "for the next few hours"),
                        false => ("Looking", "What leaves from here"),
                    };
                    return stage::note(l, NOTE_Y, title, [about, ""]);
                };
                self.rows.draw(l, count, |i| {
                    let line = self.lines(s).nth(i).unwrap_or(&Line::NONE);
                    let next = line.next(now).next().map_or(Str::new(), |(at, left)| soon(at, left));
                    Row::new(line.to.as_str()).badge(line.name.as_str(), line.color, line.ink).strong(next)
                });
            }
            Page::One => {
                let Some((now, line)) = s.time().zip(self.place(s).and_then(|i| self.lines(s).nth(i))) else { return };
                self.way.draw(l, line.color);
                self.draw_line(l, line);
                let mut then = Str::<48>::new();
                for (i, (at, left)) in line.next(now).enumerate() {
                    if i == 0 {
                        draw_left(l, at, left, &self.roll);
                    } else {
                        then.push(if i == 1 { "Then " } else { " and " });
                        then.hours((at / MINUTE) as u16);
                    }
                }
                stage::line(l, 236, assets::TEXT_16, then.as_str(), WHITE, QUIET);
            }
        }
    }
}

impl AppMain {
    /// Which one, over how long it takes.
    fn draw_line(&self, l: &mut List, line: &Line) {
        const Y: i32 = 106;
        let to = fit(&assets::TEXT_18, line.to.as_str(), 150);
        let badge = stage::badge_width(line.name.as_str());
        let x = (W - badge - 8 - assets::TEXT_18.measure(to.as_str())) / 2;
        stage::badge(l, x, Y, line.name.as_str(), line.color, line.ink);
        l.text_at(x + badge + 8, Y - assets::TEXT_18.line_height() / 2, Align::Left, assets::TEXT_18, to.as_str(), WHITE, 32);
    }
}

/// As large as a timer.
fn draw_left(l: &mut List, at: u32, left: u32, roll: &Roll) {
    let minutes = left / MINUTE;
    if minutes >= 60 {
        return stage::hours(l, stage::CLOCK_Y, (at / MINUTE) as u16, [32; 2], stage::STILL);
    }
    if minutes == 0 {
        return stage::line(l, stage::CLOCK_Y, assets::TITLE_28, "Leaves now", WHITE, 32);
    }
    stage::amount(l, minutes, "min", roll);
}
