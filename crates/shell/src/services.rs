//! What outlives an app's time on screen, shared by all of them.

use gfx::Image;
use gfx::sky::Look;

use crate::alarms::{self, Alarms, DAY, WEEK};
use crate::app::{Ability, Module, Modules, Role, Shows};
use crate::assets::{STATIONS, TEXT_16};
use crate::stations::Station;
use crate::color::tint;
use crate::host::*;
use crate::stage::PLAIN;
use crate::text::{Str, fit};

#[derive(Clone, Copy)]
pub struct Song {
    pub title: Str<48>,
    pub by: Str<40>,
    pub cover: Option<Cover>,
}

/// What the speakers have lined up. That can be thousands of songs, so it's
/// only some of them at a time.
pub struct Queue {
    pub at: usize,
    pub of: usize,
    first: usize,
    count: usize,
    songs: [Song; MAX_SONGS],
    /// Around where some are on their way.
    asked: Option<usize>,
}

impl Queue {
    const EMPTY: Queue = Queue {
        at: 0,
        of: 0,
        first: 0,
        count: 0,
        songs: [Song { title: Str::new(), by: Str::new(), cover: None }; MAX_SONGS],
        asked: None,
    };

    /// If it's one of those that are here.
    pub fn song(&self, i: usize) -> Option<&Song> {
        self.songs[..self.count].get(i.checked_sub(self.first)?)
    }

    /// So many after the one that's on.
    pub fn next(&self, by: i32) -> Option<&Song> {
        self.song(self.at.checked_add_signed(by as isize)?)
    }

    /// Something else is about to be lined up.
    pub fn clear(&mut self) {
        (self.of, self.count) = (0, 0);
    }
}

pub struct Playback {
    pub state: State,
    pub source: Source,
    pub title: Str<96>,
    pub by: Str<96>,
    pub art: Option<Image>,
    pub songs: u32,
    /// A dark shade of the picture, for behind everything.
    pub tint: u16,
    pub volume: u8,
    /// The knob is on it right now.
    pub turning: bool,
    /// When the sound last stopped.
    pub(crate) quiet_since: u32,
    pub rooms: [Str<24>; MAX_ROOMS],
    pub room_count: usize,
    pub group: u8,
}

impl Playback {
    /// There's something to see here: a TV that's on isn't.
    pub fn shows(&self) -> bool {
        self.state.is_on() && matches!(self.source, Source::Station(_) | Source::Spotify | Source::Podcast | Source::Sound(_))
    }

    fn turn(&mut self, state: State, now: u32, stations: &[Station]) {
        let was_on = self.state.is_on();
        self.state = state;
        if state == State::Stopped {
            // There's nothing left to resume.
            self.source = Source::Nothing;
            self.art = None;
        }
        if was_on && !self.state.is_on() {
            self.quiet_since = now;
        }
        if self.state.is_on() || now.wrapping_sub(self.quiet_since) <= LINGER_MS {
            self.tint = self.shade(stations);
        }
    }

    fn shade(&self, stations: &[Station]) -> u16 {
        match (self.source, self.art) {
            (Source::Station(i), _) => stations[i].color,
            (Source::Sound(sound), _) => tint(&sound.picture()),
            (_, Some(art)) => tint(&art),
            _ => PLAIN,
        }
    }
}

pub struct Timer {
    /// Milliseconds.
    pub total: u32,
    pub left: u32,
    pub running: bool,
}

impl Timer {
    pub fn dismiss(&mut self) {
        self.running = false;
        self.left = 0;
    }

