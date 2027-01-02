use alloc::vec::Vec;

use gfx::{Image, List, W, rgb};

use crate::WHITE;
use crate::anim::{Spring, Step};
use crate::app::{App, Module, Stays};
use crate::assets::{self, ICONS_38, TEXT_16};
use crate::color::Tint;
use crate::ground::Ground;
use crate::host::{Account, Action, Event, Haptic, MAX_EPISODES, MAX_SHOWS, MAX_UNFINISHED, Order, Source, State};
use crate::services::Services;
use crate::stage::{self, Carousel, Looking, NEAR, Row, Rows, SMALL, Tile, Waits, Way, live};
use crate::text::Str;

/// How long it says how far it jumped.
const JUMPED_MS: u32 = 1500;
const MID: i32 = W / 2;

const PAPER: stage::Paper = stage::Paper { card: rgb(0xD3F5EC), ink: rgb(0x04373F), around: rgb(0x06181A) };
const EPISODES: Way = Way { icon: assets::LIST, label: "Episodes" };
const SHOWS: Way = Way { icon: assets::LIST, label: "Podcasts" };

#[derive(Clone, Copy)]
struct Episode {
    id: u32,
    title: Str<64>,
    date: u32,
    minutes: u16,
}

#[derive(Clone, Copy)]
struct Show {
    id: u32,
    title: Str<48>,
    latest: Episode,
    art: Option<Image>,
}

const NO_EPISODE: Episode = Episode { id: 0, title: Str::new(), date: 0, minutes: 0 };
const NO_SHOW: Show = Show { id: 0, title: Str::new(), latest: NO_EPISODE, art: None };

impl Episode {
    fn from(e: &crate::host::Episode) -> Episode {
        Episode { id: e.id, title: Str::from(e.title), date: e.date, minutes: e.minutes }
    }

    /// `Yesterday, 48 min`, or how many are `left` if someone heard a part of it.
    fn about(&self, left: Option<u16>, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if let Some(clock) = s.clock.filter(|_| self.date > 0) {
            out.ago(self.date, clock.date);
        }
        if self.minutes > 0 {
            out.push(if out.is_empty() { "" } else { ", " });
            push_minutes(&mut out, left.unwrap_or(self.minutes));
            out.push(if left.is_some() { " left" } else { "" });
        }
        out
    }
}

/// `1 h 5 min`
fn push_minutes(out: &mut Str<48>, minutes: u16) {
    let (hours, minutes) = (minutes as u32 / 60, minutes as u32 % 60);
    if hours > 0 {
        out.number(hours);
        out.push(" h ");
    }
    out.number(minutes);
    out.push(" min");
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// What plays, or else the shows.
    Shows,
    /// All of one show.
    Episodes,
}

/// What one of the tiles is.
#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// The episode they were in the middle of.
    Continue,
    Show(usize),
}

