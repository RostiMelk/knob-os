//! What outlives an app's time on screen, shared by all of them.

mod playback;
mod rings;

pub use playback::*;
pub use rings::*;

use gfx::Rect;

use crate::alarms::{Alarms, DAY, WEEK};
use crate::app::{Module, Modules, Shows};
use crate::assets::STATIONS;
use crate::host::*;
use crate::stations::Station;
use crate::text::Str;
use crate::VERSION;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Talk {
    Idle,
    Listening,
    Thinking,
    Done,
    Failed,
}

pub struct Assistant {
    pub talk: Talk,
    pub level: u8,
    pub text: Str<160>,
    pub since: u32,
}

/// What's known about newer versions.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Search {
    Unsure,
    On,
    Done,
}

pub struct System {
    /// Empty until the knob has been given a network.
    pub wifi: Str<33>,
    pub bars: u8,
    /// Where the weather and the time are from.
    pub place: Str<48>,
    /// A newer version, if there is one.
    pub update: Str<16>,
    pub search: Search,
    /// What that one brings, or this one if there isn't any newer.
    pub notes: Notes,
    pub progress: Option<u8>,
    /// What became of the last one, if it didn't work.
    pub setback: Option<Setback>,
    /// It has a new version since someone was last there, and they don't know.
    pub updated: bool,
    pub power: Power,
}

/// Something of the shell's that an app has a way to.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// Where they came from: an app, all of them or the clock.
    Back,
    Networks,
    Speakers,
    Songs,
}

const QUEUE: usize = 16;
/// More than there's room for of what's new, even if some versions were skipped.
pub const MAX_NOTES: usize = 16;

/// What's new, a line for each point. The last ones are dropped if it's a lot.
pub struct Notes {
    text: [u8; 960],
    len: usize,
}

impl Notes {
    const fn new() -> Notes {
        Notes { text: [0; 960], len: 0 }
    }

    fn hold(&mut self, all: &[&str]) {
        self.len = 0;
        for note in all {
            let note = Str::<120>::cut(note);
            let note = note.as_str().as_bytes();
            let Some(to) = self.text[self.len..].get_mut(..note.len() + 1) else { return };
            to[..note.len()].copy_from_slice(note);
            to[note.len()] = b'\n';
            self.len += to.len();
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        // Only `hold` writes, and it copies whole notes.
        unsafe { core::str::from_utf8_unchecked(&self.text[..self.len]) }.split_terminator('\n')
    }
}

pub struct Services {
    pub modules: Modules,
    /// Never none.
    pub stations: &'static [Station],
    pub playback: Playback,
    pub timer: Timer,
    pub alarms: Alarms,
    pub ring: Option<Ring>,
    pub assistant: Assistant,
    pub system: System,
    pub preferences: Preferences,
    /// Until someone has told it, there's no clock.
    pub clock: Option<Clock>,
    told_at: u32,
    pub weather: Option<Weather>,
    /// In how many minutes the next one leaves from their stop, and at which
    /// minute of the day.
    pub leaves: Option<(u32, u16)>,
    pub photo: Option<Photo>,
    /// Shows in place of that while someone tries it.
    pub trial: Option<Photo>,
    /// None until there's a network.
    pub codes: Option<Codes>,
    pub queue: Queue,
    /// Where the app in front wants to go.
    pub go: Option<Place>,
    /// Something is over the app in front, or has taken its place.
    pub covered: bool,
    /// How far the finger has pushed in what's on screen, 0..=1.
    pub press: f32,
    /// Where that is, or was.
    pub finger: (i32, i32),
    /// It hasn't moved since.
    pub held: bool,
    /// How far what plays has its cover come out, 0..=1.
    pub beat: f32,
    now: u32,
    actions: [Option<Action>; QUEUE],
}

impl Services {
    pub const fn new(modules: Modules) -> Services {
        Services {
            modules,
            stations: STATIONS,
            playback: Playback::NONE,
            timer: Timer { total: 0, left: 0, running: false },
            alarms: Alarms::new(),
            ring: None,
            assistant: Assistant { talk: Talk::Idle, level: 0, text: Str::new(), since: 0 },
            system: System { wifi: Str::new(), bars: 0, place: Str::new(), update: Str::new(), search: Search::Unsure, notes: Notes::new(), progress: None, setback: None, updated: false, power: Power::Unknown },
            preferences: Preferences::DEFAULT,
            clock: None,
            told_at: 0,
            weather: None,
            leaves: None,
            photo: None,
            trial: None,
            codes: None,
            queue: Queue::EMPTY,
            go: None,
            covered: false,
            press: 0.0,
            finger: (0, 0),
            held: false,
            beat: 0.0,
            now: 0,
            actions: [None; QUEUE],
        }
    }

