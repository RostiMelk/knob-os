use gfx::{Image, List, W, rgb};

use crate::WHITE;
use crate::anim::{Spring, Step};
use crate::app::{App, Module, Stays};
use crate::assets::{self, ICONS_26};
use crate::color::Tint;
use crate::ground::Ground;
use crate::host::{Account, Action, Event, Haptic, MAX_LISTS, MAX_PEOPLE, Order, Source, State};
use crate::services::{Place, Services};
use crate::stage::{self, Carousel, FAR, Looking, NEAR, Person, Row, Rows, SMALL, Tile, Waits, live};
use crate::text::Str;

/// How long the next song can take. After that it probably isn't coming.
const PATIENCE_MS: u32 = 4000;

const PAPER: stage::Paper = stage::Paper { card: rgb(0xD9F7E2), ink: rgb(0x0A3D1F), around: rgb(0x0A1A10) };

#[derive(Clone, Copy)]
struct Playlist {
    id: u32,
    title: Str<48>,
    about: Str<48>,
    whose: u8,
    art: Option<Image>,
}

const NO_LIST: Playlist = Playlist { id: 0, title: Str::new(), about: Str::new(), whose: 0, art: None };

const PEOPLE: [Person; MAX_PEOPLE] = {
    let mut all = [Person { name: Str::new(), picture: None, color: 0 }; MAX_PEOPLE];
    let mut i = 0;
    while i < all.len() {
        all[i].color = stage::COLORS[i];
        i += 1;
    }
    all
};

/// Laid out like the radio: one cover while it plays, with the songs around it
/// a swipe away, and otherwise playlists to turn through. Those are a tap away
/// while it plays, too.
pub struct AppMain {
    /// The song that's on is at 0.
    row: Carousel,
    /// How many songs further it was asked to go, and when.
    asked: (i32, u32),
    /// Which of `Playback::songs` the row was last lined up with.
    song: u32,
    /// Leads a phone to where people sign in.
    account: Account,
    /// Who's signed in, and how many of them.
    people: [Person; MAX_PEOPLE],
    signed_in: usize,
    lists: [Playlist; MAX_LISTS],
    count: usize,
    /// The last one that was asked for, and whether the speakers turned it down.
    tried: usize,
    refused: bool,
    /// What there is to choose: the playlists, and a little more.
    choice: Carousel,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    /// Whether the first choice was a paused song.
    led: bool,
    looking: Looking,
    page: Page,
    rows: Rows,
    /// Someone else wants to sign in.
    adding: bool,
    /// For covers.
    waits: Waits,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Music,
    /// Who's signed in.
    People,
    /// One of them.
    Person(usize),
}