/// Shows to turn through, newest first, where a tap plays the latest episode.
/// The one someone didn't finish is in front of them, and what plays takes
/// their place.
pub struct AppMain {
    page: Page,
    account: Account,
    shows: [Show; MAX_SHOWS],
    count: usize,
    /// Whether they've been told at all.
    known: bool,
    choice: Carousel,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    looking: Looking,
    /// What they didn't finish, the last one first: its number, and how many
    /// minutes are left. And what the last one is called, and its show.
    unfinished: [(u32, u16); MAX_UNFINISHED],
    last: Option<(Str<64>, Str<48>)>,
    /// Whether that's in the row, and whether anyone has moved it since.
    led: bool,
    moved: bool,
    /// Which show the list is of, and what's on it once that's here.
    of: usize,
    listed: Vec<Episode>,
    /// Nobody could say what's on it.
    lost: bool,
    rows: Rows,
    refused: bool,
    /// How far they jumped in what plays, in seconds, and when.
    jumped: (i32, u32),
    /// The arrow for that gives way.
    kick: Spring,
    /// For covers.
    waits: Waits,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            page: Page::Shows,
            account: Account::Unknown,
            shows: [NO_SHOW; MAX_SHOWS],
            count: 0,
            known: false,
            choice: Carousel::new(),
            browse: Spring::new(1.0, 24.0),
            looking: Looking::new(),
            unfinished: [(0, 0); MAX_UNFINISHED],
            last: None,
            led: false,
            moved: false,
            of: 0,
            listed: Vec::new(),
            lost: false,
            rows: Rows::new(122, 4),
            refused: false,
            jumped: (0, 0),
            kick: Spring::bouncy(0.0, 20.0, 0.5),
            waits: Waits::new(),
        }
    }

    fn has_one(s: &Services) -> bool {
        s.playback.source == Source::Podcast
    }

    fn choosing(&self, s: &Services) -> bool {
        !AppMain::has_one(s) || self.looking.is_on()
    }

    fn signs_in(&self, s: &Services) -> bool {
        s.codes.is_some() && !AppMain::has_one(s) && self.account.is_out()
    }

    /// The first thing on screen without its cover.
    fn bare(&self, s: &Services) -> Option<usize> {
        if !self.choosing(s) {
            return s.playback.art.is_none().then_some(MAX_SHOWS);
        }
        let at = self.choice.points_at();
        (at - 1..=at + 1).filter_map(|i| self.show(self.item(i))).find(|i| self.count > 0 && self.shows[*i].art.is_none())
    }

    fn item(&self, i: i32) -> Item {
        match i.rem_euclid((self.count as i32 + self.led as i32).max(1)) - self.led as i32 {
            -1 => Item::Continue,
            i => Item::Show(i as usize),
        }
    }

    fn chosen(&self) -> Item {
        self.item(self.choice.points_at())
    }

    /// Whose episode that is. They may not follow that one.
    fn show(&self, item: Item) -> Option<usize> {
        match item {
            Item::Show(i) => Some(i),
            Item::Continue => {
                let (_, show) = self.last.as_ref()?;
                self.shows[..self.count].iter().position(|s| s.title == *show)
            }
        }
    }

    fn art(&self, item: Item) -> Tile<'static> {
        match self.show(item) {
            Some(i) => self.waits.tile(self.shows[i].art),
            None => Tile::Picture(Module::Podcasts.icon()),
        }
    }

    fn left(&self, episode: u32) -> Option<u16> {
        self.unfinished.iter().find(|(id, _)| *id == episode).map(|(_, left)| *left)
    }

    fn play(&mut self, id: u32, title: &str, show: &str, art: Option<Image>, s: &mut Services) {
        (self.refused, self.page) = (false, Page::Shows);
        self.looking.stop();
        s.queue.clear();
        s.expect(Source::Podcast, title, show, art);
        s.act(Order::PlayList(id));
    }

    fn play_episode(&mut self, of: usize, episode: Episode, s: &mut Services) {
        let show = self.shows[of];
        self.play(episode.id, episode.title.as_str(), show.title.as_str(), show.art, s);
    }

    fn go_on(&mut self, s: &mut Services) {
        let Some((title, show)) = self.last else { return };
        let art = self.show(Item::Continue).map_or(Some(Module::Podcasts.icon()), |i| self.shows[i].art);
        self.play(self.unfinished[0].0, title.as_str(), show.as_str(), art, s);
    }

    /// Asks for all of that show. The latest is known already.
    fn list(&mut self, of: usize, s: &mut Services) {
        (self.of, self.page, self.lost) = (of, Page::Episodes, false);
        self.listed.clear();
        self.rows.jump(0);
        s.act(Action::Episodes(self.shows[self.of].id));
    }

    fn listed(&self) -> &[Episode] {
        if self.listed.is_empty() { core::slice::from_ref(&self.shows[self.of].latest) } else { &self.listed }
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, s: &mut Services) {
        match *e {
            Event::Account(account) => {
                self.account = account;
                if account == Account::Nobody {
                    (self.count, self.known, self.page) = (0, false, Page::Shows);
                }
            }
            Event::Shows(all) => {
                let at = self.chosen();
                let (chosen, of) = (self.show(at).map(|i| self.shows[i].id), self.shows[self.of].id);
                let old = self.shows;
                self.known = true;
                self.count = all.len().min(MAX_SHOWS);
                for (to, show) in self.shows.iter_mut().zip(all) {
                    let art = old.iter().find(|o| o.id == show.id).and_then(|o| o.art);
                    *to = Show { id: show.id, title: Str::from(show.title), latest: Episode::from(&show.latest), art };
                }
                // There can be a new order, and they stay with what they looked at.
                let place = |id| self.shows[..self.count].iter().position(|show| show.id == id);
                let (chosen, of) = (chosen.and_then(place), place(of));
                if at != Item::Continue {
                    self.choice.jump(chosen.map_or(0, |i| i as i32 + self.led as i32));
                }
                self.of = of.unwrap_or(0);
                if of.is_none() {
                    self.page = Page::Shows;
                }
            }
            Event::ShowCover(id, art) => {
                if let Some(show) = self.shows.iter_mut().find(|show| show.id == id) {
                    show.art = Some(art);
                }
            }
            Event::Episodes(id, all) if id == self.shows[self.of].id => {
                self.lost = all.is_none();
                if let Some(all) = all.filter(|all| !all.is_empty()) {
                    self.listed.clear();
                    self.listed.extend(all.iter().take(MAX_EPISODES).map(Episode::from));
                }
            }
            Event::Unfinished(all) => {
                self.unfinished = [(0, 0); MAX_UNFINISHED];
                self.unfinished.iter_mut().zip(all).for_each(|(to, e)| *to = (e.id, e.left));
                self.last = all.first().map(|e| (Str::from(e.title), Str::from(e.show)));
            }
            Event::Refused if s.playback.source == Source::Nothing => {
                self.refused = true;
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, s: &mut Services) {
        (self.page, self.refused, self.moved) = (Page::Shows, false, false);
        self.looking.stop();
        self.choice.jump(0);
        self.browse.jump(self.choosing(s) as i32 as f32);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        self.looking.touch(s.now());
        if self.page == Page::Episodes {
            self.rows.turn(by, self.listed().len(), s);
            return true;
        }
        if self.signs_in(s) {
            return true;
        }
        if !self.choosing(s) || self.count == 0 {
            return false;
        }
        (self.refused, self.moved) = (false, true);
        self.choice.by(by);
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.looking.touch(s.now());
        if self.page == Page::Episodes {
            match self.rows.tap(y, self.listed().len()).map(|i| self.listed()[i]) {
                Some(episode) if s.silent().is_none() => self.play_episode(self.of, episode, s),
                None if stage::on_pill(x, y) => self.back(s),
                _ => {}
            }
        } else if !self.choosing(s) {
            if stage::on_way(x, y, s, &[SHOWS]).is_some() && self.count > 0 {
                self.looking.start(s.now());
            } else if let Some(side) = stage::beside(x, y) {
                let by = if side < 0 { -15 } else { 30 };
                let so_far = if s.now().wrapping_sub(self.jumped.1) < JUMPED_MS { self.jumped.0 } else { 0 };
                self.jumped = (so_far + by, s.now());
                self.kick.speed = by.signum() as f32 * 320.0;
                s.act(Order::Jump(by));
                s.act(Haptic::Tick);
            } else {
                s.toggle();
            }
        } else if self.count == 0 {
        } else if stage::on_way(x, y, s, &[EPISODES]).is_some() && let Some(of) = self.show(self.chosen()) {
            self.list(of, s);
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else if s.silent().is_none() {
            match self.chosen() {
                Item::Continue => self.go_on(s),
                Item::Show(i) => self.play_episode(i, self.shows[i].latest, s),
            }
        }
    }

    fn plays(&self, s: &Services) -> bool {
        self.page == Page::Shows && !self.signs_in(s) && (AppMain::has_one(s) || self.count > 0 && s.silent().is_none())
    }

    fn list(&mut self, _s: &Services) -> Option<(&mut Rows, usize)> {
        let count = self.listed().len();
        (self.page == Page::Episodes).then_some((&mut self.rows, count))
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        if self.page == Page::Episodes || self.count == 0 || !self.choosing(s) {
            return false;
        }
        self.looking.touch(s.now());
        self.choice.drag(dx, NEAR);
        (self.refused, self.moved) = (false, true);
        true
    }

    fn drop(&mut self, speed: f32, _s: &mut Services) {
        self.choice.drop(speed, NEAR, 6.0);
    }

    fn back(&mut self, s: &mut Services) {
        if self.page == Page::Episodes {
            self.page = Page::Shows;
            self.looking.touch(s.now());
        }
    }

    fn pictured(&self, s: &Services) -> bool {
        !AppMain::has_one(s)
    }

    fn badge(&self) -> Option<usize> {
        Some(assets::PODCASTS_BADGE)
    }

    fn live(&self, l: &mut List, s: &Services) {
        live::along(l, s, self.tint(s).unwrap_or(Module::Podcasts.tint()));
    }

    /// Around what plays, or is paused.
    fn tint(&self, s: &Services) -> Option<Tint> {
        Some(s.playback.tint).filter(|tint| AppMain::has_one(s) && *tint != Tint::PLAIN)
    }

    fn status(&self, s: &Services) -> Str<48> {
        s.playback.heard(Source::Podcast)
    }

    fn stays(&self, s: &Services) -> Stays {
        if self.signs_in(s) || self.account == Account::Busy { Stays::Long } else { Stays::Briefly }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if self.looking.is_on() && (!AppMain::has_one(s) || !self.choice.held() && self.looking.is_over(s.now())) {
            self.looking.stop();
            self.page = Page::Shows;
        }
        let led = !AppMain::has_one(s) && self.last.is_some() && self.count > 0;
        if led != self.led {
            self.choice.led(self.led, led, self.count);
            self.led = led;
            if !self.moved {
                self.choice.jump(0);
            }
        }
        let choosing = self.choosing(s);
        self.browse.to = choosing as i32 as f32;
        self.moved &= choosing || self.browse.at > 0.0;
        let jumped = self.jumped.0 != 0;
        if jumped && s.now().wrapping_sub(self.jumped.1) > JUMPED_MS {
            self.jumped.0 = 0;
        }
        let blank = self.waits.tick(self.bare(s), by, s.now());
        self.kick.step(by) | self.choice.step(by) | self.browse.step(by) | self.rows.tick(by) | self.looking.is_on() | jumped | blank
    }

    fn ground(&self, s: &Services) -> Option<Ground> {
        self.signs_in(s).then_some(Ground::Plain(PAPER.around))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let p = &s.playback;
        if self.page == Page::Episodes {
            return self.draw_episodes(l, s);
        }
        if self.signs_in(s)
            && let Some(codes) = s.codes
        {
            return stage::sign_in(l, codes.spotify, PAPER, self.account, "for your podcasts on Spotify");
        }
        let choosing = self.choosing(s);
        let browse = self.browse.at;
        if self.count == 0 && choosing {
            stage::countdown(l, s);
            stage::tile(l, s.press, Module::Podcasts.icon());
            let (title, about) = match (self.known, self.account) {
                (true, _) => ("No podcasts", "Follow some on Spotify"),
                (_, Account::Busy) => ("Signing in", "Getting your podcasts"),
                (_, Account::Someone) => ("Looking", "for new episodes"),
                _ => ("Podcasts", s.offline().unwrap_or("They come from Spotify")),
            };
            return stage::caption(l, title, about);
        }
        let on = self.choice.points_at();
        stage::tiles(l, self.choice.at.at, stage::gap(browse), SMALL, if choosing { s.press } else { s.give() }, |i| {
            if !choosing && i == on {
                return Some(self.waits.tile(p.art));
            }
            // What plays has no neighbors.
            (browse > 0.02 && self.count > 0).then(|| self.art(self.item(i)))
        });
        if choosing {
            if s.silent().is_none() && self.choice.rests() {
                stage::play_badge(l);
            }
            let chosen = self.chosen();
            let (title, about) = match (chosen, &self.last) {
                (Item::Show(i), _) => {
                    let Show { title, latest, .. } = &self.shows[i];
                    (title.as_str(), latest.about(self.left(latest.id), s))
                }
                (Item::Continue, last) => {
                    let mut about = Str::from("Continue, ");
                    push_minutes(&mut about, self.unfinished[0].1);
                    about.push(" left");
                    (last.as_ref().map_or("", |(title, _)| title.as_str()), about)
                }
            };
            let refused = self.refused.then_some("Add Spotify in the Sonos app");
            stage::caption(l, title, s.silent().or(refused).unwrap_or(about.as_str()));
            let all: &[Way] = if self.show(chosen).is_some() { &[EPISODES] } else { &[] };
            return stage::ways(l, s, all);
        }
        self.draw_jumps(l, 1.0 - browse);
        if p.state == State::Paused {
            stage::play_badge(l);
        }
        stage::playing(l, p);
        stage::ways(l, s, if self.count > 0 { &[SHOWS] } else { &[] });
    }
}

impl AppMain {
    fn draw_episodes(&self, l: &mut List, s: &Services) {
        let all = self.listed();
        let show = &self.shows[self.of];
        let hint = match self.listed.len() {
            _ if self.lost => Str::from("Spotify didn\u{2019}t answer"),
            0 => Str::from("Looking for more"),
            n => stage::place(self.rows.at().min(n - 1), n),
        };
        stage::heading(l, show.title.as_str(), hint.as_str());
        let p = &s.playback;
        self.rows.draw(l, all.len(), |i| {
            let on = AppMain::has_one(s) && p.title.as_str() == all[i].title.as_str();
            Row::new(all[i].title.as_str()).about(all[i].about(self.left(all[i].id), s)).playing(on)
        });
    }

    /// Beside what plays, `shown` of 1: a tap there goes on or back a little.
    fn draw_jumps(&self, l: &mut List, shown: f32) {
        let alpha = (stage::SOFT as f32 * shown.clamp(0.0, 1.0)) as u32;
        for (x, glyph, by) in [(MID - 112, assets::BACKWARD, "15"), (MID + 112, assets::FORWARD, "30")] {
            let pushed = self.jumped.0 != 0 && (self.jumped.0 > 0) == (x > MID);
            let x = x + if pushed { self.kick.at as i32 } else { 0 };
            // Pressed, it says how far they got.
            let mut so_far = Str::<8>::new();
            if pushed {
                so_far.number(self.jumped.0.unsigned_abs());
            }
            stage::icon(l, x, stage::TILE_Y, ICONS_38, glyph, WHITE, alpha);
            let by = if so_far.is_empty() { by } else { so_far.as_str() };
            stage::icon(l, x, stage::TILE_Y + 1, TEXT_16, by, WHITE, alpha);
        }
    }
}
