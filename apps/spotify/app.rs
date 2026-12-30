use gfx::{Align, Code, Image, List, Rect, W, rgb};

use crate::WHITE;
use crate::anim::{Spring, Step, lerp};
use crate::app::{App, Module, Stays};
use crate::assets::{self, ICONS_18, ICONS_26, TEXT_16};
use crate::host::{Account, Event, Haptic, MAX_LISTS, MAX_PEOPLE, Order, Source, State};
use crate::services::{Place, Services};
use crate::stage::{self, Carousel, FAR, NEAR, Person, SMALL, Tile};
use crate::text::Str;

/// How long the playlists stay over what plays, untouched.
const LOOKING_MS: u32 = 8000;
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
    let colors = [0xE0568B, 0x3D7DE0, 0xE08A2E, 0x7C5CE0, 0x2FA37C];
    let mut all = [Person { name: Str::new(), picture: None, color: 0 }; MAX_PEOPLE];
    let mut i = 0;
    while i < all.len() {
        all[i].color = rgb(colors[i]);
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
    code: Option<&'static Code>,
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
    /// Choosing while something plays, and when that was last touched.
    looking: Option<u32>,
    /// Someone else wants to sign in.
    adding: bool,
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
            code: None,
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
            looking: None,
            adding: false,
        }
    }

    fn has_song(s: &Services) -> bool {
        s.playback.source == Source::Spotify
    }

    fn listening(s: &Services) -> bool {
        AppMain::has_song(s) && s.playback.state.is_on()
    }

    fn choosing(&self, s: &Services) -> bool {
        self.count > 0 && (!AppMain::listening(s) || self.looking.is_some())
    }

    /// Where to go from what's playing. Songs only if the speakers have them:
    /// what a phone plays on them, only the phone knows.
    fn ways(&self, s: &Services) -> &'static [Way] {
        if !AppMain::has_song(s) {
            return &[];
        }
        let nobody = self.code.is_some() && matches!(self.account, Account::Nobody | Account::Failed | Account::Uninvited);
        match (s.queue.of > 1, self.count > 0, nobody) {
            (true, true, _) => &[Way::Songs, Way::Lists],
            (false, true, _) => &[Way::Lists],
            (true, false, true) => &[Way::Songs, Way::SignIn],
            (false, false, true) => &[Way::SignIn],
            (true, false, false) => &[Way::Songs],
            (false, false, false) => &[],
        }
    }

    /// The song is on its way: the row has moved there already.
    fn skipped(&mut self, by: i32, s: &mut Services) {
        s.act(Order::Skip(by));
        self.asked = (self.asked.0 + by, s.now());
    }

    fn play(&mut self, i: usize, s: &mut Services) {
        let Playlist { id, title, art, .. } = self.lists[i];
        (self.refused, self.tried) = (false, i);
        s.queue.clear();
        s.expect(Source::Spotify, title.as_str(), "", art);
        s.act(Order::PlayList(id));
    }

    fn touch(&mut self, s: &Services) {
        self.looking = self.looking.map(|_| s.now());
    }

    /// Whether it has a code to scan on screen.
    fn signs_in(&self, s: &Services) -> bool {
        self.code.is_some()
            && self.account != Account::Busy
            && (self.adding || !AppMain::has_song(s) && self.count == 0 && matches!(self.account, Account::Nobody | Account::Failed | Account::Uninvited))
    }

    fn item(&self, i: i32, s: &Services) -> Item {
        let led = AppMain::has_song(s) as i32;
        let n = led + self.count as i32 + self.code.is_some() as i32;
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
        if s.silent().is_none() && !self.choice.held() && self.choice.at.at == self.choice.at.to {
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
                    stage::detail(l, "Tap to add someone");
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
            Event::SignIn(code) => self.code = Some(code),
            Event::Account(account) => {
                if self.account == Account::Busy {
                    self.adding = matches!(account, Account::Failed | Account::Uninvited);
                }
                if account == Account::Nobody {
                    self.count = 0;
                }
                self.account = account;
            }
            Event::Playlists { people, lists } => {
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
                self.looking = Some(s.now());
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
        self.looking = None;
        self.refused = false;
        self.browse.jump(self.choosing(s) as i32 as f32);
        self.adding = false;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if self.signs_in(s) {
            return true;
        }
        if !self.choosing(s) {
            return false;
        }
        self.touch(s);
        self.choice.by(by);
        self.refused = false;
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.touch(s);
        if core::mem::take(&mut self.adding) {
        } else if !self.choosing(s) {
            let ways = self.ways(s);
            if let Some(way) = on_way(x, y, s, ways) {
                match way {
                    Way::Songs => s.go = Some(Place::Songs),
                    Way::Lists => {
                        self.choice.jump(0);
                        self.looking = Some(s.now());
                    }
                    Way::SignIn => self.adding = true,
                }
            } else if let Some(side) = stage::beside(x).filter(|_| AppMain::has_song(s)) {
                self.row.by(side);
                self.skipped(side, s);
            } else {
                s.toggle();
            }
        } else if let Some(side) = stage::beside(x) {
            self.turn(side, s);
        } else {
            match self.chosen(s) {
                Item::Song if AppMain::listening(s) => self.looking = None,
                Item::Song => s.toggle(),
                Item::List(_) if s.silent().is_some() => {}
                Item::List(i) => {
                    self.looking = None;
                    self.play(i, s);
                }
                Item::Someone => {
                    self.adding = true;
                    self.account = Account::Someone;
                }
            }
        }
    }

    fn plays(&self, s: &Services) -> bool {
        !self.signs_in(s) && (AppMain::has_song(s) || s.silent().is_none())
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        if self.signs_in(s) {
            return false;
        }
        self.touch(s);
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

    fn status(&self, s: &Services) -> Str<48> {
        let on = AppMain::has_song(s) && s.playback.state == State::Playing;
        if on { Str::from(s.playback.title.as_str()) } else { Str::new() }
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
            let others = self.count as i32 + self.code.is_some() as i32;
            let at = self.choice.points_at();
            let place = at.rem_euclid((others + self.led as i32).max(1));
            match place + led as i32 - self.led as i32 {
                -1 => self.choice.jump(0),
                to => self.choice.shift(to - at),
            }
            self.led = led;
        }
        if self.looking.is_some_and(|since| {
            !AppMain::listening(s) && !self.refused || !self.adding && !self.choice.held() && s.now().wrapping_sub(since) > LOOKING_MS
        }) {
            self.looking = None;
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
        self.row.step(by) | self.choice.step(by) | self.browse.step(by) | waits | self.looking.is_some()
    }

    fn ground(&self, s: &Services) -> Option<u16> {
        self.signs_in(s).then_some(PAPER.around)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let p = &s.playback;
        let stand_in = Module::Spotify.icon();
        if self.signs_in(s)
            && let Some(code) = self.code
        {
            stage::code(l, code, PAPER);
            let (title, about) = match self.account {
                Account::Failed => ("That didn\u{2019}t work", "Scan to try again"),
                Account::Uninvited => ("Not invited yet", "Add them to your Spotify app"),
                _ if self.adding => ("Scan to sign in", "Tap to go back"),
                _ => ("Scan to sign in", "for your playlists"),
            };
            return stage::code_caption(l, title, about);
        }
        if self.account == Account::Busy && !AppMain::listening(s) {
            stage::countdown(l, s);
            stage::tile(l, s.press, stand_in);
            return stage::caption(l, "Signing in", "Getting your playlists");
        }
        let choosing = self.choosing(s);
        let browse = self.browse.at.clamp(0.0, 1.0);
        if self.count > 0 && (choosing || browse > 0.02) {
            let on = self.choice.points_at();
            stage::tiles(l, self.choice.at.at, lerp(FAR, NEAR, browse), SMALL, s.press, |i| {
                let art = match self.item(i, s) {
                    _ if !choosing && i == on => p.art,
                    Item::Song => p.art,
                    Item::List(i) => self.lists[i].art,
                    Item::Someone => return Some(Tile::People(self.people())),
                };
                Some(Tile::Picture(art.unwrap_or(stand_in)))
            });
            if choosing {
                return self.draw_choice(l, s);
            }
            draw_ways(l, s, self.ways(s));
            return stage::playing(l, p);
        }
        draw_ways(l, s, self.ways(s));
        if !AppMain::has_song(s) {
            stage::tile(l, s.press, stand_in);
            return stage::caption(l, "Nothing playing", "Start something on your phone");
        }
        stage::tiles(l, self.row.at.at, FAR, SMALL, s.press, |i| {
            let cover = p.art.filter(|_| i == 0).or_else(|| s.queue.next(i)?.cover?.large);
            Some(cover.unwrap_or(stand_in))
        });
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
const WAYS_Y: i32 = 314;

/// Something to open from under what plays.
#[derive(Clone, Copy)]
enum Way {
    Songs,
    Lists,
    SignIn,
}

impl Way {
    fn label(self) -> &'static str {
        match self {
            Way::Songs => "Songs",
            Way::Lists => "Playlists",
            Way::SignIn => "Sign in",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Way::Songs => assets::MUSIC,
            Way::Lists => assets::LIST,
            Way::SignIn => assets::PERSON,
        }
    }

    /// Its icon does while the timer needs room.
    fn width(self, s: &Services) -> i32 {
        if s.timer.left > 0 { 40 } else { TEXT_16.measure(self.label()) + 26 }
    }
}

const BETWEEN: i32 = 8;
const TIME_W: i32 = 48;

fn ways_start(s: &Services, ways: &[Way]) -> i32 {
    let time = if s.timer.left > 0 { TIME_W + BETWEEN } else { 0 };
    MID - (ways.iter().map(|w| w.width(s) + BETWEEN).sum::<i32>() - BETWEEN - time) / 2
}

fn draw_ways(l: &mut List, s: &Services, ways: &[Way]) {
    if ways.is_empty() {
        stage::countdown(l, s);
        return;
    }
    let mut x = ways_start(s, ways);
    if s.timer.left > 0 {
        l.offset = (x - BETWEEN - TIME_W / 2 - MID, WAYS_Y - stage::DETAIL_Y);
        stage::countdown(l, s);
        l.offset = (0, 0);
    }
    for way in ways {
        let w = way.width(s);
        stage::veil(l, Rect::sized(x, WAYS_Y - 15, w, 30), 15, 3);
        if s.timer.left > 0 {
            stage::icon(l, x + w / 2, WAYS_Y, ICONS_18, way.icon(), WHITE, stage::SOFT);
        } else {
            l.text_at(x + w / 2, WAYS_Y - TEXT_16.line_height() / 2, Align::Center, TEXT_16, way.label(), WHITE, stage::SOFT);
        }
        x += w + BETWEEN;
    }
}

/// Which of them a finger is on.
fn on_way(x: i32, y: i32, s: &Services, ways: &[Way]) -> Option<Way> {
    let mut left = ways_start(s, ways) - BETWEEN / 2;
    // Fingers are wider than what they aim for, and there's nothing beside.
    let (first, last) = (left - 20, ways.len().checked_sub(1)?);
    if y <= stage::LINE_Y + 6 || x < first {
        return None;
    }
    for (i, way) in ways.iter().enumerate() {
        left += way.width(s) + BETWEEN;
        if x < left + if i == last { 20 } else { 0 } {
            return Some(*way);
        }
    }
    None
}

/// Beside what plays, `shown` of 1: a tap there goes to another song.
fn draw_skips(l: &mut List, shown: f32) {
    let alpha = (stage::SOFT as f32 * shown.clamp(0.0, 1.0)) as u32;
    for (x, glyph) in [(MID - 108, assets::PREVIOUS), (MID + 108, assets::NEXT)] {
        stage::icon(l, x, stage::TILE_Y, ICONS_26, glyph, WHITE, alpha);
    }
}