/// What one of the choices is.
#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// Paused, and it could go on.
    Song,
    List(usize),
    Someone,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain {
            row: Carousel::new(),
            asked: (0, 0),
            song: 0,
            account: Account::Unknown,
            people: PEOPLE,
            signed_in: 0,
            lists: [NO_LIST; MAX_LISTS],
            count: 0,
            refused: false,
            tried: 0,
            choice: Carousel::new(),
            browse: Spring::new(1.0, 24.0),
            led: false,
            looking: Looking::new(),
            page: Page::Music,
            rows: Rows::new(102, 4),
            adding: false,
            waits: Waits::new(),
        }
    }

    /// What's at `i` while choosing.
    fn choice(&self, i: i32, s: &Services) -> Tile<'_> {
        self.waits.tile(match self.item(i, s) {
            Item::Song => s.playback.art,
            Item::List(i) => self.lists[i].art,
            Item::Someone => return Tile::People(self.people()),
        })
    }

    /// The song that's on, or one around it.
    fn song(&self, i: i32, s: &Services) -> Tile<'_> {
        self.waits.tile(s.playback.art.filter(|_| i == 0).or_else(|| s.queue.next(i)?.cover?.large))
    }

    /// The first thing on screen without its cover.
    fn bare(&self, s: &Services) -> Option<usize> {
        let blank = |tile| matches!(tile, Tile::Blank(_));
        if self.choosing(s) {
            let at = self.choice.points_at();
            return (at - 1..=at + 1).find(|i| blank(self.choice(*i, s))).map(|i| i as usize);
        }
        let i = self.row.points_at();
        (AppMain::has_song(s) && blank(self.song(i, s))).then_some(i as usize)
    }

    fn has_song(s: &Services) -> bool {
        s.playback.source == Source::Spotify
    }

    fn listening(s: &Services) -> bool {
        AppMain::has_song(s) && s.playback.state.is_on()
    }

    fn choosing(&self, s: &Services) -> bool {
        self.count > 0 && (!AppMain::listening(s) || self.looking.is_on())
    }

    /// Where to go from what's playing. Songs only if the speakers have them:
    /// what a phone plays on them, only the phone knows.
    fn ways(&self, s: &Services) -> &'static [stage::Way] {
        if !AppMain::has_song(s) {
            return &[];
        }
        let nobody = s.codes.is_some() && self.account.is_out();
        match (s.queue.of > 1, self.count > 0, nobody) {
            (true, true, _) => &[SONGS, LISTS],
            (false, true, _) => &[LISTS],
            (true, false, true) => &[SONGS, SIGN_IN],
            (false, false, true) => &[SIGN_IN],
            (true, false, false) => &[SONGS],
            (false, false, false) => &[],
        }
    }

    /// The song is on its way: the row has moved there already.
    fn skipped(&mut self, by: i32, s: &mut Services) {
        s.act(Order::Skip(by));
        s.playback.skips(by < 0);
        self.asked = (self.asked.0 + by, s.now());
    }

    fn play(&mut self, i: usize, s: &mut Services) {
        let Playlist { id, title, art, .. } = self.lists[i];
        (self.refused, self.tried) = (false, i);
        s.queue.clear();
        s.expect(Source::Spotify, title.as_str(), "", art);
        s.act(Order::PlayList(id));
    }

    /// Whether it has a code to scan on screen.
    fn signs_in(&self, s: &Services) -> bool {
        s.codes.is_some()
            && self.account != Account::Busy
            && (self.adding || !AppMain::has_song(s) && self.count == 0 && self.account.is_out())
    }

    fn item(&self, i: i32, s: &Services) -> Item {
        let led = AppMain::has_song(s) as i32;
        let n = led + self.count as i32 + s.codes.is_some() as i32;
        match i.rem_euclid(n.max(1)) - led {
            -1 => Item::Song,
            i if (i as usize) < self.count => Item::List(i as usize),
            _ => Item::Someone,
        }
    }

    fn chosen(&self, s: &Services) -> Item {
        self.item(self.choice.points_at(), s)
    }

    /// Once the row has come to rest: a tap plays what's in the middle.
    fn offer(&self, l: &mut List, s: &Services) {
        if s.silent().is_none() && self.choice.rests() {
            stage::play_badge(l);
        }
    }

    fn people(&self) -> &[Person] {
        &self.people[..self.signed_in]
    }

    /// As one would say it.
    fn names(&self) -> Str<64> {
        let mut out = Str::new();
        for (i, person) in self.people().iter().enumerate() {
            out.push(match self.signed_in - i {
                _ if i == 0 => "",
                1 => " and ",
                _ => ", ",
            });
            out.push(person.name.as_str());
        }
        out
    }

    /// How long the list of them is, with a row to add one while there's room.
    fn rows(&self) -> usize {
        MAX_PEOPLE.min(self.signed_in + 1)
    }

    fn sign_in(&mut self) {
        self.adding = true;
        self.account = Account::Someone;
    }

    /// They're gone right away, with what only they play. The rest follows.
    fn sign_out(&mut self, i: usize, s: &mut Services) {
        s.act(Action::SignOut(i as u8));
        self.people[i..self.signed_in].rotate_left(1);
        self.signed_in -= 1;
        let mut left = 0;
        for at in 0..self.count {
            let mut list = self.lists[at];
            let before = list.whose & ((1 << i) - 1);
            let whose = before | (list.whose >> 1 & !((1 << i) - 1));
            if list.whose == 0 || whose != 0 {
                list.whose = whose;
                self.lists[left] = list;
                left += 1;
            }
        }
        self.count = left;
        self.choice.jump(0);
        self.page = Page::People;
        if self.signed_in == 0 {
            (self.count, self.account, self.page) = (0, Account::Nobody, Page::Music);
        }
    }

    fn draw_people(&self, l: &mut List, s: &Services) {
        if let Page::Person(i) = self.page {
            let person = &self.people[i];
            stage::title(l, person.name.as_str());
            stage::tiles(l, 0.0, FAR, SMALL, 0.0, |i| (i == 0).then_some(Tile::People(core::slice::from_ref(person))));
            stage::LEFT.draw(l, s, "", "Back", None);
            return stage::RIGHT.draw(l, s, "", "Sign out", None);
        }
        stage::title(l, "Signed in");
        self.rows.draw(l, self.rows(), |i| match self.people().get(i) {
            Some(person) => Row::person(person),
            None => Row::new("Add someone").icon(assets::PLUS),
        });
    }

    fn draw_choice(&self, l: &mut List, s: &Services) {
        match self.chosen(s) {
            Item::Song => {
                if !AppMain::listening(s) {
                    self.offer(l, s);
                }
                stage::playing(l, &s.playback);
            }
            Item::List(i) => {
                let list = &self.lists[i];
                self.offer(l, s);
                let refused = self.refused.then_some("Add Spotify in the Sonos app");
                match s.silent().or(refused) {
                    Some(trouble) => stage::caption(l, list.title.as_str(), trouble),
                    None => stage::caption_by(l, list.title.as_str(), list.about.as_str(), self.people(), list.whose),
                }
                if !stage::countdown(l, s) {
                    stage::detail(l, stage::place(i, self.count).as_str());
                }
                return;
            }
            Item::Someone => {
                stage::caption(l, self.names().as_str(), "Signed in");
                if !stage::countdown(l, s) {
                    stage::detail(l, "Add or sign out");
                }
                return;
            }
        }
        stage::countdown(l, s);
    }
}

