use gfx::{Align, List, W, Zoom, rgb};

use crate::anim::{Spring, Step};
use crate::app::{App, Stays};
use crate::faces::{self, Hours};
use crate::ground::Ground;
use crate::host::{Action, Event, Haptic, Order, Power, Preferences, Setback, Watch};
use crate::services::{Place, Search, Services};
use crate::stage::{self, Button, Carousel, Row, Rows};
use crate::text::{Str, wrap};
use crate::{VERSION, WHITE, assets};

/// How many rows are on screen at once.
const FIT: usize = 4;

/// A detent, in percent of the light.
const STEP: i32 = 5;

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Phone,
    Wifi,
    Battery,
    Light,
    Clock,
    Place,
    Rest,
    Software,
    Updates,
    Speaker,
    Group,
    Motion,
}

/// What there is to see on this knob, in this house.
fn items(s: &Services) -> impl Iterator<Item = Item> {
    use Item::*;
    let there = |i: &Item| match i {
        Battery => s.system.power != Power::Unknown,
        Speaker => s.has_rooms(),
        Group => s.has_rooms() && s.playback.room_count > 1,
        _ => true,
    };
    [Phone, Wifi, Battery, Light, Clock, Place, Rest, Software, Updates, Speaker, Group, Motion].into_iter().filter(there)
}

fn software(s: &Services) -> usize {
    items(s).position(|i| i == Item::Software).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    List,
    Light,
    /// What it looks like while nothing plays.
    Clock,
    /// How long until that.
    Rest,
    /// For a phone to send a photo.
    Scan,
    /// For one to say where this is.
    Town,
    /// And for all of what's set on one.
    Phone,
    /// Which one is the knob's own.
    Speaker,
    /// There's an update; it asks first.
    Offer,
    /// What it brings, or what this one brought.
    Notes,
    Update,
    /// It did that while nobody was there.
    Updated,
}

pub struct AppMain {
    page: Page,
    rows: Rows,
    rooms: Rows,
    notes: Rows,
    /// Where they came from to read those.
    before: Page,
    /// They came in with no newer version known, and may still hear of one.
    awaits: bool,
    /// How much of the ring is there when it says that it's done.
    done: Spring,
    /// The clocks to choose from. They go round.
    clocks: Carousel,
    hours: Hours,
    /// How far out the two beside it still are. They come in once it's there.
    beside: Spring,
    /// The thumbs of what's switched right in the list.
    updates: Spring,
    calm: Spring,
}

/// How wide the clock in the middle is, how high, and how far the next one.
const CLOCK: f32 = 172.0;
const CLOCK_Y: i32 = 134;
const CLOCK_GAP: f32 = 182.0;
/// How wide a line of the notes is, and how many there are at once.
const LINE: i32 = 236;
const NOTES: Rows = Rows::lines(118, 7, 25);
const WHAT: Button = Button::new(W / 2, 186, 124);
const CHANGE: Button = Button::new(W / 2, 318, 124);
/// Under the version it has now.
const READ: Button = Button::new(W / 2, 217, 124);
const DONE: Button = Button::new(W / 2, 266, 92);
const PAPER: stage::Paper = stage::Paper { card: rgb(0xdfe8f5), ink: rgb(0x13243d), around: rgb(0x0a0f18) };

/// `30`, `sec` or `2`, `min`
fn spoken(seconds: u16) -> (u32, &'static str) {
    if seconds < 60 { (seconds as u32, "sec") } else { (seconds as u32 / 60, "min") }
}

/// Which of the choices that is.
fn rest(s: &Services) -> usize {
    Preferences::RESTS.iter().position(|r| *r == s.preferences.rest).unwrap_or(0)
}

/// The lines on that page. There's an empty one between two notes.
fn notes(s: &Services) -> impl Iterator<Item = &str> {
    let all = s.system.notes.iter();
    all.enumerate().flat_map(|(i, note)| (i > 0).then_some("").into_iter().chain(wrap(assets::TEXT_16, note, LINE)))
}