    /// Rounded up, so it starts on the number you set and rings at zero.
    pub fn seconds_left(&self) -> u32 {
        self.left.div_ceil(1000)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rings {
    Timer,
    Alarm,
}

/// Something is ringing, over whatever else there is.
pub struct Ring {
    pub what: Rings,
    pub since: u32,
    /// It rings here only: no speaker does.
    pub unheard: bool,
    buzzed_at: u32,
    sounded_at: u32,
}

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

pub struct System {
    /// Empty until the knob has been given a network.
    pub wifi: Str<33>,
    pub bars: u8,
    /// A newer version, if there is one.
    pub update: Str<16>,
    pub progress: Option<u8>,
    pub power: Power,
}

/// Something of the shell's that an app has a way to.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// The app they came from, if there is one.
    Back,
    Networks,
    Speakers,
    Songs,
}

const QUEUE: usize = 16;
const BUZZ_MS: u32 = 2000;
/// Then nobody is there.
const GIVE_UP_MS: u32 = 10 * 60_000;
/// How long a timer that was snoozed gets.
const SNOOZE_MS: u32 = 5 * 60_000;
/// How long something paused still colors the knob. It can be resumed for as
/// long as the speaker has it.
const LINGER_MS: u32 = 5 * 60_000;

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
    pub photo: Option<Photo>,
    /// Shows in place of that while someone tries it.
    pub trial: Option<Photo>,
    /// What its picture looks like from afar.
    pub shade: u16,
    pub queue: Queue,
    /// Where the app in front wants to go.
    pub go: Option<Place>,
    /// How far the finger has pushed in what's on screen, 0..=1.
    pub press: f32,
    now: u32,
    actions: [Option<Action>; QUEUE],
}

impl Services {
    pub const fn new(modules: Modules) -> Services {
        Services {
            modules,
            stations: STATIONS,
            playback: Playback {
                state: State::Stopped,
                source: Source::Nothing,
                title: Str::new(),
                by: Str::new(),
                art: None,
                songs: 0,
                tint: PLAIN,
                volume: 20,
                turning: false,
                quiet_since: 0,
                rooms: [Str::new(); MAX_ROOMS],
                room_count: 0,
                group: 0,
            },
            timer: Timer { total: 0, left: 0, running: false },
            alarms: Alarms::new(),
            ring: None,
            assistant: Assistant { talk: Talk::Idle, level: 0, text: Str::new(), since: 0 },
            system: System { wifi: Str::new(), bars: 0, update: Str::new(), progress: None, power: Power::Unknown },
            preferences: Preferences::DEFAULT,
            clock: None,
            told_at: 0,
            weather: None,
            photo: None,
            trial: None,
            shade: PLAIN,
            queue: Queue::EMPTY,
            go: None,
            press: 0.0,
            now: 0,
            actions: [None; QUEUE],
        }
    }

    pub fn now(&self) -> u32 {
        self.now
    }

    /// Milliseconds since midnight.
    pub fn time(&self) -> Option<u32> {
        self.week().map(|at| at % DAY)
    }

    /// Milliseconds since the week began.
    pub fn week(&self) -> Option<u32> {
        self.clock.map(|c| (c.weekday as u32 * DAY + c.since_midnight + self.now.wrapping_sub(self.told_at)) % WEEK)
    }