    pub fn now(&self) -> u32 {
        self.now
    }

    /// How far a finger has pushed in what's in `rect`.
    pub fn pushed(&self, rect: Rect) -> f32 {
        let (x, y) = self.finger;
        let on = (rect.x0 - 6..rect.x1 + 6).contains(&x) && (rect.y0 - 12..rect.y1 + 12).contains(&y);
        if on { self.press } else { 0.0 }
    }

    /// Milliseconds since midnight.
    pub fn time(&self) -> Option<u32> {
        self.week().map(|at| at % DAY)
    }

    /// Milliseconds since the week began.
    pub fn week(&self) -> Option<u32> {
        self.clock.map(|c| (c.weekday as u32 * DAY + c.since_midnight + self.now.wrapping_sub(self.told_at)) % WEEK)
    }

    pub fn act(&mut self, a: impl Into<Action>) {
        let mut a = a.into();
        // Jumps add up.
        for q in &mut self.actions {
            if let (Some(Action::Speakers(Order::Jump(before))), Action::Speakers(Order::Jump(by))) = (*q, &mut a) {
                *by += before;
                *q = Some(a);
                return;
            }
        }
        // Only the last of these matters, so a fast spin can't fill the queue.
        let slot = self.actions.iter().position(|q| match (q, a) {
            (Some(Action::Speakers(Order::Volume(_))), Action::Speakers(Order::Volume(_))) | (Some(Action::Prefer(_)), Action::Prefer(_)) => true,
            (Some(q), a) => *q == a,
            (None, _) => true,
        });
        if let Some(i) = slot {
            self.actions[i] = Some(a);
        }
    }

    /// How long nobody has to be there for the clock to come up.
    pub fn rest_ms(&self) -> u32 {
        self.preferences.rest as u32 * 1000
    }