fn clock(i: i32) -> Watch {
    Watch::ALL[i.rem_euclid(Watch::ALL.len() as i32) as usize]
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            page: Page::List,
            rows: Rows::new(102, FIT),
            rooms: Rows::new(122, 3),
            notes: NOTES,
            before: Page::List,
            awaits: false,
            done: Spring::new(0.0, 7.0),
            clocks: Carousel::new(),
            hours: Hours::new(),
            beside: Spring::new(0.0, 14.0),
            updates: stage::THUMB_OFF,
            calm: stage::THUMB_OFF,
        }
    }

    fn row(&self, item: Item, s: &Services) -> Row<'static> {
        let (icon, name, value) = match item {
            Item::Phone => (assets::PHONE, "My Knob", Str::from("Settings on your phone")),
            Item::Wifi => {
                let icon = match s.system.bars {
                    1 => assets::WIFI_WEAK,
                    2 => assets::WIFI_FAIR,
                    _ => assets::WIFI,
                };
                let name = s.system.wifi.as_str();
                (icon, "Wi-Fi", Str::from(if name.is_empty() { "Not connected" } else { name }))
            }
            Item::Battery => match s.system.power {
                Power::Battery(left) => (stage::battery(left), "Battery", Str::percent(left)),
                _ => (assets::CHARGING, "Battery", Str::from("Plugged in")),
            },
            Item::Light => (assets::LIGHT, "Brightness", Str::percent(s.preferences.light)),
            Item::Clock => (assets::CLOCK, "Clock", Str::from(s.preferences.watch.name())),
            Item::Place => (assets::PIN, "Location", s.system.place),
            Item::Rest => {
                let (number, unit) = spoken(s.preferences.rest);
                let mut out = Str::new();
                out.number(number);
                out.push(" ");
                out.push(unit);
                (assets::NIGHT, "Idle after", out)
            }
            Item::Software if s.system.update.is_empty() => {
                let about = match s.system.search {
                    Search::On => Str::from("Looking for updates"),
                    Search::Done => {
                        let mut out = Str::from(VERSION);
                        out.push(" is the latest");
                        out
                    }
                    Search::Unsure => Str::from(VERSION),
                };
                (assets::DOWNLOAD, "Software", about)
            }
            Item::Software => {
                let update = || {
                    let mut out = Str::from(s.system.update.as_str());
                    out.push(" is ready");
                    out
                };
                (assets::DOWNLOAD, "Update", s.system.progress.map_or_else(update, Str::percent))
            }
            Item::Updates => (assets::REFRESH, "Auto-update", Str::from("While you\u{2019}re away")),
            Item::Speaker => {
                let p = &s.playback;
                let name = p.home.map_or(Str::from("Choose"), |i| Str::from(p.rooms[i as usize].as_str()));
                (assets::SPEAKER, "Main speaker", name)
            }
            Item::Group => (assets::MUSIC, "Plays in", s.group_label(200)),
            Item::Motion => (assets::MOTION, "Reduce motion", Str::from("Fewer animations")),
        };
        let row = Row::new(name).icon(icon).about(value);
        match item {
            Item::Updates => row.switch(Some(self.updates), stage::GREEN),
            Item::Motion => row.switch(Some(self.calm), stage::GREEN),
            _ => row,
        }
    }

    fn read(&mut self) {
        self.notes = NOTES;
        self.before = self.page;
        self.page = Page::Notes;
    }

    fn tell(&mut self) {
        self.page = Page::Updated;
        self.done.jump(0.0);
        self.done.to = 60.0;
    }

    fn choose(&mut self, item: Item, s: &mut Services) {
        match item {
            Item::Phone => self.page = Page::Phone,
            Item::Wifi => s.go = Some(Place::Networks),
            Item::Group => s.go = Some(Place::Speakers),
            Item::Speaker => {
                self.rooms.jump(s.playback.home.unwrap_or(0) as usize);
                self.page = Page::Speaker;
            }
            Item::Light => self.page = Page::Light,
            Item::Rest => self.page = Page::Rest,
            Item::Place => self.page = Page::Town,
            Item::Clock => {
                self.clocks.jump(s.preferences.watch as i32);
                self.hours = Hours::new();
                self.beside.at = 1.0;
                self.page = Page::Clock;
            }
            Item::Motion => s.prefer(Preferences { calm: !s.preferences.calm, ..s.preferences }),
            Item::Updates => s.prefer(Preferences { updates: !s.preferences.updates, ..s.preferences }),
            Item::Software if s.system.progress.is_some() => self.page = Page::Update,
            Item::Software if !s.system.update.is_empty() => self.page = Page::Offer,
            Item::Software if notes(s).next().is_some() => self.read(),
            Item::Software | Item::Battery => {}
        }
    }
}

/// Whether there's a way to the notes where it asks. What went wrong last time
/// takes their place.
fn says_what(s: &Services) -> bool {
    s.system.setback.is_none() && notes(s).next().is_some()
}

