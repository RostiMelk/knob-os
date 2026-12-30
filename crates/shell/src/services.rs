//! What outlives an app's time on screen, shared by all of them.

use gfx::{Code, Image};

use crate::assets::{STATIONS, TEXT_16};
use crate::app::{Ability, Module, Modules};
use crate::setup::{Network, Own, Progress};
use crate::stage::PLAIN;
use crate::text::{Str, fit};

/// Asks for something the shell can't do itself. The host (firmware or
/// simulator) carries it out and reports back with an `Event`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    /// To whichever installed module plays streams.
    PlayStation(usize),
    Pause,
    Resume,
    Skip(i32),
    Volume(u8),
    /// Bit per room.
    Group(u8),
    /// The knob belongs to this room from now on.
    Room(u8),
    /// Look for networks, and keep at it; or leave it at that.
    Look(bool),
    /// Go on this one, by its place in `Event::Networks`. One past the last is
    /// for a network that keeps its name to itself.
    Join(u8),
    /// By its number in `Event::Playlists`. If that can't be, send
    /// `Event::Refused`.
    PlayList(u32),
    /// Someone looks at the songs around this place in the queue. Send them in
    /// `Event::Songs`, and then their covers, the nearest first.
    Songs(usize),
    /// By its place in the queue.
    PlaySong(usize),
    Listen(bool),
    /// Never mind: whatever was asked, or is being worked out, must not happen.
    Forget,
    Update,
    /// Remember these.
    Prefer(Preferences),
    /// Sound the timer in these rooms, a bit for each, on every speaker by
    /// itself: a speaker in a group can't be left to its group. If that fails,
    /// send `Event::Unheard`.
    Ring(u8),
    /// Stop that, and let what was playing go on.
    Hush,
    Haptic(Haptic),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Haptic {
    Tick,
    Click,
    Bump,
    Alarm,
}