impl App for AppMain {
    fn event(&mut self, e: &Event, s: &mut Services) {
        match *e {
            Event::Account(account) => {
                if account == Account::Busy {
                    self.page = Page::Music;
                }
                if self.account == Account::Busy {
                    self.adding = matches!(account, Account::Failed | Account::Uninvited);
                }
                if account == Account::Nobody {
                    self.count = 0;
                }
                self.account = account;
            }
            Event::Playlists { people, lists } => {
                if people.len() != self.signed_in && self.page != Page::Music {
                    self.page = Page::People;
                }
                self.signed_in = people.len().min(MAX_PEOPLE);
                for (to, name) in self.people.iter_mut().zip(people) {
                    let name = Str::from(name);
                    to.picture = to.picture.filter(|_| to.name == name);
                    to.name = name;
                }
                self.count = lists.len().min(MAX_LISTS);
                for (to, list) in self.lists.iter_mut().zip(lists) {
                    // Asked again, it's mostly the same.
                    let art = to.art.filter(|_| to.id == list.id);
                    *to = Playlist { id: list.id, title: Str::from(list.title), about: Str::from(list.about), whose: list.whose, art };
                }
            }
            Event::Cover(i, art) => {
                if let Some(list) = self.lists.get_mut(i as usize) {
                    list.art = Some(art);
                }
            }
            Event::Face(i, picture) => {
                if let Some(person) = self.people.get_mut(i as usize) {
                    person.picture = Some(picture);
                }
            }
            Event::Refused => {
                self.refused = true;
                // Back to the one that was tried, for as long as it takes to
                // read why.
                self.choice.jump(self.tried as i32 + self.led as i32);
                self.looking.start(s.now());
            }
            _ => {}
        }
    }

