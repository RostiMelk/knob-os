use gfx::List;

use crate::anim::{Spring, Step};
use crate::app::App;
use crate::assets;
use crate::color::Tint;
use crate::host::{Haptic, Preferences, Source, State};
use crate::services::Services;
use crate::stage::{self, Carousel, Looking, SMALL, Way, live};
use crate::stations::Station;
use crate::text::Str;

const STATIONS: Way = Way { icon: assets::LIST, label: "Stations" };

/// A station list. While one plays, a tap stops it and the others are a button
/// away. Where the sound comes out is
/// another app's business.
pub struct AppMain {
    row: Carousel,
    /// Until someone turns it, it's at the station from last time.
    turned: bool,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    looking: Looking,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { row: Carousel::new(), turned: false, browse: Spring::new(1.0, 24.0), looking: Looking::new() }
    }

    fn center(&self, s: &Services) -> usize {
        self.row.center(s.stations.len())
    }

    /// The station that's on, or that would carry on.
    fn station(s: &Services) -> Option<usize> {
        match s.playback.source {
            Source::Station(i) => Some(i),
            _ => None,
        }
    }

    /// That one, or else the one from last time.
    fn last(s: &Services) -> &'static Station {
        &s.stations[AppMain::station(s).unwrap_or(s.preferences.station as usize)]
    }

    fn listening(s: &Services) -> bool {
        AppMain::station(s).is_some() && s.playback.state.is_on()
    }

    fn choosing(&self, s: &Services) -> bool {
        !AppMain::listening(s) || self.looking.is_on()
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, s: &mut Services) {
        if let Some(i) = AppMain::station(s) {
            self.row.jump(i as i32);
        }
        self.looking.stop();
        self.browse.jump(self.choosing(s) as i32 as f32);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if !self.choosing(s) {
            return false;
        }
        self.looking.touch(s.now());
        self.turned = true;
        self.row.by(by);
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        self.looking.touch(s.now());
        if !self.choosing(s) {
            match stage::on_way(x, y, s, &[STATIONS]) {
                Some(_) => self.looking.start(s.now()),
                None => s.toggle(),
            }
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else if s.silent().is_some() {
        } else if AppMain::station(s) == Some(self.center(s)) {
            if self.looking.is_on() {
                self.looking.stop();
            } else {
                s.toggle();
            }
        } else {
            self.looking.stop();
            s.play_station(self.center(s));
        }
    }

    fn drag(&mut self, dx: i32, s: &mut Services) -> bool {
        self.looking.touch(s.now());
        self.turned = true;
        self.row.drag(dx, stage::gap(self.browse.at));
        true
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        // While listening, one at a time: every stop plays something.
        let choosing = self.choosing(s);
        self.row.drop(speed, stage::gap(self.browse.at), if choosing { 6.0 } else { 1.0 });
        if !choosing && AppMain::station(s) != Some(self.center(s)) {
            s.play_station(self.center(s));
        }
    }

    fn plays(&self, s: &Services) -> bool {
        s.silent().is_none()
    }

    fn pictured(&self, s: &Services) -> bool {
        !AppMain::listening(s)
    }

    fn badge(&self) -> Option<usize> {
        Some(assets::RADIO_BADGE)
    }

    fn live(&self, l: &mut List, s: &Services) {
        let station = AppMain::last(s);
        // It has no end, so all of the ring is lit.
        live::plays(l, Some(station.logo()), station.color, 1.0);
    }

    fn tint(&self, s: &Services) -> Option<Tint> {
        AppMain::listening(s).then(|| Tint::of(AppMain::last(s).color))
    }

    fn status(&self, s: &Services) -> Str<48> {
        match AppMain::station(s) {
            Some(i) if AppMain::listening(s) => Str::from(s.stations[i].name),
            _ => Str::new(),
        }
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        if !AppMain::listening(s) || self.looking.is_over(s.now()) && !self.row.held() {
            self.looking.stop();
        }
        let choosing = self.choosing(s);
        self.browse.to = choosing as i32 as f32;
        match AppMain::station(s) {
            Some(i) => s.prefer(Preferences { station: i as u8, ..s.preferences }),
            None if !self.turned && self.center(s) != s.preferences.station as usize => {
                self.row.jump(s.preferences.station as i32);
            }
            None => {}
        }
        if let Some(i) = AppMain::station(s).filter(|_| !choosing) {
            self.row.follow(i, s.stations.len());
        }
        self.row.step(by) | self.browse.step(by) | self.looking.is_on()
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let n = s.stations.len();
        let logo = |i: i32| Some(s.stations[i.rem_euclid(n as i32) as usize].logo());
        stage::tiles(l, self.row.at.at, stage::gap(self.browse.at), SMALL, if self.choosing(s) { s.press } else { s.give() }, logo);
        if !self.choosing(s) {
            stage::playing(l, &s.playback);
            return stage::ways(l, s, &[STATIONS]);
        }
        let at = self.center(s);
        let paused = AppMain::station(s) == Some(at) && s.playback.state == State::Paused;
        let on = AppMain::listening(s) && AppMain::station(s) == Some(at);
        let hint = s.silent().unwrap_or(if paused { "Paused" } else if on { "Playing now" } else { "Tap to play" });
        if paused && self.row.rests() {
            stage::play_badge(l);
        }
        stage::caption(l, s.stations[at].name, hint);
        if !stage::countdown(l, s) {
            stage::detail(l, stage::place(at, n).as_str());
        }
    }
}
