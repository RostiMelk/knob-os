use gfx::List;

use crate::anim::{Spring, lerp};
use crate::app::{App, Module};
use crate::assets::STATIONS;
use crate::services::{Action, Haptic, Preferences, Services, Source, State};
use crate::stage::{self, Carousel};
use crate::text::Str;

/// Between logos while browsing, and while the neighbors hide off screen.
const NEAR: f32 = 160.0;
const FAR: f32 = 290.0;
const SMALL: f32 = 0.85;

/// A station list. While one plays, a tap stops it, and with nothing to turn up
/// or down the knob goes through the others. Where the sound comes out is
/// another app's business.
pub struct AppMain {
    row: Carousel,
    /// Until someone turns it, it's at the station from last time.
    turned: bool,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { row: Carousel::new(), turned: false, browse: Spring::new(1.0, 24.0) }
    }

    fn center(&self) -> usize {
        self.row.points_at().rem_euclid(STATIONS.len() as i32) as usize
    }

    fn gap(&self) -> f32 {
        lerp(FAR, NEAR, self.browse.at.clamp(0.0, 1.0))
    }

    /// The station that's on, or that would carry on.
    fn station(s: &Services) -> Option<usize> {
        match s.playback.source {
            Source::Station(i) => Some(i),
            _ => None,
        }
    }

    fn listening(s: &Services) -> bool {
        AppMain::station(s).is_some() && matches!(s.playback.state, State::Playing | State::Loading)
    }

    /// Why nothing would be heard.
    fn silent(s: &Services) -> Option<&'static str> {
        if s.modules.missing(Module::Radio).is_some() {
            Some("Add a speaker app on the web")
        } else if s.playback.room_count == 0 {
            Some("No speakers. Check Wi-Fi")
        } else {
            None
        }
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, s: &mut Services) {
        if let Some(i) = AppMain::station(s) {
            self.row.jump(i as i32);
        }
        self.browse.jump(!AppMain::listening(s) as i32 as f32);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if AppMain::listening(s) {
            return false;
        }
        self.turned = true;
        self.row.by(by);
        s.act(Action::Haptic(Haptic::Tick));
        true
    }

    fn tap(&mut self, x: i32, _y: i32, s: &mut Services) {
        if AppMain::listening(s) {
            s.toggle();
        } else if let Some(side) = stage::beside(x) {
            self.turn(side, s);
        } else if AppMain::silent(s).is_some() {
        } else if AppMain::station(s) == Some(self.center()) {
            s.toggle();
        } else {
            s.play_station(self.center());
        }
    }

    fn drag(&mut self, dx: i32, _s: &mut Services) -> bool {
        self.turned = true;
        self.row.drag(dx, self.gap());
        true
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        // While listening, one at a time: every stop plays something.
        let listening = AppMain::listening(s);
        self.row.drop(speed, self.gap(), if listening { 1.0 } else { 6.0 });
        if listening && AppMain::station(s) != Some(self.center()) {
            s.play_station(self.center());
        }
    }

    fn plays(&self, s: &Services) -> bool {
        AppMain::silent(s).is_none()
    }

    fn status(&self, s: &Services) -> Str<48> {
        match AppMain::station(s) {
            Some(i) if AppMain::listening(s) => Str::from(STATIONS[i].name),
            _ => Str::new(),
        }
    }

    fn tick(&mut self, dt: u32, s: &mut Services) -> bool {
        let listening = AppMain::listening(s);
        self.browse.to = !listening as i32 as f32;
        match AppMain::station(s) {
            Some(i) => s.prefer(Preferences { station: i as u8, ..s.preferences }),
            None if !self.turned && self.center() != s.preferences.station as usize % STATIONS.len() => {
                self.row.jump(s.preferences.station as i32);
            }
            None => {}
        }
        // Someone else changed the station: follow, by the shorter way round.
        if let Some(i) = AppMain::station(s)
            && listening
            && !self.row.held()
            && i != self.center()
        {
            let n = STATIONS.len() as i32;
            let by = (i as i32 - self.center() as i32).rem_euclid(n);
            self.row.by(if by > n / 2 { by - n } else { by });
        }
        self.row.step(dt) | self.browse.step(dt)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let n = STATIONS.len();
        let logo = |i: i32| Some(STATIONS[i.rem_euclid(n as i32) as usize].logo);
        stage::tiles(l, self.row.at.at, self.gap(), SMALL, s.press, logo);
        if AppMain::listening(s) {
            stage::playing(l, &s.playback);
            stage::countdown(l, s);
            return;
        }
        let at = self.center();
        let paused = AppMain::station(s) == Some(at) && s.playback.state == State::Paused;
        let hint = AppMain::silent(s).unwrap_or(if paused { "Paused" } else { "Tap to play" });
        if paused && !self.row.held() && self.row.at.at == self.row.at.to {
            stage::play_badge(l);
        }
        stage::caption(l, STATIONS[at].name, hint);
        if stage::countdown(l, s) {
            return;
        }
        let mut place = Str::<16>::new();
        place.number(at as u32 + 1);
        place.push(" / ");
        place.number(n as u32);
        stage::detail(l, place.as_str());
    }
}
