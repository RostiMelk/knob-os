use gfx::{Code, Image, List, W, rgb};

use crate::WHITE;
use crate::anim::{Spring, Step, lerp};
use crate::app::{App, Module, Stays};
use crate::assets::{self, ICONS_38, TEXT_16};
use crate::host::{Account, Action, Event, Haptic, MAX_EPISODES, MAX_SHOWS, Order, Source, State};
use crate::services::Services;
use crate::stage::{self, Carousel, End, FAR, NEAR, Row, Rows, SMALL, Tile, Waits, Way};
use crate::text::Str;
use crate::touch::Swipe;

/// How long the shows stay over what plays, untouched.
const LOOKING_MS: u32 = 8000;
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

    /// `Yesterday · 48 min`
    fn about(&self, s: &Services) -> Str<48> {
        let mut out = Str::new();
        if let Some(clock) = s.clock.filter(|_| self.date > 0) {
            out.ago(self.date, clock.date);
        }
        if self.minutes > 0 {
            out.push(if out.is_empty() { "" } else { " · " });
            let (hours, minutes) = (self.minutes as u32 / 60, self.minutes as u32 % 60);
            if hours > 0 {
                out.number(hours);
                out.push(" h ");
            }
            out.number(minutes);
            out.push(" min");
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// What plays, or else the shows.
    Shows,
    /// All of one show.
    Episodes,
}

/// Shows to turn through, newest first, where a tap plays the latest episode.
/// What plays takes their place.
pub struct AppMain {
    page: Page,
    code: Option<&'static Code>,
    account: Account,
    shows: [Show; MAX_SHOWS],
    count: usize,
    /// Whether they've been told at all.
    known: bool,
    choice: Carousel,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    /// Choosing while something plays, and when that was last touched.
    looking: Option<u32>,
    /// Which show the list is of, and what's on it once that's here.
    of: usize,
    episodes: [Episode; MAX_EPISODES],
    listed: Option<usize>,
    /// Nobody could say what's on it.
    lost: bool,
    rows: Rows,
    refused: bool,
    /// How far they jumped in what plays, in seconds, and when.
    jumped: (i32, u32),
    /// For covers.
    waits: Waits,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            page: Page::Shows,
            code: None,
            account: Account::Unknown,
            shows: [NO_SHOW; MAX_SHOWS],
            count: 0,
            known: false,
            choice: Carousel::new(),
            browse: Spring::new(1.0, 24.0),
            looking: None,
            of: 0,
            episodes: [NO_EPISODE; MAX_EPISODES],
            listed: None,
            lost: false,
            rows: Rows::new(122, 4),
            refused: false,
            jumped: (0, 0),
            waits: Waits::new(),
        }
    }

    fn has_one(s: &Services) -> bool {
        s.playback.source == Source::Podcast
    }

    fn choosing(&self, s: &Services) -> bool {
        !AppMain::has_one(s) || self.looking.is_some()
    }

    fn signs_in(&self, s: &Services) -> bool {
        self.code.is_some() && !AppMain::has_one(s) && matches!(self.account, Account::Nobody | Account::Failed | Account::Uninvited)
    }

    fn touch(&mut self, s: &Services) {
        self.looking = self.looking.map(|_| s.now());
    }

    fn tile(&self, art: Option<Image>) -> Tile<'_> {
        art.map_or(Tile::Blank(self.waits.blank), Tile::Picture)
    }

    /// The first thing on screen without its cover.
    fn bare(&self, s: &Services) -> Option<usize> {
        if !self.choosing(s) {
            return s.playback.art.is_none().then_some(MAX_SHOWS);
        }
        let shows = &self.shows[..self.count];
        let near = |i: i32| (self.choice.points_at() + i).rem_euclid(self.count.max(1) as i32) as usize;
        (-1..=1).map(near).find(|i| shows.get(*i).is_some_and(|show| show.art.is_none()))
    }

    fn chosen(&self) -> usize {
        self.choice.points_at().rem_euclid(self.count.max(1) as i32) as usize
    }

    fn play(&mut self, episode: Episode, s: &mut Services) {
        let show = self.shows[self.of];
        (self.refused, self.looking, self.page) = (false, None, Page::Shows);
        s.queue.clear();
        s.expect(Source::Podcast, episode.title.as_str(), show.title.as_str(), show.art);
        s.act(Order::PlayList(episode.id));
    }

    /// Asks for all of the show they chose. The latest is known already.
    fn list(&mut self, s: &mut Services) {
        (self.of, self.page, self.listed, self.lost) = (self.chosen(), Page::Episodes, None, false);
        self.rows.jump(0);
        s.act(Action::Episodes(self.shows[self.of].id));
    }

    fn listed(&self) -> &[Episode] {
        match self.listed {
            Some(n) => &self.episodes[..n],
            None => core::slice::from_ref(&self.shows[self.of].latest),
        }
    }

    fn back(&mut self, s: &Services) {
        self.page = Page::Shows;
        self.touch(s);
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, s: &mut Services) {
        match *e {
            Event::SignIn(code) => self.code = Some(code),
            Event::Account(account) => {
                self.account = account;
                if account == Account::Nobody {
                    (self.count, self.known, self.page) = (0, false, Page::Shows);
                }
            }
            Event::Shows(all) => {
                let (chosen, of) = (self.shows[self.chosen()].id, self.shows[self.of].id);
                let old = self.shows;
                self.known = true;
                self.count = all.len().min(MAX_SHOWS);
                for (to, show) in self.shows.iter_mut().zip(all) {
                    let art = old.iter().find(|o| o.id == show.id).and_then(|o| o.art);
                    *to = Show { id: show.id, title: Str::from(show.title), latest: Episode::from(&show.latest), art };
                }
                // There can be a new order, and they stay with what they looked at.
                let place = |id| self.shows[..self.count].iter().position(|show| show.id == id);
                let (chosen, of) = (place(chosen), place(of));
                self.choice.jump(chosen.unwrap_or(0) as i32);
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
                    self.listed = Some(all.len().min(MAX_EPISODES));
                    self.episodes.iter_mut().zip(all).for_each(|(to, e)| *to = Episode::from(e));
                }
            }
            Event::Refused if s.playback.source == Source::Nothing => {
                self.refused = true;
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, s: &mut Services) {
        (self.page, self.looking, self.refused) = (Page::Shows, None, false);
        self.choice.jump(0);
        self.browse.jump(self.choosing(s) as i32 as f32);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if self.page == Page::Episodes {
            self.touch(s);
            self.rows.turn(by, self.listed().len(), s);
            return true;
        }
        if self.signs_in(s) {
            return true;
        }
        if !self.choosing(s) || self.count == 0 {
            return false;
        }
        self.touch(s);
        self.refused = false;
        self.choice.by(by);
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.touch(s);
        if self.page == Page::Episodes {
            match self.rows.tap(y, self.listed().len()).map(|i| self.listed()[i]) {
                Some(episode) if s.silent().is_none() => self.play(episode, s),
                None if stage::on_pill(x, y) => self.back(s),
                _ => {}
            }
        } else if !self.choosing(s) {
            if stage::on_way(x, y, s, &[SHOWS]).is_some() && self.count > 0 {
                self.looking = Some(s.now());
            } else if let Some(side) = stage::beside(x, y) {
                let by = if side < 0 { -15 } else { 30 };
                let so_far = if s.now().wrapping_sub(self.jumped.1) < JUMPED_MS { self.jumped.0 } else { 0 };
                self.jumped = (so_far + by, s.now());
                s.act(Order::Jump(by));
                s.act(Haptic::Tick);
            } else {
                s.toggle();
            }
        } else if self.count == 0 {
        } else if stage::on_way(x, y, s, &[EPISODES]).is_some() {
            self.list(s);
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else if s.silent().is_none() {
            self.of = self.chosen();
            self.play(self.shows[self.of].latest, s);
        }
    }

    fn plays(&self, s: &Services) -> bool {
        self.page == Page::Shows && !self.signs_in(s) && (AppMain::has_one(s) || self.count > 0 && s.silent().is_none())
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        if self.page == Page::Episodes || self.count == 0 || !self.choosing(s) {
            return false;
        }
        self.touch(s);
        self.choice.drag(dx, NEAR);
        self.refused = false;
        true
    }

    fn drop(&mut self, speed: f32, _s: &mut Services) {
        self.choice.drop(speed, NEAR, 6.0);
    }

    fn swipe(&mut self, to: Swipe, s: &mut Services) {
        if to == Swipe::Right && self.page == Page::Episodes {
            self.back(s);
        }
    }

    fn status(&self, s: &Services) -> Str<48> {
        let on = AppMain::has_one(s) && s.playback.state == State::Playing;
        if on { Str::from(s.playback.title.as_str()) } else { Str::new() }
    }

    fn stays(&self, s: &Services) -> Stays {
        if self.signs_in(s) || self.account == Account::Busy { Stays::Long } else { Stays::Briefly }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if self.looking.is_some_and(|since| !AppMain::has_one(s) || !self.choice.held() && s.now().wrapping_sub(since) > LOOKING_MS) {
            (self.looking, self.page) = (None, Page::Shows);
        }
        let choosing = self.choosing(s);
        self.browse.to = choosing as i32 as f32;
        let jumped = self.jumped.0 != 0;
        if jumped && s.now().wrapping_sub(self.jumped.1) > JUMPED_MS {
            self.jumped.0 = 0;
        }
        let blank = self.waits.tick(self.bare(s), by, s.now());
        self.choice.step(by) | self.browse.step(by) | self.rows.tick(by) | self.looking.is_some() | jumped | blank
    }

    fn ground(&self, s: &Services) -> Option<u16> {
        self.signs_in(s).then_some(PAPER.around)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let p = &s.playback;
        if self.page == Page::Episodes {
            return self.draw_episodes(l, s);
        }
        if self.signs_in(s)
            && let Some(code) = self.code
        {
            stage::code(l, code, PAPER);
            let (title, about) = match self.account {
                Account::Failed => ("That didn\u{2019}t work", "Scan to try again"),
                Account::Uninvited => ("Not invited yet", "Add them to your Spotify app"),
                _ => ("Scan to sign in", "for your podcasts on Spotify"),
            };
            return stage::code_caption(l, title, about);
        }
        let choosing = self.choosing(s);
        let browse = self.browse.at.clamp(0.0, 1.0);
        if self.count == 0 && choosing {
            stage::countdown(l, s);
            stage::tile(l, s.press, Module::Podcasts.icon());
            let (title, about) = match (self.known, self.account) {
                (true, _) => ("No podcasts", "Follow some on Spotify"),
                (_, Account::Busy) => ("Signing in", "Getting your podcasts"),
                (_, Account::Someone) => ("Looking", "for new episodes"),
                _ => ("Podcasts", "They need Wi-Fi"),
            };
            return stage::caption(l, title, about);
        }
        let on = self.choice.points_at();
        stage::tiles(l, self.choice.at.at, lerp(FAR, NEAR, browse), SMALL, s.press, |i| {
            if !choosing && i == on {
                return Some(self.tile(p.art));
            }
            // What plays has no neighbors.
            let show = self.shows[..self.count].get(i.rem_euclid(self.count.max(1) as i32) as usize)?;
            (browse > 0.02).then(|| self.tile(show.art))
        });
        if choosing {
            if s.silent().is_none() && !self.choice.held() && self.choice.at.at == self.choice.at.to {
                stage::play_badge(l);
            }
            let show = &self.shows[self.chosen()];
            let refused = self.refused.then_some("Add Spotify in the Sonos app");
            let about = show.latest.about(s);
            stage::caption(l, show.title.as_str(), s.silent().or(refused).unwrap_or(about.as_str()));
            return stage::ways(l, s, &[EPISODES]);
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
        let hint = match self.listed {
            _ if self.lost => Str::from("Spotify didn\u{2019}t answer"),
            None => Str::from("Looking for more"),
            Some(n) => stage::place(self.rows.at().min(n - 1), n),
        };
        stage::heading(l, crate::text::fit(&assets::TEXT_22, show.title.as_str(), 200).as_str(), hint.as_str());
        let p = &s.playback;
        self.rows.draw(l, all.len(), |i| {
            let on = AppMain::has_one(s) && p.title.as_str() == all[i].title.as_str();
            Row { icon: "", name: all[i].title.as_str(), end: End::Episode { about: all[i].about(s), on } }
        });
    }

    /// Beside what plays, `shown` of 1: a tap there goes on or back a little.
    fn draw_jumps(&self, l: &mut List, shown: f32) {
        let alpha = (stage::SOFT as f32 * shown.clamp(0.0, 1.0)) as u32;
        for (x, glyph, by) in [(MID - 112, assets::BACKWARD, "15"), (MID + 112, assets::FORWARD, "30")] {
            // Pressed, it says how far they got.
            let mut so_far = Str::<8>::new();
            if (self.jumped.0 > 0) == (x > MID) && self.jumped.0 != 0 {
                so_far.number(self.jumped.0.unsigned_abs());
            }
            stage::icon(l, x, stage::TILE_Y, ICONS_38, glyph, WHITE, alpha);
            let by = if so_far.is_empty() { by } else { so_far.as_str() };
            stage::icon(l, x, stage::TILE_Y + 1, TEXT_16, by, WHITE, alpha);
        }
    }
}
