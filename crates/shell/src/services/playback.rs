//! What plays, and where.

use gfx::Image;

use super::Services;
use crate::app::{Ability, Module, Shows};
use crate::assets::TEXT_16;
use crate::color::{Tint, tint};
use crate::ground::Ground;
use crate::host::*;
use crate::stage::PLAIN;
use crate::stations::Station;
use crate::text::{Str, fit};

/// How long something paused still colors the knob. It can be resumed for as
/// long as the speaker has it.
const LINGER_MS: u32 = 5 * 60_000;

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
    pub(super) const EMPTY: Queue = Queue {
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

    pub(super) fn is_at(&mut self, at: usize, of: usize) {
        if of != self.of {
            self.count = 0;
        }
        (self.at, self.of) = (at, of);
    }

    pub(super) fn holds(&mut self, first: usize, of: usize, songs: &[Listed]) {
        // Many of them could be here already, further up or down.
        match first.checked_sub(self.first) {
            Some(up) => self.songs.rotate_left(up.min(MAX_SONGS)),
            None => self.songs.rotate_right((self.first - first).min(MAX_SONGS)),
        }
        (self.first, self.of, self.count, self.asked) = (first, of, songs.len().min(MAX_SONGS), None);
        for (to, song) in self.songs.iter_mut().zip(songs) {
            let (title, by) = (Str::from(song.title), Str::from(song.about));
            let cover = to.cover.filter(|_| to.title == title && to.by == by);
            *to = Song { title, by, cover };
        }
    }

    pub(super) fn cover(&mut self, i: usize, cover: Cover) {
        if let Some(song) = i.checked_sub(self.first).and_then(|i| self.songs[..self.count].get_mut(i)) {
            song.cover = Some(cover);
        }
    }

    /// Something else is about to be lined up.
    pub fn clear(&mut self) {
        (self.of, self.count) = (0, 0);
    }
}

/// How far along something is that ends, in ms, as they said at `since`.
#[derive(Clone, Copy)]
struct Along {
    at: u32,
    of: u32,
    since: u32,
}

pub struct Playback {
    pub state: State,
    pub source: Source,
    pub title: Str<96>,
    pub by: Str<96>,
    pub art: Option<Image>,
    pub songs: u32,
    /// Goes up with every song that starts, or is about to.
    pub starts: u32,
    /// Someone went for the one before it.
    pub back: bool,
    /// That's been counted.
    expected: bool,
    /// Of the picture.
    pub tint: Tint,
    along: Option<Along>,
    pub volume: u8,
    /// The knob is on it right now.
    pub turning: bool,
    /// When the sound last stopped.
    pub(crate) quiet_since: u32,
    pub rooms: [Str<24>; MAX_ROOMS],
    pub room_count: usize,
    pub group: u8,
    /// The knob's own room.
    pub home: Option<u8>,
}

impl Playback {
    pub(super) const NONE: Playback = Playback {
        state: State::Stopped,
        source: Source::Nothing,
        title: Str::new(),
        by: Str::new(),
        art: None,
        songs: 0,
        starts: 0,
        back: false,
        expected: false,
        tint: Tint::PLAIN,
        along: None,
        volume: 20,
        turning: false,
        quiet_since: 0,
        rooms: [Str::new(); MAX_ROOMS],
        room_count: 0,
        group: 0,
        home: None,
    };

    /// There's something to see here: a TV that's on isn't.
    pub fn shows(&self) -> bool {
        self.state.is_on() && matches!(self.source, Source::Station(_) | Source::Spotify | Source::Podcast | Source::Sound(_))
    }

    pub(super) fn is_along(&mut self, at: u32, of: u32, now: u32) {
        self.along = Some(Along { at, of, since: now });
    }

    pub(super) fn forget_along(&mut self) {
        self.along = None;
    }

    /// How much of it has played, of 1, if it ends.
    pub fn part(&self, now: u32) -> Option<f32> {
        let Along { at, of, since } = self.along.filter(|a| a.of > 0)?;
        let more = if self.state == State::Playing { now.wrapping_sub(since) } else { 0 };
        Some(((at + more) as f32 / of as f32).min(1.0))
    }

    /// Another one has come, by itself or because someone skipped.
    pub(super) fn arrived(&mut self) {
        if !core::mem::take(&mut self.expected) {
            self.starts = self.starts.wrapping_add(1);
            self.back = false;
        }
    }

    pub fn skips(&mut self, back: bool) {
        self.starts = self.starts.wrapping_add(1);
        (self.back, self.expected) = (back, true);
    }

    pub(crate) fn ground(&self) -> Ground {
        let on = if self.state.is_on() { 0.56 } else { 0.2 };
        match self.tint {
            Tint::PLAIN => Ground::Plain(PLAIN),
            tint => Ground::Lit(tint.ground(on)),
        }
    }

    /// What's playing, if it's from there.
    pub fn heard(&self, from: Source) -> Str<48> {
        let on = self.source == from && self.state == State::Playing;
        if on { Str::from(self.title.as_str()) } else { Str::new() }
    }

    /// Its color goes once it's been quiet for long enough.
    pub(super) fn fade(&mut self, now: u32) {
        if !self.state.is_on() && now.wrapping_sub(self.quiet_since) > LINGER_MS {
            self.tint = Tint::PLAIN;
        }
    }

    pub(super) fn turn(&mut self, state: State, now: u32, stations: &[Station]) {
        let was_on = self.state.is_on();
        if let Some(along) = &mut self.along {
            if self.state == State::Playing {
                along.at += now.wrapping_sub(along.since);
            }
            along.since = now;
        }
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

    fn shade(&self, stations: &[Station]) -> Tint {
        match (self.source, self.art) {
            (Source::Station(i), _) => Tint::of(stations[i].color),
            (Source::Sound(sound), _) => tint(&sound.picture()),
            (_, Some(art)) => tint(&art),
            _ => Tint::PLAIN,
        }
    }
}

impl Services {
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

    /// What to do about it, if there's no network. A tap then goes there.
    pub fn offline(&self) -> Option<&'static str> {
        (self.system.wifi.is_empty() && self.playback.room_count == 0).then_some("No Wi-Fi. Tap to connect")
    }

    /// Why nothing would be heard.
    pub fn silent(&self) -> Option<&'static str> {
        if !self.modules.offers(Ability::Speakers) {
            Some("Add a speaker app on the web")
        } else if self.playback.room_count == 0 {
            self.offline().or(Some("No speakers. Check Wi-Fi"))
        } else {
            None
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

    /// How far the cover of what plays gives way to a finger. It comes out a
    /// little with the beat.
    pub fn give(&self) -> f32 {
        self.press - self.beat * 0.55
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
}
