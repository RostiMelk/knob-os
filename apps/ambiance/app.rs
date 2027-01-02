use gfx::List;

use crate::anim::{Spring, Step};
use crate::app::App;
use crate::color::Tint;
use crate::host::{Haptic, Order, Source, State};
use crate::services::Services;
use crate::sounds::Sound;
use crate::stage::{self, Carousel, SMALL, Way, live};
use crate::text::Str;
use crate::{WHITE, assets};

const LENGTHS: [(u16, &str, Way); 4] = [
    (30, "30 min", Way { icon: assets::NIGHT, label: "For 30 min" }),
    (60, "1 hour", Way { icon: assets::NIGHT, label: "For 1 hour" }),
    (120, "2 hours", Way { icon: assets::NIGHT, label: "For 2 hours" }),
    (480, "8 hours", Way { icon: assets::NIGHT, label: "For 8 hours" }),
];

/// Sounds to turn through, where a tap plays one for a while. Under them is for
/// how long.
pub struct AppMain {
    row: Carousel,
    /// 1 while choosing, 0 while listening.
    browse: Spring,
    length: usize,
    /// When what was started here is over, in milliseconds since midnight.
    until: Option<u32>,
}

impl AppMain {
    pub const fn new() -> AppMain {
        AppMain { row: Carousel::new(), browse: Spring::new(1.0, 24.0), length: 1, until: None }
    }

    fn center(&self) -> usize {
        self.row.center(Sound::ALL.len())
    }

    fn on(s: &Services) -> Option<Sound> {
        match s.playback.source {
            Source::Sound(sound) if s.playback.state.is_on() => Some(sound),
            _ => None,
        }
    }

    fn play(&mut self, sound: Sound, s: &mut Services) {
        const DAY: u32 = 24 * 60 * 60_000;
        let minutes = LENGTHS[self.length].0;
        self.until = s.time().map(|t| (t + minutes as u32 * 60_000) % DAY);
        s.expect(Source::Sound(sound), sound.name(), "", None);
        s.act(Order::PlaySound { sound, minutes });
    }
}

impl App for AppMain {
    fn enter(&mut self, _asked: bool, s: &mut Services) {
        if let Some(sound) = AppMain::on(s) {
            self.row.jump(sound as i32);
        }
        self.browse.jump(AppMain::on(s).is_none() as i32 as f32);
    }

    fn turn(&mut self, by: i32, s: &mut Services) -> bool {
        if AppMain::on(s).is_some() {
            return false;
        }
        self.row.by(by);
        s.act(Haptic::Tick);
        true
    }

    fn tap(&mut self, x: i32, y: i32, s: &mut Services) {
        if AppMain::on(s).is_some() {
            s.toggle();
        } else if stage::on_way(x, y, s, &[LENGTHS[self.length].2]).is_some() {
            self.length = (self.length + 1) % LENGTHS.len();
            s.act(Haptic::Tick);
        } else if let Some(side) = stage::beside(x, y) {
            self.turn(side, s);
        } else if s.silent().is_none() {
            self.play(Sound::ALL[self.center()], s);
        }
    }

    fn drag(&mut self, dx: i32, _s: &mut Services) -> bool {
        self.row.drag(dx, stage::gap(self.browse.at));
        true
    }

    fn drop(&mut self, speed: f32, s: &mut Services) {
        // While listening, one at a time: every stop plays something.
        let on = AppMain::on(s);
        self.row.drop(speed, stage::gap(self.browse.at), if on.is_some() { 1.0 } else { 6.0 });
        let sound = Sound::ALL[self.center()];
        if on.is_some_and(|on| on != sound) {
            self.play(sound, s);
        }
    }

    fn plays(&self, s: &Services) -> bool {
        s.silent().is_none()
    }

    fn pictured(&self, s: &Services) -> bool {
        AppMain::on(s).is_none()
    }

    fn live(&self, l: &mut List, s: &Services) {
        if let Some(sound) = AppMain::on(s) {
            live::place(l, sound.picture());
            live::ring(l, 1.0, WHITE, WHITE);
        }
    }

    /// Around what plays, or is paused.
    fn tint(&self, s: &Services) -> Option<Tint> {
        Some(s.playback.tint).filter(|tint| AppMain::on(s).is_some() && *tint != Tint::PLAIN)
    }

    fn status(&self, s: &Services) -> Str<48> {
        AppMain::on(s).map_or(Str::new(), |sound| Str::from(sound.name()))
    }

    fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let on = AppMain::on(s);
        self.browse.to = on.is_none() as i32 as f32;
        if let Some(sound) = on {
            self.row.follow(sound as usize, Sound::ALL.len());
        }
        self.row.step(by) | self.browse.step(by)
    }

    fn draw(&self, l: &mut List, s: &Services) {
        let picture = |i: i32| Some(Sound::ALL[i.rem_euclid(Sound::ALL.len() as i32) as usize].picture());
        stage::tiles(l, self.row.at.at, stage::gap(self.browse.at), SMALL, s.press, picture);
        let p = &s.playback;
        if AppMain::on(s).is_some() {
            let mut until = Str::<16>::new();
            match self.until {
                Some(t) if p.state == State::Playing && !p.turning => {
                    until.push("Until ");
                    until.hours((t / 60_000) as u16);
                    stage::caption(l, p.title.as_str(), until.as_str());
                }
                _ => stage::playing(l, p),
            }
            stage::countdown(l, s);
            return;
        }
        let (_, time, length) = LENGTHS[self.length];
        let mut hint = Str::<32>::from("Tap to play");
        if s.timer.left > 0 {
            // Then there's only room for its icon below.
            hint.push(", ");
            hint.push(time);
        }
        stage::caption(l, Sound::ALL[self.center()].name(), s.silent().unwrap_or(hint.as_str()));
        stage::ways(l, s, &[length]);
    }
}