fn answers(l: &mut List, s: &Services, go: &str) {
    stage::LEFT.draw(l, s, "", "Later", None);
    stage::RIGHT.draw(l, s, "", go, Some(stage::GREEN));
}

impl App for AppMain {
    fn event(&mut self, e: &Event, s: &mut Services) {
        match *e {
            Event::Place(_) if self.page == Page::Town => self.page = Page::List,
            Event::Latest { .. } if self.awaits && !s.system.update.is_empty() => {
                self.awaits = false;
                // Not away from something they've gone to already.
                if self.page == Page::List && self.rows.at() == 0 {
                    self.rows.glide(software(s));
                }
            }
            Event::Alone { updated: true } => self.tell(),
            Event::Trial(_) => self.page = Page::Scan,
            Event::NotUpdated(_) if self.page == Page::Update => self.page = Page::Offer,
            // It's what they came for.
            Event::Photo(_) if self.page == Page::Scan => {
                s.prefer(Preferences { watch: Watch::Photo, ..s.preferences });
                self.page = Page::Clock;
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, s: &mut Services) {
        s.trial = None;
        s.act(Action::Newest);
        // Without a network nobody will say how that went.
        s.system.search = if s.system.bars > 0 { Search::On } else { Search::Unsure };
        self.awaits = s.system.update.is_empty() && s.system.search == Search::On;
        self.updates.jump(s.preferences.updates as i32 as f32);
        self.calm.jump(s.preferences.calm as i32 as f32);
        self.page = if s.system.progress.is_some() { Page::Update } else { Page::List };
        if s.system.updated {
            self.tell();
        }
        // What they most likely came for.
        if !s.system.update.is_empty() {
            self.rows.jump(software(s));
        }
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        match self.page {
            Page::List => self.rows.turn(by, items(s).count(), s),
            Page::Speaker => self.rooms.turn(by, s.playback.room_count, s),
            Page::Notes => self.notes.read(by, notes(s).count(), s),
            Page::Light => {
                let light = (s.preferences.light as i32 + by * STEP).clamp(STEP, 100) as u8;
                if light != s.preferences.light {
                    s.prefer(Preferences { light, ..s.preferences });
                    s.act(Haptic::Tick);
                }
            }
            Page::Rest => {
                let choices = Preferences::RESTS;
                if let Some(to) = stage::step(rest(s), by, choices.len(), s) {
                    s.prefer(Preferences { rest: choices[to], ..s.preferences });
                }
            }
            Page::Clock => {
                self.clocks.by(by);
                self.hours.nudge(by);
                s.act(Haptic::Tick);
            }
            Page::Scan | Page::Town | Page::Phone | Page::Offer | Page::Update | Page::Updated => {}
        }
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        match self.page {
            Page::List => {
                let row = self.rows.tap(y, items(s).count());
                if let Some(item) = row.and_then(|i| items(s).nth(i)) {
                    self.choose(item, s);
                }
            }
            Page::Speaker => {
                if let Some(room) = self.rooms.tap(y, s.playback.room_count) {
                    s.playback.home = Some(room as u8);
                    s.act(Order::Room(room as u8));
                    self.page = Page::List;
                }
            }
            Page::Light | Page::Rest | Page::Town | Page::Phone => self.page = Page::List,
            Page::Notes => self.back(s),
            Page::Clock => {
                let side = x - W / 2;
                if side.abs() > CLOCK as i32 / 2 && y < CLOCK_Y + CLOCK as i32 / 2 {
                    return self.clocks.by(side.signum());
                }
                let watch = clock(self.clocks.points_at());
                self.page = match watch {
                    Watch::Photo if s.photo.is_none() || y > stage::LINE_Y + 12 && CHANGE.holds(x, y) => Page::Scan,
                    _ => {
                        s.prefer(Preferences { watch, ..s.preferences });
                        Page::List
                    }
                };
            }
            Page::Scan => {
                s.trial = None;
                self.page = Page::Clock;
            }
            Page::Offer if !s.system.power.is_enough() => {
                if stage::on_button(x, y, &[stage::MIDDLE]).is_some() {
                    self.page = Page::List;
                }
            }
            Page::Offer => match stage::on_button(x, y, &[stage::RIGHT, stage::LEFT, WHAT]) {
                Some(WHAT) if says_what(s) => self.read(),
                Some(WHAT) | None => {}
                Some(stage::RIGHT) => {
                    (s.system.progress, s.system.setback) = (Some(0), None);
                    s.act(Action::Update);
                    self.page = Page::Update;
                }
                Some(_) => self.page = Page::List,
            },
            Page::Updated => match stage::on_button(x, y, &[DONE, READ]) {
                Some(READ) if notes(s).next().is_some() => self.read(),
                _ => self.back(s),
            },
            Page::Update => {}
        }
    }

    fn list(&mut self, s: &Services) -> Option<(&mut Rows, usize)> {
        match self.page {
            Page::List => Some((&mut self.rows, items(s).count())),
            Page::Speaker => Some((&mut self.rooms, s.playback.room_count)),
            Page::Notes => Some((&mut self.notes, notes(s).count())),
            _ => None,
        }
    }

    fn drag(&mut self, dx: i32, _s: &mut Services) -> bool {
        if self.page == Page::Clock {
            self.clocks.drag(dx, CLOCK_GAP);
        }
        self.page == Page::Clock
    }

    fn drop(&mut self, speed: f32, _s: &mut Services) {
        self.clocks.drop(speed, CLOCK_GAP, 1.0);
    }

    fn stays(&self, _s: &Services) -> Stays {
        match self.page {
            Page::Update => Stays::On,
            Page::Scan | Page::Town | Page::Phone | Page::Notes => Stays::Long,
            _ => Stays::Briefly,
        }
    }

    fn ground(&self, _s: &Services) -> Option<Ground> {
        matches!(self.page, Page::Scan | Page::Town | Page::Phone).then_some(Ground::Plain(PAPER.around))
    }

    fn bar_at(&self, _s: &Services) -> i32 {
        if matches!(self.page, Page::Light | Page::Rest | Page::Update | Page::Updated) { stage::BAR_IN_TICKS_R } else { stage::BAR_R }
    }

    fn back(&mut self, s: &mut Services) {
        self.page = match self.page {
            Page::Notes => self.before,
            Page::Updated => {
                s.go = Some(Place::Back);
                Page::List
            }
            Page::Scan => Page::Clock,
            Page::Offer | Page::Speaker | Page::Light | Page::Rest | Page::Town | Page::Phone => Page::List,
            page => page,
        };
    }

    fn status(&self, s: &Services) -> Str<48> {
        let (what, percent) = match (s.system.progress, s.system.power) {
            (Some(100), _) => return Str::from("Restarting"),
            (Some(percent), _) => ("Updating, ", percent),
            _ if !s.system.update.is_empty() => return Str::from("Update ready"),
            (None, Power::Battery(left)) => ("Battery ", left),
            _ => return Str::new(),
        };
        let mut out = Str::from(what);
        out.push(Str::<8>::percent(percent).as_str());
        out
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        self.updates.to = s.preferences.updates as i32 as f32;
        self.calm.to = s.preferences.calm as i32 as f32;
        let mut busy = self.rows.tick(by) | self.rooms.tick(by) | self.notes.tick(by) | self.updates.step(by) | self.calm.step(by);
        if self.page == Page::Clock {
            self.clocks.step(by);
            self.beside.step(by);
            self.hours.step(by, s.time().unwrap_or(0));
            // Their hands move.
            busy = true;
        }
        if self.page == Page::Updated && !s.covered {
            busy |= self.done.step(by);
        }
        busy
    }

    fn draw(&self, l: &mut List, s: &Services) {
        match self.page {
            Page::List => {
                stage::title(l, "Settings");
                self.rows.draw(l, items(s).count(), |i| self.row(items(s).nth(i).unwrap_or(Item::Motion), s));
            }
            Page::Speaker => {
                stage::heading(l, "Main speaker", "Music, timers and alarms play here");
                let p = &s.playback;
                self.rooms.draw(l, p.room_count, |i| Row::new(p.rooms[i].as_str()).icon(assets::SPEAKER).chosen(p.home == Some(i as u8)));
            }
            Page::Light => {
                let light = s.preferences.light;
                stage::ticks(l, light as f32 * 0.6, WHITE, 32);
                stage::percent(l, light);
                stage::line(l, 231, assets::TEXT_16, "Brightness", WHITE, stage::QUIET);
            }
            Page::Rest => {
                let all = Preferences::RESTS.len();
                stage::ticks(l, ((rest(s) + 1) * 60 / all) as f32, WHITE, 32);
                let (number, unit) = spoken(s.preferences.rest);
                stage::amount(l, number, unit, stage::STILL);
                stage::line(l, 231, assets::TEXT_16, "Until the clock comes up", WHITE, stage::QUIET);
            }
            Page::Clock => {
                let gap = CLOCK_GAP + self.beside.at * 90.0;
                for (i, _, x, size) in stage::places(self.clocks.at.at, gap, CLOCK, 0.72) {
                    let zoom = Zoom { size: size as i32 * 256 / W, x: (x * 16.0) as i32, y: CLOCK_Y * 16 };
                    faces::draw_small(clock(i), l, s, &self.hours, zoom);
                }
                let now = clock(self.clocks.points_at());
                let about = match (now, now == s.preferences.watch) {
                    (Watch::Photo, _) if s.photo.is_none() => "Tap to add yours",
                    (_, true) => "In use",
                    _ => "Tap to use",
                };
                stage::caption(l, now.name(), about);
                if now == Watch::Photo && s.photo.is_some() {
                    CHANGE.draw(l, s, "", "Change photo", None);
                }
            }
            Page::Scan if s.trial.is_some() => faces::draw_trial(l, s, &self.hours),
            Page::Scan => stage::scan(l, s.codes.map(|c| c.photo), PAPER, "Scan to add a photo", "From your phone", "Photos come over Wi-Fi"),
            Page::Phone => stage::scan(l, s.codes.map(|c| c.all), PAPER, "Scan for My Knob", "Its settings, on your phone", "Your phone reaches it over Wi-Fi"),
            Page::Town => stage::scan(l, s.codes.map(|c| c.place), PAPER, "Scan to set your town", "For the weather and the time", "Your phone sets it over Wi-Fi"),
            Page::Offer => {
                stage::icon(l, W / 2, 84, assets::ICONS_38, assets::DOWNLOAD, WHITE, 32);
                let mut title = Str::<32>::from("Version ");
                title.push(s.system.update.as_str());
                if !s.system.power.is_enough() {
                    let mut needs = Str::<32>::from("An update needs ");
                    needs.push(Str::<8>::percent(Power::ENOUGH).as_str());
                    stage::note(l, 132, title.as_str(), ["Charge the knob first", needs.as_str()]);
                    return stage::MIDDLE.draw(l, s, "", "OK", None);
                }
                if says_what(s) {
                    stage::line(l, 132, assets::TITLE_28, title.as_str(), WHITE, 32);
                    WHAT.draw(l, s, "", "What\u{2019}s new", None);
                    return answers(l, s, "Update");
                }
                let (lines, go) = match s.system.setback {
                    None => (["Keep the knob plugged in", "until it has restarted"], "Update"),
                    Some(Setback::Lost) => (["That didn\u{2019}t work", "Nothing has changed"], "Try again"),
                    Some(Setback::Undone) => (["It didn\u{2019}t work last time", "so this version came back"], "Try again"),
                };
                stage::note(l, 132, title.as_str(), lines);
                answers(l, s, go);
            }
            Page::Notes => {
                let of = if s.system.update.is_empty() { VERSION } else { s.system.update.as_str() };
                let mut version = Str::<32>::from("Version ");
                version.push(of);
                stage::heading(l, "What\u{2019}s new", version.as_str());
                let mut lines = notes(s).enumerate();
                self.notes.each(l, notes(s).count(), |l, i, y| {
                    let line = lines.find(|(at, _)| *at == i).map_or("", |(_, line)| line);
                    l.text_at((W - LINE) / 2, y - assets::TEXT_16.line_height() / 2, Align::Left, assets::TEXT_16, line, WHITE, stage::SOFT);
                });
            }
            Page::Updated => {
                stage::ticks(l, self.done.at, stage::GREEN, 32);
                let big = assets::DIGITS_84;
                let fits = big.measure(VERSION) < LINE;
                stage::line(l, 118, if fits { big } else { assets::TITLE_28 }, VERSION, WHITE, 32);
                stage::line(l, 169, assets::TEXT_16, "Updated while you were away", WHITE, stage::QUIET);
                if notes(s).next().is_some() {
                    READ.draw(l, s, "", "What\u{2019}s new", None);
                }
                DONE.draw(l, s, "", "Done", Some(stage::GREEN));
            }
            Page::Update => {
                let percent = s.system.progress.unwrap_or(0);
                stage::ticks(l, percent as f32 * 0.6, stage::GREEN, 32);
                stage::percent(l, percent);
                let line = if percent < 100 { "Updating, keep it plugged in" } else { "Restarting" };
                stage::line(l, 231, assets::TEXT_16, line, WHITE, stage::QUIET);
            }
        }
    }
}