    /// How long until an alarm rings, or rings again.
    pub fn next_alarm(&self) -> Option<u32> {
        self.modules.acting_as(Role::Alarm)?;
        self.alarms.snoozed(self.now).or_else(|| alarms::next(&self.preferences.alarms, self.week()?))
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

    /// The app for what's on, or paused.
    pub fn music_app(&self) -> Option<Module> {
        self.modules.showing(match self.playback.source {
            Source::Station(_) => Shows::Stations,
            Source::Spotify => Shows::Spotify,
            Source::Podcast => Shows::Podcasts,
            Source::Sound(_) => Shows::Sounds,
            Source::Nothing | Source::Other => return None,
        })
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
            Event::Volume(v) => p.volume = v.min(100),
            Event::State(state) => p.turn(state, now, stations),
            Event::Track { source, title, by, art, state }
                if p.source == source && p.title.as_str() == Str::<96>::from(title).as_str() && p.by.as_str() == Str::<96>::from(by).as_str() =>
            {
                p.art = art;
                p.turn(state, now, stations);
            }
            Event::Track { source, title, by, art, state } => {
                p.source = source;
                p.title = Str::from(title);
                p.by = Str::from(by);
                p.art = art;
                p.songs = p.songs.wrapping_add(1);
                p.turn(state, now, stations);
            }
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
            Event::Power(power) => self.system.power = power,
            Event::Preferences(preferences) => self.preferences = preferences,
            Event::UpdateReady(version) => self.system.update = Str::from(version),
            Event::Updating(percent) => self.system.progress = Some(percent.min(100)),
            Event::Time(clock) => (self.clock, self.told_at) = (Some(clock), now),
            Event::Weather(None) => self.weather = None,
            Event::Photo(photo) => (self.photo, self.trial) = (Some(photo), None),
            Event::Trial(photo) => self.trial = Some(photo),
            Event::Queue { at, of } => {
                if of != self.queue.of {
                    self.queue.count = 0;
                }
                (self.queue.at, self.queue.of) = (at, of);
            }
            // Those of a queue that isn't in use anymore.
            Event::Songs { .. } if self.queue.of == 0 => {}
            Event::Songs { first, of, songs } => {
                let q = &mut self.queue;
                // Many of them could be here already, further up or down.
                match first.checked_sub(q.first) {
                    Some(up) => q.songs.rotate_left(up.min(MAX_SONGS)),
                    None => q.songs.rotate_right((q.first - first).min(MAX_SONGS)),
                }
                (q.first, q.of, q.count, q.asked) = (first, of, songs.len().min(MAX_SONGS), None);
                for (to, song) in q.songs.iter_mut().zip(songs) {
                    let (title, by) = (Str::from(song.title), Str::from(song.about));
                    let cover = to.cover.filter(|_| to.title == title && to.by == by);
                    *to = Song { title, by, cover };
                }
            }
            Event::SongCover(i, cover) => {
                let q = &mut self.queue;
                if let Some(song) = i.checked_sub(q.first).and_then(|i| q.songs[..q.count].get_mut(i)) {
                    song.cover = Some(cover);
                }
            }
            Event::Refused => p.turn(State::Stopped, now, stations),
            Event::Weather(Some(w)) => {
                self.shade = w.look.map_or(gfx::rgb(if w.night { 0x1a2440 } else { 0x3a76b6 }), Look::shade);
                self.weather = Some(w);
            }
            // These are for setup, and for the apps they're about.
            Event::Networks(_) | Event::Welcome(_) | Event::Setup(_) => {}
            Event::StopsAt(_) | Event::Stops(_) | Event::Leaving(..) => {}
            Event::LampsAt(_) | Event::Lamps(_) => {}
            Event::Shows(_) | Event::ShowCover(..) | Event::Episodes(..) => {}
            Event::SignIn(_) | Event::Account(_) | Event::Playlists { .. } | Event::Cover(..) | Event::Face(..) | Event::PhotoAt(_) => {}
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
        let t = &mut self.timer;
        if t.running {
            t.left = t.left.saturating_sub(dt);
            if t.left == 0 {
                t.running = false;
                self.rings(Rings::Timer);
            }
        }
        if self.modules.acting_as(Role::Alarm).is_some() {
            let mut preferences = self.preferences;
            if self.alarms.due(self.week(), now, &mut preferences.alarms) {
                self.prefer(preferences);
                self.rings(Rings::Alarm);
            }
        }
        if let Some(ring) = &mut self.ring {
            let again = now.wrapping_sub(ring.sounded_at) >= RING_MS && !ring.unheard;
            if now.wrapping_sub(ring.since) >= GIVE_UP_MS {
                self.hush();
            } else if now.wrapping_sub(ring.buzzed_at) >= BUZZ_MS {
                ring.buzzed_at = now;
                if again {
                    ring.sounded_at = now;
                    self.act(Order::Ring);
                }
                self.act(Haptic::Alarm);
            }
        }
        let p = &mut self.playback;
        if !p.state.is_on() && now.wrapping_sub(p.quiet_since) > LINGER_MS {
            p.tint = PLAIN;
        }
    }

    /// Whether a speaker would.
    pub fn can_ring(&self) -> bool {
        self.modules.offers(Ability::Speakers) && self.playback.group != 0
    }

    fn rings(&mut self, what: Rings) {
        let (now, unheard) = (self.now, !self.can_ring());
        self.ring = Some(Ring { what, since: now, unheard, buzzed_at: now, sounded_at: now });
        self.act(Haptic::Alarm);
        if !unheard {
            self.act(Order::Ring);
        }
    }

    pub fn start_timer(&mut self, ms: u32) {
        if self.ring.is_some() {
            self.hush();
        }
        (self.timer.total, self.timer.left, self.timer.running) = (ms, ms, true);
    }

    /// Someone answered what rings.
    pub fn hush(&mut self) {
        self.ring = None;
        self.act(Order::Hush);
    }

    /// They want to hear it again in a while.
    pub fn snooze(&mut self) {
        match self.ring.as_ref().map(|r| r.what) {
            Some(Rings::Timer) => self.start_timer(SNOOZE_MS),
            Some(Rings::Alarm) => {
                self.hush();
                self.alarms.snooze(self.now);
            }
            None => {}
        }
    }

    /// Why nothing would be heard.
    pub fn silent(&self) -> Option<&'static str> {
        if !self.modules.offers(Ability::Speakers) {
            Some("Add a speaker app on the web")
        } else if self.playback.room_count == 0 {
            Some("No speakers. Check Wi-Fi")
        } else {
            None
        }
    }