    fn enter(&mut self, _asked: bool, s: &mut Services) {
        self.row.jump(0);
        self.asked.0 = 0;
        self.song = s.playback.songs;
        self.led = AppMain::has_song(s);
        self.choice.jump(0);
        self.looking.stop();
        self.page = Page::Music;
        self.refused = false;
        self.browse.jump(self.choosing(s) as i32 as f32);
        self.adding = false;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if self.signs_in(s) {
            return true;
        }
        self.looking.touch(s.now());
        if self.page != Page::Music {
            if self.page == Page::People {
                self.rows.turn(by, self.rows(), s);
            }
            return true;
        }
        if !self.choosing(s) {
            return false;
        }
        self.choice.by(by);
        self.refused = false;
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.looking.touch(s.now());
        if core::mem::take(&mut self.adding) || self.signs_in(s) {
        } else if let Page::Person(i) = self.page {
            match stage::on_button(x, y, &stage::ANSWERS) {
                Some(stage::RIGHT) => self.sign_out(i, s),
                Some(_) => self.back(s),
                None => {}
            }
        } else if self.page == Page::People {
            match self.rows.tap(y, self.rows()) {
                Some(i) if i < self.signed_in => self.page = Page::Person(i),
                Some(_) => self.sign_in(),
                None => {}
            }
        } else if !self.choosing(s) {
            let ways = self.ways(s);
            if let Some(way) = stage::on_way(x, y, s, ways) {
                match way {
                    SONGS => s.go = Some(Place::Songs),
                    LISTS => {
                        self.choice.jump(0);
                        self.looking.start(s.now());
                    }
                    _ => self.adding = true,
                }
            } else if let Some(side) = stage::beside(x, y).filter(|_| AppMain::has_song(s)) {
                self.row.by(side);
                self.skipped(side, s);
            } else {
                s.toggle();
            }
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else {
            match self.chosen(s) {
                Item::Song if AppMain::listening(s) => self.looking.stop(),
                Item::Song => s.toggle(),
                Item::List(_) if s.silent().is_some() => {}
                Item::List(i) => {
                    self.looking.stop();
                    self.play(i, s);
                }
                Item::Someone => {
                    self.page = Page::People;
                    self.rows.jump(0);
                }
            }
        }
    }

    fn plays(&self, s: &Services) -> bool {
        self.page == Page::Music && !self.signs_in(s) && (AppMain::has_song(s) || s.silent().is_none())
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        if self.signs_in(s) || self.page != Page::Music {
            return false;
        }
        self.looking.touch(s.now());
        if self.choosing(s) {
            self.choice.drag(dx, NEAR);
            self.refused = false;
            return true;
        }
        if AppMain::has_song(s) {
            self.row.drag(dx, FAR);
        }
        AppMain::has_song(s)
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        // Whichever was dragged: it could have started playing meanwhile.
        self.choice.drop(speed, NEAR, 6.0);
        if !self.row.held() {
            return;
        }
        self.row.drop(speed, FAR, 1.0);
        let by = self.row.points_at() - self.asked.0;
        if by != 0 {
            self.skipped(by, s);
        }
    }

    fn list(&mut self, _s: &Services) -> Option<(&mut Rows, usize)> {
        let count = self.rows();
        (self.page == Page::People && !self.adding).then_some((&mut self.rows, count))
    }

    fn back(&mut self, s: &mut Services) {
        self.looking.touch(s.now());
        if !core::mem::take(&mut self.adding) {
            self.page = if let Page::Person(_) = self.page { Page::People } else { Page::Music };
        }
    }

    fn pictured(&self, s: &Services) -> bool {
        !AppMain::has_song(s)
    }

    fn badge(&self) -> Option<usize> {
        Some(assets::SPOTIFY_BADGE)
    }

    fn live(&self, l: &mut List, s: &Services) {
        live::along(l, s, self.tint(s).unwrap_or(Module::Spotify.tint()));
    }

    /// Around what plays, or is paused.
    fn tint(&self, s: &Services) -> Option<Tint> {
        Some(s.playback.tint).filter(|tint| AppMain::has_song(s) && *tint != Tint::PLAIN)
    }

    fn status(&self, s: &Services) -> Str<48> {
        s.playback.heard(Source::Spotify)
    }

    fn stays(&self, s: &Services) -> Stays {
        if self.signs_in(s) || self.account == Account::Busy { Stays::Long } else { Stays::Briefly }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if self.song != s.playback.songs {
            self.song = s.playback.songs;
            self.row.shift(-self.asked.0);
            self.asked.0 = 0;
        }
        let led = AppMain::has_song(s);
        if led != self.led {
            // It joined or left the row, in front of the others.
            self.choice.led(self.led, led, self.count + s.codes.is_some() as usize);
            self.led = led;
        }
        let busy = self.adding || self.page != Page::Music || self.choice.held();
        if !AppMain::listening(s) && !self.refused || !busy && self.looking.is_over(s.now()) {
            self.looking.stop();
        }
        self.browse.to = self.choosing(s) as i32 as f32;
        if !self.choosing(s) && self.browse.at <= 0.0 && !self.choice.held() {
            // Next time it's this song that's in the middle.
            self.choice.jump(0);
        }
        let waits = self.asked.0 != 0;
        if waits && !self.row.held() && s.now().wrapping_sub(self.asked.1) > PATIENCE_MS {
            self.row.at.to = 0.0;
            self.asked.0 = 0;
        }
        let blank = self.waits.tick(self.bare(s), by, s.now());
        self.row.step(by) | self.choice.step(by) | self.browse.step(by) | self.rows.tick(by) | waits | self.looking.is_on() | blank
    }

    fn ground(&self, s: &Services) -> Option<Ground> {
        self.signs_in(s).then_some(Ground::Plain(PAPER.around))
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let p = &s.playback;
        if self.signs_in(s)
            && let Some(codes) = s.codes
        {
            return stage::sign_in(l, codes.spotify, PAPER, self.account, if self.adding { "Tap to go back" } else { "for your playlists" });
        }
        if self.page != Page::Music {
            return self.draw_people(l, s);
        }
        if self.account == Account::Busy && !AppMain::listening(s) {
            stage::countdown(l, s);
            stage::tile(l, s.press, Module::Spotify.icon());
            return stage::caption(l, "Signing in", "Getting your playlists");
        }
        let choosing = self.choosing(s);
        let browse = self.browse.at;
        if self.count > 0 && (choosing || browse > 0.02) {
            let on = self.choice.points_at();
            stage::tiles(l, self.choice.at.at, stage::gap(browse), SMALL, if choosing { s.press } else { s.give() }, |i| {
                Some(if !choosing && i == on { self.waits.tile(p.art) } else { self.choice(i, s) })
            });
            if choosing {
                return self.draw_choice(l, s);
            }
            stage::ways(l, s, self.ways(s));
            return stage::playing(l, p);
        }
        stage::ways(l, s, self.ways(s));
        if !AppMain::has_song(s) {
            stage::tile(l, s.press, Module::Spotify.icon());
            return stage::caption(l, "Nothing playing", s.offline().unwrap_or("Start something on your phone"));
        }
        stage::tiles(l, self.row.at.at, FAR, SMALL, s.give(), |i| Some(self.song(i, s)));
        if !self.row.held() {
            draw_skips(l, 1.0 - (self.row.at.at - self.row.at.to).abs() * 8.0);
        }
        if p.state == State::Paused && !self.row.held() && self.row.at.at == 0.0 {
            stage::play_badge(l);
        }
        stage::playing(l, p);
    }
}

const MID: i32 = W / 2;

const SONGS: stage::Way = stage::Way { icon: assets::MUSIC, label: "Songs" };
const LISTS: stage::Way = stage::Way { icon: assets::LIST, label: "Playlists" };
const SIGN_IN: stage::Way = stage::Way { icon: assets::PERSON, label: "Sign in" };

/// Beside what plays, `shown` of 1: a tap there goes to another song.
fn draw_skips(l: &mut List, shown: f32) {
    let alpha = (stage::SOFT as f32 * shown.clamp(0.0, 1.0)) as u32;
    for (x, glyph) in [(MID - 108, assets::PREVIOUS), (MID + 108, assets::NEXT)] {
        stage::icon(l, x, stage::TILE_Y, ICONS_26, glyph, WHITE, alpha);
    }
}
