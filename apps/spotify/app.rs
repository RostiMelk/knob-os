use gfx::List;

use crate::anim::{Spring, lerp};
use crate::app::{App, Module};
use crate::services::{Account, Action, Haptic, Services, Source, State};
use crate::stage::{self, Carousel};
use crate::text::Str;

/// How far the cover travels between songs, as far as stations do, and between
/// playlists while choosing one.
const GAP: f32 = 290.0;
const NEAR: f32 = 160.0;
const SMALL: f32 = 0.85;
/// How long the next song can take. After that it probably isn't coming.
const PATIENCE_MS: u32 = 4000;

/// Laid out like the radio: one cover while it plays, with the songs around it
/// a swipe away, and otherwise playlists to turn through.
pub struct AppMain {
    /// The song that's on is at 0.
    row: Carousel,
    /// How many songs further it was asked to go, and when.
    asked: (i32, u32),
    /// Which of `Playback::songs` the row was last lined up with.
    song: u32,
    /// What there is to choose.
    lists: Carousel,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    /// Whether the first of `lists` was a paused song.
    led: bool,
    /// Someone else wants to sign in.
    adding: bool,
    /// And is about to be.
    busy: bool,
}

/// What one of `lists` is.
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
            lists: Carousel::new(),
            browse: Spring::new(1.0, 24.0),
            led: false,
            adding: false,
            busy: false,
        }
    }

    fn has_song(s: &Services) -> bool {
        s.playback.source == Source::Spotify
    }

    fn listening(s: &Services) -> bool {
        AppMain::has_song(s) && matches!(s.playback.state, State::Playing | State::Loading)
    }

    fn choosing(s: &Services) -> bool {
        !AppMain::listening(s) && s.music.count > 0
    }

    /// Whether it has a code to scan on screen.
    fn signs_in(&self, s: &Services) -> bool {
        s.music.code.is_some()
            && s.music.account != Account::Busy
            && (self.adding || !AppMain::has_song(s) && s.music.count == 0 && matches!(s.music.account, Account::Nobody | Account::Failed | Account::Uninvited))
    }

    fn item(i: i32, s: &Services) -> Item {
        let led = AppMain::has_song(s) as i32;
        let n = led + s.music.count as i32 + s.music.code.is_some() as i32;
        match i.rem_euclid(n.max(1)) - led {
            -1 => Item::Song,
            i if (i as usize) < s.music.count => Item::List(i as usize),
            _ => Item::Someone,
        }
    }

    fn chosen(&self, s: &Services) -> Item {
        AppMain::item(self.lists.points_at(), s)
    }

    fn draw_choice(&self, l: &mut List, s: &Services) {
        match self.chosen(s) {
            Item::Song => {
                if !self.lists.held() && self.lists.at.at == self.lists.at.to {
                    stage::play_badge(l);
                }
                stage::playing(l, &s.playback);
            }
            Item::List(i) => {
                let list = &s.music.lists[i];
                let hint = if s.music.refused { "Add Spotify in the Sonos app" } else { "Tap to play" };
                stage::caption(l, list.title.as_str(), hint);
                if !stage::countdown(l, s) {
                    stage::detail(l, list.whose.as_str());
                }
                return;
            }
            Item::Someone => stage::caption(l, "Someone else?", "Tap to sign in"),
        }
        stage::countdown(l, s);
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, s: &mut Services) {
        self.row.jump(0);
        self.asked.0 = 0;
        self.song = s.playback.songs;
        self.led = AppMain::has_song(s);
        self.lists.jump(0);
        self.browse.jump(AppMain::choosing(s) as i32 as f32);
        self.adding = false;
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if core::mem::take(&mut self.adding) {
            return true;
        }
        if !AppMain::choosing(s) {
            return false;
        }
        self.lists.by(by);
        s.music.refused = false;
        s.act(Action::Haptic(Haptic::Tick));
        true
    }

    fn tap(&mut self, x: i32, _y: i32, s: &mut Services) {
        if core::mem::take(&mut self.adding) {
        } else if !AppMain::choosing(s) {
            s.toggle();
        } else if let Some(side) = stage::beside(x) {
            self.turn(side, s);
        } else {
            match self.chosen(s) {
                Item::Song => s.toggle(),
                Item::List(i) => s.play_list(i),
                Item::Someone => {
                    self.adding = true;
                    s.music.account = Account::Someone;
                }
            }
        }
    }

    fn plays(&self, s: &Services) -> bool {
        !self.signs_in(s) && (AppMain::has_song(s) || s.playback.room_count > 0)
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        if self.signs_in(s) {
            return false;
        }
        if AppMain::choosing(s) {
            self.lists.drag(dx, NEAR);
            return true;
        }
        if AppMain::has_song(s) {
            self.row.drag(dx, GAP);
        }
        AppMain::has_song(s)
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        // Whichever was dragged: it could have started playing meanwhile.
        self.lists.drop(speed, NEAR, 6.0);
        if !self.row.held() {
            return;
        }
        self.row.drop(speed, GAP, 1.0);
        let by = self.row.points_at() - self.asked.0;
        if by != 0 {
            s.act(Action::Skip(by));
            self.asked = (self.asked.0 + by, s.now());
        }
    }

    fn status(&self, s: &Services) -> Str<48> {
        let on = AppMain::has_song(s) && s.playback.state == State::Playing;
        if on { Str::from(s.playback.title.as_str()) } else { Str::new() }
    }

    fn waits(&self, s: &Services) -> bool {
        self.signs_in(s) || s.music.account == Account::Busy
    }

    fn tick(&mut self, dt: u32, s: &mut Services) -> bool {
        if self.song != s.playback.songs {
            self.song = s.playback.songs;
            self.row.shift(-self.asked.0);
            self.asked.0 = 0;
        }
        match s.music.account {
            Account::Busy => self.busy = true,
            Account::Failed | Account::Uninvited if self.busy => (self.busy, self.adding) = (false, true),
            Account::Someone if self.busy => (self.busy, self.adding) = (false, false),
            _ => {}
        }
        let led = AppMain::has_song(s);
        if led != self.led {
            self.led = led;
            // It joined or left the row, in front of the others.
            self.lists.shift(if led { 1 } else { -1 });
        }
        self.browse.to = AppMain::choosing(s) as i32 as f32;
        if AppMain::listening(s) && self.browse.at <= 0.0 && !self.lists.held() {
            // Next time it's this song that's in the middle.
            self.lists.jump(0);
        }
        let waits = self.asked.0 != 0;
        if waits && !self.row.held() && s.now().wrapping_sub(self.asked.1) > PATIENCE_MS {
            self.row.at.to = 0.0;
            self.asked.0 = 0;
        }
        self.row.step(dt) | self.lists.step(dt) | self.browse.step(dt) | waits
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let p = &s.playback;
        let stand_in = Module::Spotify.icon();
        if self.signs_in(s)
            && let Some(code) = s.music.code
        {
            stage::code(l, code);
            let (title, about) = match s.music.account {
                Account::Failed => ("That didn\u{2019}t work", "Scan to try again"),
                Account::Uninvited => ("Not invited yet", "Add them to your Spotify app"),
                _ => ("Scan to sign in", "for your playlists"),
            };
            return stage::code_caption(l, title, about);
        }
        if s.music.account == Account::Busy && !AppMain::listening(s) {
            stage::countdown(l, s);
            stage::tile(l, s.press, stand_in);
            return stage::caption(l, "Signing in", "Getting your playlists");
        }
        let choosing = AppMain::choosing(s);
        let browse = self.browse.at.clamp(0.0, 1.0);
        if s.music.count > 0 && (choosing || browse > 0.02) {
            let on = self.lists.points_at();
            stage::tiles(l, self.lists.at.at, lerp(GAP, NEAR, browse), SMALL, s.press, |i| {
                Some(match AppMain::item(i, s) {
                    _ if !choosing && i == on => p.art,
                    Item::Song => p.art,
                    Item::List(i) => s.music.lists[i].art,
                    Item::Someone => None,
                }.unwrap_or(stand_in))
            });
            if choosing {
                return self.draw_choice(l, s);
            }
            stage::countdown(l, s);
            return stage::playing(l, p);
        }
        stage::countdown(l, s);
        if !AppMain::has_song(s) {
            stage::tile(l, s.press, stand_in);
            return stage::caption(l, "Nothing playing", "Start something on your phone");
        }
        stage::tiles(l, self.row.at.at, GAP, SMALL, s.press, |i| {
            let cover = match i {
                -1 => p.around[0],
                0 => p.art,
                1 => p.around[1],
                _ => return None,
            };
            Some(cover.unwrap_or(stand_in))
        });
        if p.state == State::Paused && !self.row.held() && self.row.at.at == 0.0 {
            stage::play_badge(l);
        }
        stage::playing(l, p);
    }
}