    pub fn volume_by(&mut self, by: i32) {
        if self.modules.offers(Ability::Speakers) {
            let v = (self.playback.volume as i32 + by * 2).clamp(0, 100) as u8;
            if v != self.playback.volume {
                self.playback.volume = v;
                self.act(Order::Volume(v));
                self.act(Haptic::Tick);
            }
        }
    }

    /// Shows what was asked for, before the speakers have it.
    pub fn expect(&mut self, source: Source, title: &str, by: &str, art: Option<Image>) {
        self.event(Event::Track { source, title, by, art, state: State::Loading });
    }

    pub fn play_station(&mut self, i: usize) {
        self.expect(Source::Station(i), self.stations[i].name, "", None);
        self.act(Order::PlayStation(i));
    }

    /// Has the songs around one ready to be shown. `anew` if they could be
    /// others by now.
    pub fn show_songs(&mut self, around: usize, anew: bool) {
        const NEAR: usize = 6;
        let q = &mut self.queue;
        let here = q.song(around.saturating_sub(NEAR)).is_some() && q.song((around + NEAR).min(q.of.max(1) - 1)).is_some();
        if anew || !here && q.asked.is_none_or(|asked| asked.abs_diff(around) > MAX_SONGS / 2 - NEAR) {
            q.asked = Some(around);
            self.act(Order::Songs(around));
        }
    }

    pub fn play_song(&mut self, i: usize) {
        let Some(&Song { title, by, cover }) = self.queue.song(i) else { return };
        let art = cover.and_then(|c| c.large);
        self.expect(Source::Spotify, title.as_str(), by.as_str(), art);
        self.queue.at = i;
        self.act(Order::PlaySong(i));
    }

    pub fn toggle(&mut self) {
        match self.playback.state {
            State::Stopped => {}
            State::Paused => {
                self.playback.turn(State::Playing, self.now, self.stations);
                self.act(Order::Resume);
            }
            _ => {
                self.playback.turn(State::Paused, self.now, self.stations);
                self.act(Order::Pause);
            }
        }
    }

    pub fn has_rooms(&self) -> bool {
        self.playback.room_count > 0 && self.modules.offers(Ability::Speakers)
    }

    /// `Kitchen + 2`, at most `width` px wide in the small font. A long name
    /// gives way; the number doesn't.
    pub fn group_label(&self, width: i32) -> Str<48> {
        let p = &self.playback;
        let mut on = (0..p.room_count).filter(|i| p.group >> i & 1 == 1);
        let Some(first) = on.next() else { return Str::from("Choose speaker") };
        let mut more = Str::<8>::new();
        let count = on.count() as u32;
        if count > 0 {
            more.push(" + ");
            more.number(count);
        }
        let room = width - TEXT_16.measure(more.as_str());
        let mut out = Str::from(fit(&TEXT_16, p.rooms[first].as_str(), room).as_str());
        out.push(more.as_str());
        out
    }
}