#[derive(Clone, Copy)]
pub enum Event<'a> {
    Rooms(&'a [&'a str], u8),
    Volume(u8),
    State(State),
    /// What's on. Saying it again changes nothing.
    Track { source: Source, title: &'a str, by: &'a str, art: Option<Image>, length: u32, state: State },
    /// The covers of the songs before and after, where known. Send it after
    /// `Track`, which forgets them.
    Around([Option<Image>; 2]),
    /// Loudness from the microphone, 0..=255.
    Level(u8),
    /// Everything heard so far.
    Heard(&'a str),
    /// The assistant's answer; it's done.
    Reply(&'a str),
    /// The assistant didn't get it, or gave up.
    Failed(&'a str),
    SetTimer(u32),
    /// No speaker took the timer's sound.
    Unheard,
    Wifi { name: &'a str, bars: u8 },
    Power(Power),
    /// What was remembered.
    Preferences(Preferences),
    UpdateReady(&'a str),
    /// Percent written.
    Updating(u8),
    /// What's around. The order stays while someone is looking; new ones come
    /// last.
    Networks(&'a [Network<'a>]),
    /// The network they chose has a password, and a phone can join this one to
    /// type it.
    Welcome(Own<'a>),
    Setup(Progress),
    /// What time it is here. Say it again now and then, and when the day ends.
    Time(Clock),
    /// Outside, or that nobody knows anymore.
    Weather(Option<Weather>),
    /// Leads a phone to where people sign in to Spotify.
    SignIn(&'static Code),
    Account(Account),
    /// Who's signed in, and what they have, each with a number that stays with
    /// it wherever it goes. Their covers come after them.
    Playlists { who: &'a str, lists: &'a [(u32, Listed<'a>)] },
    /// Of the playlist in that place.
    Cover(u8, Image),
    /// The speakers don't do Spotify.
    Refused,
    /// What the speakers play is number `at` of the `of` they have lined up.
    /// With `of` 0 they only play what a phone sends.
    Queue { at: usize, of: usize },
    /// Some of those, `first` being the place of the first.
    Songs { first: usize, of: usize, songs: &'a [Listed<'a>] },
    /// Of the song in that place in the queue.
    SongCover(usize, Cover),
}

/// How far they are with signing in to Spotify.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Account {
    Unknown,
    Nobody,
    Busy,
    Failed,
    /// Spotify doesn't let them, until the app's owner adds them.
    Uninvited,
    Someone,
}

#[derive(Clone, Copy, Debug)]
pub struct Listed<'a> {
    pub title: &'a str,
    pub about: &'a str,
}

pub const MAX_LISTS: usize = 24;

pub const MAX_SONGS: usize = 24;

#[derive(Clone, Copy, PartialEq)]
pub struct Cover {
    /// As in a list.
    pub small: Image,
    /// As a tile, once it's here.
    pub large: Option<Image>,
}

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

/// Where to start when `around` is what someone looks at.
pub fn first_song(around: usize) -> usize {
    around.saturating_sub(MAX_SONGS / 2)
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
}

#[derive(Clone, Copy)]
pub struct Playlist {
    pub id: u32,
    pub title: Str<48>,
    pub about: Str<48>,
    pub art: Option<Image>,
}

pub struct Music {
    pub code: Option<&'static Code>,
    pub account: Account,
    /// Who's signed in.
    pub who: Str<48>,
    pub lists: [Playlist; MAX_LISTS],
    pub count: usize,
    /// The last one didn't play.
    pub refused: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Nothing,
    Station(usize),
    Spotify,
    /// Something else is using the speaker: TV, AirPlay, another app.
    Other,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clock {
    /// Since midnight, when it was told.
    pub since_midnight: u32,
    /// 0 is Monday.
    pub weekday: u8,
    pub day: u8,
    /// When that was; the shell fills it in.
    pub told: u32,
}

impl Clock {
    pub(crate) fn ms(&self, now: u32) -> u32 {
        (self.since_midnight + now.wrapping_sub(self.told)) % (24 * 3_600_000)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sky {
    Clear,
    Fair,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Showers,
    Thunder,
    Snow,
    SnowShowers,
    Sleet,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Weather {
    pub sky: Sky,
    pub night: bool,
    pub degrees: i8,
    pub high: i8,
    pub low: i8,
    /// Meters per second.
    pub wind: u8,
    /// Percent.
    pub damp: u8,
    /// When it rises and sets, in minutes since midnight. Not every day has both.
    pub sun: Option<(u16, u16)>,
    /// As large as the screen.
    pub image: Option<Image>,
    /// What the picture looks like from afar; the shell works it out.
    pub shade: u16,
}

pub const MAX_ROOMS: usize = 8;

pub struct Playback {
    pub state: State,
    pub source: Source,
    pub title: Str<96>,
    pub by: Str<96>,
    pub art: Option<Image>,
    /// Of the songs before and after.
    pub around: [Option<Image>; 2],
    /// Counts up with every new one.
    pub songs: u32,
    /// A dark shade of the picture, for behind everything.
    pub tint: u16,
    pub volume: u8,
    /// The knob is on it right now.
    pub turning: bool,
    /// Seconds, 0 for live.
    pub length: u32,
    /// Milliseconds played, as of the last tick.
    pub played: u32,
    /// When the sound last stopped.
    pub(crate) quiet_since: u32,
    pub rooms: [Str<24>; MAX_ROOMS],
    pub room_count: usize,
    pub group: u8,
}

impl Playback {
    /// There's something to see here: a TV that's on isn't.
    pub fn shows(&self) -> bool {
        self.on() && matches!(self.source, Source::Station(_) | Source::Spotify)
    }

    fn on(&self) -> bool {
        matches!(self.state, State::Playing | State::Loading)
    }

    fn turn(&mut self, state: State, now: u32) {
        let was_on = self.on();
        self.state = state;
        if state == State::Stopped {
            // There's nothing left to resume.
            self.source = Source::Nothing;
            self.art = None;
        }
        if was_on && !self.on() {
            self.quiet_since = now;
        }
        if self.on() || now.wrapping_sub(self.quiet_since) <= LINGER_MS {
            self.tint = self.shade();
        }
    }

    fn shade(&self) -> u16 {
        match (self.source, self.art) {
            (Source::Station(i), _) => STATIONS[i].color,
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
    pub ringing: bool,
    pub rang_at: u32,
    /// It rings here only: no speaker does.
    pub unheard: bool,
    buzzed_at: u32,
}

impl Timer {
    pub fn start(&mut self, ms: u32) {
        self.total = ms;
        self.left = ms;
        self.running = true;
    }

    pub fn dismiss(&mut self) {
        self.ringing = false;
        self.running = false;
        self.left = 0;
    }

    /// Rounded up, so it starts on the number you set and rings at zero.
    pub fn seconds_left(&self) -> u32 {
        self.left.div_ceil(1000)
    }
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

/// What it runs on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Power {
    Unknown,
    Cable,
    /// Percent left.
    Battery(u8),
}

impl Power {
    /// The battery is about to run out, at so many percent.
    pub fn low(&self) -> Option<u8> {
        match self {
            Power::Battery(left @ 0..=15) => Some(*left),
            _ => None,
        }
    }
}

/// How they like it, and what they used last.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Preferences {
    /// How bright the screen is with someone there, in percent.
    pub light: u8,
    /// Things change place at once instead of moving there.
    pub calm: bool,
    /// Whose music was on.
    pub app: Option<Module>,
    pub station: u8,
    /// How long the timer was.
    pub minutes: u8,
}

impl Preferences {
    pub const DEFAULT: Preferences = Preferences { light: 80, calm: false, app: None, station: 0, minutes: 5 };
}

/// Something of the shell's that an app has a way to.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Networks,
    Speakers,
    Songs,
}

const QUEUE: usize = 16;
const BUZZ_MS: u32 = 2000;
/// How long something paused still colors the knob. It can be resumed for as
/// long as the speaker has it.
const LINGER_MS: u32 = 5 * 60_000;

pub struct Services {
    pub modules: Modules,
    pub playback: Playback,
    pub timer: Timer,
    pub assistant: Assistant,
    pub system: System,
    pub preferences: Preferences,
    /// Until someone has told it, there's no clock.
    pub clock: Option<Clock>,
    pub weather: Option<Weather>,
    pub music: Music,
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
            playback: Playback {
                state: State::Stopped,
                source: Source::Nothing,
                title: Str::new(),
                by: Str::new(),
                art: None,
                around: [None; 2],
                songs: 0,
                tint: PLAIN,
                volume: 20,
                turning: false,
                length: 0,
                played: 0,
                quiet_since: 0,
                rooms: [Str::new(); MAX_ROOMS],
                room_count: 0,
                group: 0,
            },
            timer: Timer { total: 0, left: 0, running: false, ringing: false, rang_at: 0, unheard: false, buzzed_at: 0 },
            assistant: Assistant { talk: Talk::Idle, level: 0, text: Str::new(), since: 0 },
            system: System { wifi: Str::new(), bars: 0, update: Str::new(), progress: None, power: Power::Unknown },
            preferences: Preferences::DEFAULT,
            clock: None,
            weather: None,
            music: Music {
                code: None,
                account: Account::Unknown,
                who: Str::new(),
                lists: [Playlist { id: 0, title: Str::new(), about: Str::new(), art: None }; MAX_LISTS],
                count: 0,
                refused: false,
            },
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

    pub fn act(&mut self, a: Action) {
        // Only the last of these matters, so a fast spin can't fill the queue.
        let slot = self.actions.iter().position(|q| match (q, a) {
            (Some(Action::Volume(_)), Action::Volume(_)) | (Some(Action::Prefer(_)), Action::Prefer(_)) => true,
            (Some(q), a) => *q == a,
            (None, _) => true,
        });
        if let Some(i) = slot {
            self.actions[i] = Some(a);
        }
    }

    pub fn prefer(&mut self, preferences: Preferences) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.act(Action::Prefer(preferences));
        }
    }

    /// The app for what's on, or paused.
    pub fn music_app(&self) -> Option<Module> {
        self.modules.find(match self.playback.source {
            Source::Station(_) => "radio",
            Source::Spotify => "spotify",
            Source::Nothing | Source::Other => return None,
        })
    }

    /// The next thing for the host to do.
    pub fn take_action(&mut self) -> Option<Action> {
        let first = self.actions[0].take();
        self.actions.rotate_left(1);
        first
    }

    pub(crate) fn event(&mut self, e: Event, now: u32) {
        let p = &mut self.playback;
        match e {
            Event::Rooms(names, group) => {
                p.room_count = names.len().min(MAX_ROOMS);
                for (room, name) in p.rooms.iter_mut().zip(names) {
                    *room = Str::from(name);
                }
                p.group = group;
            }
            Event::Volume(v) => p.volume = v.min(100),
            Event::State(state) => p.turn(state, now),
            Event::Track { source, title, by, art, length, state }
                if p.source == source && p.title.as_str() == Str::<96>::from(title).as_str() && p.by.as_str() == Str::<96>::from(by).as_str() =>
            {
                p.length = length;
                p.art = art;
                p.turn(state, now);
            }
            Event::Track { source, title, by, art, length, state } => {
                p.source = source;
                p.title = Str::from(title);
                p.by = Str::from(by);
                p.art = art;
                p.around = [None; 2];
                p.songs = p.songs.wrapping_add(1);
                p.length = length;
                p.played = 0;
                p.turn(state, now);
            }
            Event::Around(covers) => p.around = covers,
            Event::Level(v) => self.assistant.level = v,
            Event::Heard(text) => self.assistant.text = Str::from(text),
            Event::Reply(text) => self.talk(Talk::Done, text, now),
            Event::Failed(text) => self.talk(Talk::Failed, text, now),
            Event::SetTimer(seconds) => self.timer.start(seconds * 1000),
            Event::Unheard => self.timer.unheard = self.timer.ringing,
            Event::Wifi { name, bars } => {
                self.system.wifi = Str::from(name);
                self.system.bars = bars;
            }
            Event::Power(power) => self.system.power = power,
            Event::Preferences(preferences) => self.preferences = preferences,
            Event::UpdateReady(version) => self.system.update = Str::from(version),
            Event::Updating(percent) => self.system.progress = Some(percent.min(100)),
            Event::Time(clock) => self.clock = Some(Clock { told: now, ..clock }),
            Event::Weather(None) => self.weather = None,
            Event::SignIn(code) => self.music.code = Some(code),
            Event::Account(account) => {
                self.music.account = account;
                if account == Account::Nobody {
                    self.music.count = 0;
                }
            }
            Event::Playlists { who, lists: all } => {
                self.music.who = Str::from(who);
                self.music.count = all.len().min(MAX_LISTS);
                for (to, (id, list)) in self.music.lists.iter_mut().zip(all) {
                    let title = Str::from(list.title);
                    // Asked again, it's mostly the same.
                    let art = to.art.filter(|_| to.title.as_str() == title.as_str());
                    *to = Playlist { id: *id, title, about: Str::from(list.about), art };
                }
            }
            Event::Cover(i, art) => {
                if let Some(list) = self.music.lists.get_mut(i as usize) {
                    list.art = Some(art);
                }
            }
            Event::Queue { at, of } => {
                if of != self.queue.of {
                    self.queue.count = 0;
                }
                (self.queue.at, self.queue.of) = (at, of);
            }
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
            Event::Refused => {
                self.music.refused = true;
                p.turn(State::Stopped, now);
            }
            Event::Weather(Some(w)) => {
                let shade = match (w.image, &self.weather) {
                    (Some(image), Some(old)) if old.image == w.image && image.w > 0 => old.shade,
                    (Some(image), _) => average(&image),
                    (None, _) if w.night => gfx::rgb(0x1a2440),
                    (None, _) => gfx::rgb(0x3a76b6),
                };
                self.weather = Some(Weather { shade, ..w });
            }
            Event::Networks(_) | Event::Welcome(_) | Event::Setup(_) => {}
        }
    }

    pub(crate) fn talk(&mut self, talk: Talk, text: &str, now: u32) {
        self.assistant.talk = talk;
        self.assistant.text = Str::from(text);
        self.assistant.since = now;
        self.assistant.level = 0;
    }

    pub(crate) fn tick(&mut self, now: u32) {
        let dt = now.wrapping_sub(self.now);
        self.now = now;
        let p = &mut self.playback;
        if p.state == State::Playing && p.length > 0 {
            p.played = (p.played + dt).min(p.length * 1000);
        }
        let t = &mut self.timer;
        if t.running {
            t.left = t.left.saturating_sub(dt);
            if t.left == 0 {
                t.running = false;
                t.ringing = true;
                t.rang_at = now;
                t.buzzed_at = now;
                let rooms = if self.modules.offers(Ability::Streams) { self.playback.group } else { 0 };
                self.timer.unheard = rooms == 0;
                self.act(Action::Haptic(Haptic::Alarm));
                if rooms != 0 {
                    self.act(Action::Ring(rooms));
                }
            }
        } else if t.ringing && now.wrapping_sub(t.buzzed_at) >= BUZZ_MS {
            t.buzzed_at = now;
            self.act(Action::Haptic(Haptic::Alarm));
        }
        let p = &mut self.playback;
        if !p.on() && now.wrapping_sub(p.quiet_since) > LINGER_MS {
            p.tint = PLAIN;
        }
    }

    /// Someone answered the alarm.
    pub fn hush(&mut self) {
        self.timer.dismiss();
        self.act(Action::Hush);
    }

    pub fn volume_by(&mut self, by: i32) {
        if self.modules.offers(Ability::Volume) {
            let v = (self.playback.volume as i32 + by * 2).clamp(0, 100) as u8;
            if v != self.playback.volume {
                self.playback.volume = v;
                self.act(Action::Volume(v));
                self.act(Action::Haptic(Haptic::Tick));
            }
        }
    }

    pub fn play_station(&mut self, i: usize) {
        let s = &STATIONS[i];
        self.event(
            Event::Track { source: Source::Station(i), title: s.name, by: "", art: None, length: 0, state: State::Loading },
            self.now,
        );
        self.act(Action::PlayStation(i));
    }

    pub fn play_list(&mut self, i: usize) {
        let Playlist { id, title, art, .. } = self.music.lists[i];
        self.event(Event::Track { source: Source::Spotify, title: title.as_str(), by: "", art, length: 0, state: State::Loading }, self.now);
        self.music.refused = false;
        self.queue.of = 0;
        self.act(Action::PlayList(id));
    }

    /// Has the songs around one ready to be shown. `anew` if they could be
    /// others by now.
    pub fn show_songs(&mut self, around: usize, anew: bool) {
        const NEAR: usize = 6;
        let q = &mut self.queue;
        let here = q.song(around.saturating_sub(NEAR)).is_some() && q.song((around + NEAR).min(q.of.max(1) - 1)).is_some();
        if anew || !here && q.asked.is_none_or(|asked| asked.abs_diff(around) > MAX_SONGS / 2 - NEAR) {
            q.asked = Some(around);
            self.act(Action::Songs(around));
        }
    }

    pub fn play_song(&mut self, i: usize) {
        let Some(&Song { title, by, cover }) = self.queue.song(i) else { return };
        let art = cover.and_then(|c| c.large);
        self.event(Event::Track { source: Source::Spotify, title: title.as_str(), by: by.as_str(), art, length: 0, state: State::Loading }, self.now);
        self.queue.at = i;
        self.act(Action::PlaySong(i));
    }

    pub fn toggle(&mut self) {
        match self.playback.state {
            State::Playing | State::Loading => {
                self.playback.turn(State::Paused, self.now);
                self.act(Action::Pause);
            }
            State::Paused => {
                self.playback.turn(State::Playing, self.now);
                self.act(Action::Resume);
            }
            State::Stopped => {}
        }
    }

    pub fn has_rooms(&self) -> bool {
        self.playback.room_count > 0 && self.modules.offers(Ability::Streams)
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

/// Of a picture of the sky, which is mostly one color.
fn average(image: &Image) -> u16 {
    let (mut sum, mut n) = ([0u32; 3], 0);
    for px in image.px.as_chunks::<2>().0.iter().step_by(61) {
        let c = u16::from_ne_bytes(*px) as u32;
        (0..3).for_each(|i| sum[i] += [c >> 11, c >> 5 & 63, c & 31][i]);
        n += 1;
    }
    let [r, g, b] = sum.map(|v| (v / n.max(1)) as u16);
    r << 11 | g << 5 | b
}

/// The most vivid color there's a good amount of, as dark as the stations'.
fn tint(art: &Image) -> u16 {
    let colors = || {
        art.px.as_chunks::<2>().0.iter().step_by(3).filter_map(|px| {
            let c = u16::from_ne_bytes(*px) as u32;
            let rgb = [c >> 11, c >> 6 & 31, c & 31];
            let (most, least) = (*rgb.iter().max()?, *rgb.iter().min()?);
            // Nearly black says nothing. A red logo on a white sleeve is red.
            let kind = rgb.iter().fold(0, |k, v| k << 3 | v >> 2) as usize;
            (most >= 3).then_some((kind, rgb, 1 + (most - least) * 8))
        })
    };
    let mut weights = [0u32; 512];
    colors().for_each(|(kind, _, weight)| weights[kind] += weight);
    let best = (0..512).max_by_key(|k| weights[*k]).unwrap_or(0);
    let mut sum = [0; 3];
    colors().filter(|c| c.0 == best).for_each(|(_, rgb, weight)| (0..3).for_each(|i| sum[i] += rgb[i] * weight));
    let most = sum.into_iter().max().unwrap_or(0) / 0x28;
    if most == 0 {
        return PLAIN;
    }
    let [r, g, b] = sum.map(|v| (v / most).min(0x28));
    gfx::rgb(r << 16 | g << 8 | b)
}