    pub fn prefer(&mut self, preferences: Preferences) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.act(Action::Prefer(preferences));
        }
    }

    /// Those with a screen, in their order.
    pub fn apps(&self) -> impl Iterator<Item = Module> {
        let shown = self.modules.shown();
        self.preferences.order.into_iter().filter(move |m| shown.has(*m))
    }

    /// Changes places with the app `by` further on. Says whether there is one.
    pub fn move_app(&mut self, app: Module, by: i32) -> bool {
        let at = self.apps().position(|m| m == app).unwrap_or(0) as i32 + by;
        let Some(other) = usize::try_from(at).ok().and_then(|at| self.apps().nth(at)) else { return false };
        let order = self.preferences.order.map(|m| if m == app { other } else if m == other { app } else { m });
        self.prefer(Preferences { order, ..self.preferences });
        true
    }

    pub fn take_action(&mut self) -> Option<Action> {
        let first = self.actions[0].take();
        self.actions.rotate_left(1);
        first
    }

    pub(crate) fn event(&mut self, e: Event) {
        let (now, stations) = (self.now, self.stations);
        let podcasts = self.modules.showing(Shows::Podcasts).is_some();
        let p = &mut self.playback;
        match e {
            // Without an app for them they're one more thing from Spotify.
            Event::Track { source: Source::Podcast, title, by, art, state } if !podcasts => {
                self.event(Event::Track { source: Source::Spotify, title, by, art, state });
            }
            Event::Stations(all) => {
                self.stations = all;
                // Whatever is on could be in another place now.
                if matches!(p.source, Source::Station(_)) {
                    p.turn(State::Stopped, now, all);
                }
                if self.preferences.station as usize >= all.len() {
                    self.preferences.station = 0;
                }
            }
            Event::Rooms(names, group) => {
                p.room_count = names.len().min(MAX_ROOMS);
                for (room, name) in p.rooms.iter_mut().zip(names) {
                    *room = Str::from(name);
                }
                p.group = group;
            }
            Event::Home(room) => p.home = room.filter(|i| (*i as usize) < p.room_count),
            Event::Volume(v) => p.volume = v.min(100),
            Event::State(state) => p.turn(state, now, stations),
            Event::Track { source, title, by, art, state }
                if p.source == source && p.title.as_str() == Str::<96>::from(title).as_str() && p.by.as_str() == Str::<96>::from(by).as_str() =>
            {
                p.art = art;
                p.turn(state, now, stations);
            }
            Event::Along { at, of } => p.is_along(at * 1000, of * 1000, now),
            Event::Track { source, title, by, art, state } => {
                p.forget_along();
                p.source = source;
                p.title = Str::from(title);
                p.by = Str::from(by);
                p.art = art;
                p.songs = p.songs.wrapping_add(1);
                p.arrived();
                p.turn(state, now, stations);
            }
            // They've given up on it already.
            Event::Level(_) | Event::Heard(_) | Event::Listened | Event::Reply(_) | Event::Failed(_) if self.assistant.talk == Talk::Idle => {}
            Event::Level(v) => self.assistant.level = v,
            Event::Heard(text) => self.assistant.text = Str::from(text),
            Event::Listened => (self.assistant.talk, self.assistant.since) = (Talk::Thinking, now),
            Event::Reply(text) => self.talk(Talk::Done, text),
            Event::Failed(text) => self.talk(Talk::Failed, text),
            Event::SetTimer(seconds) => self.start_timer(seconds * 1000),
            Event::Unheard => _ = self.ring.as_mut().map(|r| r.unheard = true),
            Event::Wifi { name, bars } => {
                self.system.wifi = Str::from(if bars > 0 { name } else { "" });
                self.system.bars = bars;
            }
            Event::Place(name) => self.system.place = Str::from(name),
            Event::Power(power) => self.system.power = power,
            Event::Preferences(preferences) => self.preferences = preferences,
            Event::Latest { version, notes } => {
                self.system.update = Str::from(if version == VERSION { "" } else { version });
                self.system.notes.hold(notes);
            }
            Event::Looked(well) => self.system.search = if well { Search::Done } else { Search::Unsure },
            Event::Updating(percent) => self.system.progress = Some(percent.min(100)),
            Event::NotUpdated(setback) => (self.system.progress, self.system.setback) = (None, Some(setback)),
            Event::Alone { updated } => self.system.updated = updated,
            Event::Time(clock) => (self.clock, self.told_at) = (Some(clock), now),
            Event::Weather(weather) => self.weather = weather,
            Event::Photo(photo) => (self.photo, self.trial) = (Some(photo), None),
            Event::Trial(photo) => self.trial = Some(photo),
            Event::Codes(codes) => self.codes = Some(codes),
            Event::Queue { at, of } => self.queue.is_at(at, of),
            // Those of a queue that isn't in use anymore.
            Event::Songs { .. } if self.queue.of == 0 => {}
            Event::Songs { first, of, songs } => self.queue.holds(first, of, songs),
            Event::SongCover(i, cover) => self.queue.cover(i, cover),
            Event::Refused => p.turn(State::Stopped, now, stations),
            // These are for setup, and for the apps they're about.
            Event::Networks(_) | Event::Welcome(_) | Event::Setup(_) => {}
            Event::Stops(_) | Event::Leaving(..) => {}
            Event::Lamps(_) | Event::Colleagues(_) | Event::Portrait(..) => {}
            Event::Shows(_) | Event::ShowCover(..) | Event::Episodes(..) | Event::Unfinished(_) => {}
            Event::Account(_) | Event::Playlists { .. } | Event::Cover(..) | Event::Face(..) => {}
        }
    }

    pub(crate) fn talk(&mut self, talk: Talk, text: &str) {
        self.assistant.talk = talk;
        self.assistant.text = Str::from(text);
        self.assistant.since = self.now;
        self.assistant.level = 0;
    }

    pub(crate) fn tick(&mut self, now: u32) {
        let dt = now.wrapping_sub(self.now);
        self.now = now;
        self.count_down(now, dt);
        self.playback.fade(now);
    }
}
