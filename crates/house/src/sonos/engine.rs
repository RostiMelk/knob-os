use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_time::Duration;
use shell::assets::Station;
use shell::gfx::Image;
use shell::services::{MAX_ROOMS, MAX_SONGS, first_song, Source, State};
use shell::Action;

use super::household::{self, Member};
use super::track::{Now, Player, songs, station_uri};
use super::{CONTENT, PORT, Service, TOPOLOGY, TRANSPORT, VOLUME, call, field};
use crate::Memory;
use crate::covers::Leafed;
use crate::link::News;
use crate::net::{Ask, Net, Trouble};
use crate::spotify::{Kind, List};
use crate::xml::escape;

/// How often to ask what's playing, while something is and while nothing is.
const POLL_MS: u64 = 1_000;
const IDLE_POLL_MS: u64 = 2_000;
const LOOK_MS: u64 = 15_000;
const RETRY_MS: u64 = 1_000;
/// How often to ask the other rooms, while it's quiet here.
const ROUND_MS: u64 = 4_000;
/// Something paused may be about to go on, and whoever touched the knob isn't
/// done with it.
const PAUSED_MS: u64 = 60_000;
/// Rooms chosen by hand stay for longer, even quiet ones.
const CHOSEN_MS: u64 = 10 * 60_000;
/// A speaker says what it did before for a moment after it's told to do
/// something else.
const SETTLE_MS: u64 = 600;
const REGROUP_MS: u64 = 1_200;
/// Turning again after this long is a new gesture. Within one, speakers keep
/// their volumes in proportion to where they were at the start.
const GESTURE_MS: u64 = 2_000;
const FADE_MS: u64 = 1_500;
const FADE_STEP_MS: u64 = 100;
/// How loud the timer is, unless the music is louder.
const RING_VOLUME: u8 = 30;
/// Where everyone has agreed to look for each other.
const EVERYONE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
const ANY_SPEAKER: &[u8] = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\n\
    ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
/// The one the Sonos app uses itself, and the only one that works at home.
const KEY: (&str, &str) = ("X-Sonos-Api-Key", "123e4567-e89b-12d3-a456-426655440000");

/// Stopping a station takes the sound down first, and puts the volume back
/// once it's quiet.
struct Fade {
    from: u8,
    since: u64,
    next: u64,
}

/// A sound that plays over the music, on one speaker.
struct Clip {
    at: SocketAddrV4,
    player: String,
    id: String,
}

/// Everything about the speakers. It does one thing at a time, so what it asks
/// and what it's told can't cross.
pub struct Sonos<'a, N, M> {
    net: &'a N,
    memory: M,
    stations: &'static [Station],
    /// Where a speaker can get the timer's sound.
    chime: fn(Ipv4Addr) -> String,
    members: Vec<Member>,
    /// What the interface calls each room by its place.
    rooms: Vec<Member>,
    /// The room the knob is for. It can be gone for a while.
    room: String,
    /// The one it's about instead, while something plays there and nothing at
    /// home.
    away: Option<String>,
    /// Until then it isn't about to go anywhere.
    stays: u64,
    next_round: u64,
    /// What was last heard, and since when if it was there to hear that.
    state: Option<State>,
    since: Option<u64>,
    /// Who to talk to about it.
    lead: Option<Member>,
    told_rooms: Option<(Vec<String>, u8)>,
    online: bool,
    next_poll: u64,
    next_look: u64,
    /// How often in a row it got no answer.
    silent: u32,
    source: Source,
    /// What was on when it last asked what's lined up.
    lined_up: (String, u32),
    volume: u8,
    turned: Option<u64>,
    fade: Option<Fade>,
    clips: Vec<Clip>,
    picture: Option<(String, Image)>,
    wanted: Option<String>,
    covers: Option<Leafed>,
    news: Vec<News>,
}

impl<'a, N: Net, M: Memory> Sonos<'a, N, M> {
    pub fn new(net: &'a N, memory: M, stations: &'static [Station], chime: fn(Ipv4Addr) -> String) -> Self {
        Sonos {
            net,
            stations,
            chime,
            members: Vec::new(),
            rooms: Vec::new(),
            room: memory.get("room").unwrap_or_default(),
            memory,
            away: None,
            stays: 0,
            next_round: 0,
            state: None,
            since: None,
            lead: None,
            told_rooms: None,
            online: false,
            next_poll: 0,
            next_look: 0,
            silent: 0,
            source: Source::Nothing,
            lined_up: Default::default(),
            volume: 0,
            turned: None,
            fade: None,
            clips: Vec::new(),
            picture: None,
            wanted: None,
            covers: None,
            news: Vec::new(),
        }
    }

    /// What the interface should hear.
    pub fn news(&mut self) -> Vec<News> {
        core::mem::take(&mut self.news)
    }

    /// The address of a picture it would like to have.
    pub fn wanted(&mut self) -> Option<String> {
        self.wanted.take()
    }

    pub fn covers(&mut self) -> Option<Leafed> {
        self.covers.take()
    }

    pub fn got(&mut self, url: String, picture: Image) {
        self.picture = Some((url, picture));
        self.next_poll = 0;
    }

    /// When `tick` has something to do next.
    pub fn due(&self) -> u64 {
        let fade = self.fade.as_ref().map_or(u64::MAX, |f| f.next);
        let round = if self.state.is_some() { self.next_round } else { u64::MAX };
        self.next_poll.min(self.next_look).min(fade).min(round)
    }

    pub async fn tick(&mut self, now: u64) {
        let online = self.net.address().is_some();
        if !online {
            self.online = false;
            self.heard(None, now);
            (self.next_poll, self.next_look) = (now + POLL_MS, now + POLL_MS);
            return;
        }
        if !core::mem::replace(&mut self.online, true) {
            // They may have been regrouped meanwhile.
            self.next_look = now;
        }
        if now >= self.next_look {
            let found = self.look().await;
            self.next_look = now + if found { LOOK_MS } else { RETRY_MS };
            self.next_poll = now;
        }
        self.step_fade(now).await;
        if self.state.is_some() && now >= self.next_round {
            self.next_round = now + ROUND_MS;
            self.look_around(now).await;
        }
        if now >= self.next_poll {
            let playing = self.poll(now).await;
            self.next_poll = now + if playing { POLL_MS } else { IDLE_POLL_MS };
        }
    }

    pub async fn perform(&mut self, action: Action, now: u64) {
        if self.net.address().is_none() {
            return;
        }
        // Playing again calls a stop off. Anything else comes after it.
        if self.fade.is_some() && action != Action::Pause {
            self.end_fade(!matches!(action, Action::PlayStation(_) | Action::Resume)).await;
        }
        if !matches!(action, Action::Songs(_) | Action::Ring(_) | Action::Hush) {
            self.stays = self.stays.max(now + PAUSED_MS);
        }
        let mut settle = SETTLE_MS;
        match action {
            Action::PlayStation(i) => {
                self.go(None);
                if self.lead.is_none()
                    && let Some(first) = self.rooms.first().cloned()
                {
                    self.choose(&first);
                }
                let uri = station_uri(self.stations[i].url);
                if self.set_uri(&uri).await.is_ok() {
                    self.play().await;
                }
            }
            Action::Resume => self.play().await,
            Action::Pause if matches!(self.source, Source::Station(_)) => {
                if self.fade.is_none() {
                    return self.start_fade(now).await;
                }
            }
            Action::Pause => _ = self.ask(&TRANSPORT, "Pause", "").await,
            Action::Skip(by) => {
                let way = if by > 0 { "Next" } else { "Previous" };
                for _ in 0..by.unsigned_abs().min(5) {
                    _ = self.ask(&TRANSPORT, way, "").await;
                }
            }
            Action::Songs(around) => return self.tell_songs(around).await,
            Action::PlaySong(i) => {
                let place = format!("<Unit>TRACK_NR</Unit><Target>{}</Target>", i + 1);
                if self.ask(&TRANSPORT, "Seek", &place).await.is_ok() {
                    self.play().await;
                }
            }
            Action::Volume(v) => {
                let gesture = self.turned.is_none_or(|t| now - t > GESTURE_MS);
                self.turned = Some(now);
                return self.set_volume(v, gesture).await;
            }
            Action::Group(bits) => {
                self.stays = now + CHOSEN_MS;
                self.group(bits).await;
                self.next_look = now + REGROUP_MS;
                settle = REGROUP_MS;
            }
            Action::Room(i) => {
                let Some(room) = self.rooms.get(i as usize).cloned() else { return };
                self.stays = now + CHOSEN_MS;
                self.choose(&room);
                settle = 0;
            }
            Action::Ring(bits) => return self.ring(bits).await,
            Action::Hush => return self.hush().await,
            _ => return,
        }
        self.next_poll = now + settle;
    }

    /// `uri` is Spotify's own. The household's Spotify plays it, so nobody has
    /// to be signed in here.
    pub async fn play_list(&mut self, list: &List, now: u64) {
        self.stays = self.stays.max(now + PAUSED_MS);
        self.go(None);
        if self.lead.is_none()
            && let Some(first) = self.rooms.first().cloned()
        {
            self.choose(&first);
        }
        let Some(lead) = self.lead.as_ref().map(|l| l.id.clone()) else {
            return self.news.push(News::State(State::Stopped));
        };
        if self.fade.is_some() {
            self.end_fade(true).await;
        }
        let mut added = Err(Trouble::Garbled);
        // Which one it is depends on where the account is from.
        for service in ["2311", "3079"] {
            added = self.ask(&TRANSPORT, "AddURIToQueue", &queued(list, service)).await;
            if !matches!(added, Err(Trouble::Garbled)) {
                break;
            }
        }
        let Ok(added) = added else {
            self.source = Source::Nothing;
            self.news.push(News::Refused);
            return self.next_poll = now + SETTLE_MS;
        };
        // What was there before goes only now that there's something instead.
        let before = field(&added, "FirstTrackNumberEnqueued").parse::<u32>().unwrap_or(1).saturating_sub(1);
        if before > 0 {
            let all = format!("<UpdateID>0</UpdateID><StartingIndex>1</StartingIndex><NumberOfTracks>{before}</NumberOfTracks>");
            _ = self.ask(&TRANSPORT, "RemoveTrackRangeFromQueue", &all).await;
        }
        if self.set_uri(&format!("x-rincon-queue:{lead}#0")).await.is_ok() {
            self.play().await;
        }
        self.next_poll = now + SETTLE_MS;
    }

    async fn ask(&self, service: &Service, action: &str, with: &str) -> Result<String, Trouble> {
        let at = self.lead.as_ref().ok_or(Trouble::Address)?.at;
        call(self.net, at, service, action, with).await
    }

    async fn play(&self) {
        _ = self.ask(&TRANSPORT, "Play", "<Speed>1</Speed>").await;
    }

    async fn set_uri(&self, uri: &str) -> Result<String, Trouble> {
        let with = format!("<CurrentURI>{}</CurrentURI><CurrentURIMetaData></CurrentURIMetaData>", escape(uri));
        self.ask(&TRANSPORT, "SetAVTransportURI", &with).await
    }

    async fn set_volume(&mut self, v: u8, gesture: bool) {
        self.volume = v;
        if gesture {
            _ = self.ask(&VOLUME, "SnapshotGroupVolume", "").await;
        }
        _ = self.ask(&VOLUME, "SetGroupVolume", &format!("<DesiredVolume>{v}</DesiredVolume>")).await;
    }

    async fn player(&self) -> Option<Player> {
        self.player_of(self.lead.as_ref()?).await
    }

    async fn player_of(&self, lead: &Member) -> Option<Player> {
        Player::parse(&call(self.net, lead.at, &TRANSPORT, "GetTransportInfo", "").await.ok()?)
    }

    /// Whether something plays there that has an app here. A TV hasn't.
    async fn plays(&self, lead: &Member) -> bool {
        if !matches!(self.player_of(lead).await, Some(Player::Playing | Player::Changing)) {
            return false;
        }
        let Ok(position) = call(self.net, lead.at, &TRANSPORT, "GetPositionInfo", "").await else { return false };
        matches!(Now::parse(&position, lead.at, self.stations).source, Source::Station(_) | Source::Spotify)
    }

    /// Who runs the group a room is in.
    fn lead_of(&self, room: &str) -> Option<&Member> {
        let room = self.members.iter().find(|m| m.id == room)?;
        self.members.iter().find(|m| m.id == room.lead).or(Some(room))
    }

    /// It's about another room from here on, or about its own again.
    fn go(&mut self, away: Option<String>) {
        if self.away == away {
            return;
        }
        self.away = away;
        self.lead = self.lead_of(self.away.as_ref().unwrap_or(&self.room)).cloned();
        self.lined_up = Default::default();
        (self.state, self.since, self.silent, self.next_poll) = (None, None, 0, 0);
        self.tell_rooms();
    }

    fn heard(&mut self, state: Option<State>, now: u64) {
        if self.state != state {
            self.since = self.state.map(|_| now);
            self.state = state;
        }
    }

    /// While its own room is quiet it goes where something plays, and comes
    /// back once that's over or something plays at home.
    async fn look_around(&mut self, now: u64) {
        let turning = self.turned.is_some_and(|t| now - t <= GESTURE_MS);
        if self.room.is_empty() || self.fade.is_some() || turning || now < self.stays {
            return;
        }
        let home = self.lead_of(&self.room).cloned();
        if self.away.is_some()
            && let Some(home) = &home
            && self.plays(home).await
        {
            return self.go(None);
        }
        let over = match self.state {
            Some(State::Playing | State::Loading) => false,
            Some(State::Paused) => self.since.is_none_or(|t| now - t > PAUSED_MS),
            _ => true,
        };
        if !over {
            return;
        }
        let here = self.lead.as_ref().map(|l| l.id.clone());
        let others: Vec<Member> = self
            .rooms
            .iter()
            .filter(|m| m.id == m.lead && Some(&m.id) != here.as_ref() && Some(&m.id) != home.as_ref().map(|h| &h.id))
            .cloned()
            .collect();
        for lead in others {
            if self.plays(&lead).await {
                return self.go(Some(lead.id));
            }
        }
        self.go(None);
    }

    /// Reads who's there and who plays with whom.
    async fn look(&mut self) -> bool {
        let Some(answer) = self.ask_anyone().await else { return false };
        let members = household::parse(&answer);
        if members.is_empty() {
            return false;
        }
        self.members = members;
        let mut rooms: Vec<Member> = self.members.iter().filter(|m| !m.hidden).cloned().collect();
        rooms.sort_by(|a, b| (&a.room, &a.id).cmp(&(&b.room, &b.id)));
        rooms.truncate(MAX_ROOMS);
        self.rooms = rooms;
        if self.room.is_empty() {
            // What the radio was set to, or the only one there is.
            let known = self.memory.get("speaker").and_then(|ip| ip.parse::<Ipv4Addr>().ok());
            let first = match known {
                Some(ip) => self.rooms.iter().find(|m| *m.at.ip() == ip),
                None => None,
            };
            if let Some(m) = first.or(self.rooms.first().filter(|_| self.rooms.len() == 1)).cloned() {
                self.choose(&m);
            }
        }
        if self.away.as_ref().is_some_and(|a| self.lead_of(a).is_none()) {
            self.go(None);
        }
        self.lead = self.lead_of(self.away.as_ref().unwrap_or(&self.room)).cloned();
        if let Some(lead) = &self.lead {
            self.memory.set("speaker", &format!("{}", lead.at.ip()));
        }
        self.tell_rooms();
        true
    }

    /// Any speaker can describe them all.
    async fn ask_anyone(&self) -> Option<String> {
        let saved = self.memory.get("speaker").and_then(|ip| Some(SocketAddrV4::new(ip.parse().ok()?, PORT)));
        let known = self.lead.iter().chain(&self.members).map(|m| m.at).chain(saved);
        for at in known.take(3) {
            if let Ok(answer) = call(self.net, at, &TOPOLOGY, "GetZoneGroupState", "").await {
                return Some(answer);
            }
        }
        let hello = self.net.shout(EVERYONE, ANY_SPEAKER, Duration::from_secs(3)).await?;
        let hello = String::from_utf8(hello).ok()?;
        let line = hello.lines().find(|l| l.get(..9).is_some_and(|name| name.eq_ignore_ascii_case("location:")))?;
        let at = household::address(line[9..].trim())?;
        call(self.net, at, &TOPOLOGY, "GetZoneGroupState", "").await.ok()
    }

    fn choose(&mut self, m: &Member) {
        self.away = None;
        self.room = m.id.clone();
        self.memory.set("room", &m.id);
        self.lead = self.members.iter().find(|l| l.id == m.lead).or(Some(m)).cloned();
    }

    /// Rooms that play what the knob's room plays.
    fn together(&self) -> Vec<Member> {
        let Some(lead) = &self.lead else { return Vec::new() };
        self.rooms.iter().filter(|m| m.lead == lead.id).cloned().collect()
    }

    fn tell_rooms(&mut self) {
        let lead = self.lead.as_ref().map(|l| &l.id);
        let bits = self.rooms.iter().enumerate().map(|(i, m)| ((Some(&m.lead) == lead) as u8) << i).sum();
        let names = self.rooms.iter().map(|m| m.room.clone()).collect();
        let now = Some((names, bits));
        if self.told_rooms != now {
            self.told_rooms = now;
            let (names, bits) = self.told_rooms.clone().unwrap();
            self.news.push(News::Rooms(names, bits));
        }
    }

    /// Makes these rooms the ones that play together. What plays goes on
    /// playing: rooms join before others leave, so there's always one to carry
    /// it over.
    async fn group(&mut self, bits: u8) {
        let wanted: Vec<Member> =
            self.rooms.iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, m)| m.clone()).collect();
        let Some(first) = wanted.first() else { return };
        let mut now = self.together();
        let stays = |m: &Member| wanted.iter().any(|w| w.id == m.id);
        let silent = !matches!(self.player().await, Some(Player::Playing | Player::Changing));
        if !now.iter().any(stays) && (now.is_empty() || silent) {
            // Nothing to carry over: go to them, and leave these as they are.
            self.choose(first);
            now = self.together();
        }
        let Some(lead) = self.lead.clone() else { return };
        for m in wanted.iter().filter(|w| !now.iter().any(|n| n.id == w.id)) {
            let with = format!(
                "<CurrentURI>x-rincon:{}</CurrentURI><CurrentURIMetaData></CurrentURIMetaData>",
                lead.id
            );
            _ = call(self.net, m.at, &TRANSPORT, "SetAVTransportURI", &with).await;
        }
        // The lead goes last. The others then pick a new one.
        let mut leaving: Vec<&Member> = now.iter().filter(|m| !stays(m)).collect();
        leaving.sort_by_key(|m| m.id == lead.id);
        for m in leaving {
            _ = call(self.net, m.at, &TRANSPORT, "BecomeCoordinatorOfStandaloneGroup", "").await;
        }
        let has = |id: &str| wanted.iter().any(|m| m.id == id);
        if has(&self.room) {
            self.away = None;
        } else if let Some(away) = &mut self.away {
            if !has(away) {
                *away = first.id.clone();
            }
        } else {
            self.room = first.id.clone();
            self.memory.set("room", &self.room);
        }
        // The interface already shows what was asked for. What came of it
        // follows even if it's what it was.
        self.told_rooms = None;
    }

    async fn start_fade(&mut self, now: u64) {
        let from = self.volume;
        if from == 0 {
            _ = self.ask(&TRANSPORT, "Stop", "").await;
            self.next_poll = now + SETTLE_MS;
            return;
        }
        // Each speaker comes back to its own.
        self.set_volume(from, true).await;
        self.fade = Some(Fade { from, since: now, next: now + FADE_STEP_MS });
    }

    async fn end_fade(&mut self, stop: bool) {
        let Some(fade) = self.fade.take() else { return };
        if stop {
            _ = self.ask(&TRANSPORT, "Stop", "").await;
        }
        self.set_volume(fade.from, false).await;
    }

    async fn step_fade(&mut self, now: u64) {
        let Some(fade) = self.fade.as_mut().filter(|f| now >= f.next) else { return };
        let left = FADE_MS.saturating_sub(now - fade.since);
        if left == 0 {
            self.end_fade(true).await;
            self.next_poll = now + SETTLE_MS;
            return;
        }
        fade.next = now + FADE_STEP_MS;
        // Easing out: the scale is close to loudness, so a straight line stays
        // loud and then drops off.
        let level = (fade.from as u64 * left * left / (FADE_MS * FADE_MS)) as u8;
        self.set_volume(level, false).await;
    }

    /// Asks what plays, and tells. Says whether anything does.
    async fn poll(&mut self, now: u64) -> bool {
        // The stop is decided. What still trails off isn't news.
        if self.lead.is_none() || self.fade.is_some() {
            return self.fade.is_some();
        }
        let (Some(player), Ok(position)) =
            (self.player().await, self.ask(&TRANSPORT, "GetPositionInfo", "").await)
        else {
            self.silent += 1;
            if self.silent == 3 {
                self.heard(Some(State::Stopped), now);
                self.source = Source::Nothing;
                self.news.push(News::State(State::Stopped));
                self.next_look = now;
            }
            return false;
        };
        self.silent = 0;
        self.tell_queue(&position).await;
        if let Ok(answer) = self.ask(&VOLUME, "GetGroupVolume", "").await
            && self.turned.is_none_or(|t| now - t > GESTURE_MS)
            && let Ok(v) = field(&answer, "CurrentVolume").parse::<u8>()
        {
            self.volume = v.min(100);
            self.news.push(News::Volume(self.volume));
        }
        let at = self.lead.as_ref().map(|l| l.at).unwrap();
        let mut track = Now::parse(&position, at, self.stations);
        let state = match player {
            Player::Playing => State::Playing,
            Player::Changing => State::Loading,
            // A phone that has gone leaves a player that's paused, on nothing.
            _ if track.known() => State::Paused,
            _ => State::Stopped,
        };
        if state == State::Stopped || track.source == Source::Nothing {
            self.source = Source::Nothing;
            self.heard(Some(State::Stopped), now);
            self.news.push(News::State(State::Stopped));
            return false;
        }
        self.heard(Some(state), now);
        if !track.known() {
            track.title = track.from.into();
        }
        self.source = track.source;
        let art = match &self.picture {
            Some((url, picture)) if *url == track.art => Some(*picture),
            _ => None,
        };
        if art.is_none() && !track.art.is_empty() {
            self.wanted = Some(track.art);
        }
        self.news.push(News::Track { source: track.source, title: track.title, by: track.by, art, length: track.length, state });
        matches!(state, State::Playing | State::Loading)
    }

    /// Tells how many songs are lined up. That only changes along with the song,
    /// as far as anyone can see here.
    async fn tell_queue(&mut self, position: &str) {
        let place = field(position, "Track").parse::<u32>().unwrap_or(0);
        let now = (field(position, "TrackURI"), place);
        if self.lined_up == now {
            return;
        }
        let Ok(media) = self.ask(&TRANSPORT, "GetMediaInfo", "").await else { return };
        self.lined_up = now;
        let queue = field(&media, "CurrentURI").starts_with("x-rincon-queue:");
        let of = if queue { field(&media, "NrTracks").parse().unwrap_or(0) } else { 0 };
        let at = (place as usize).saturating_sub(1);
        self.news.push(News::Queue { at, of });
        // Nobody asked, but someone could go to the next one any moment.
        if of > 0 {
            self.look_through(at).await;
        }
    }

    async fn tell_songs(&mut self, around: usize) {
        if let Some(songs) = self.look_through(around).await {
            self.news.push(songs);
        }
    }

    /// The songs around one. Their covers follow by themselves.
    async fn look_through(&mut self, around: usize) -> Option<News> {
        let first = first_song(around);
        let which = format!(
            "<ObjectID>Q:0</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>dc:title,dc:creator,upnp:albumArtURI</Filter>\
             <StartingIndex>{first}</StartingIndex><RequestedCount>{MAX_SONGS}</RequestedCount><SortCriteria></SortCriteria>"
        );
        let answer = self.ask(&CONTENT, "Browse", &which).await.ok()?;
        let of = field(&answer, "TotalMatches").parse().unwrap_or(0);
        let at = self.lead.as_ref()?.at;
        let (names, covers) = songs(&answer, at).into_iter().map(|(title, by, cover)| ((title, by), cover)).unzip();
        self.covers = Some(Leafed { first, around, covers });
        Some(News::Songs { first, of, songs: names })
    }

    /// Plays the timer's sound over whatever plays, on every speaker by
    /// itself. In a group that matters: a speaker that isn't its lead can't be
    /// given anything else to play.
    async fn ring(&mut self, bits: u8) {
        self.hush().await;
        let Some(ours) = self.net.address() else { return };
        // It's for whoever is at the knob, wherever the music is.
        let home = self.lead_of(&self.room).filter(|_| self.away.is_some()).map(|l| l.id.clone());
        let rings = |i: usize, m: &Member| home.as_ref().map_or(bits >> i & 1 == 1, |home| m.lead == *home);
        let volume = self.volume.max(RING_VOLUME);
        let body = format!(
            "{{\"name\":\"Timer\",\"appId\":\"knob-os\",\"clipType\":\"CUSTOM\",\"priority\":\"HIGH\",\
             \"volume\":{volume},\"streamUrl\":\"{}\"}}",
            (self.chime)(ours)
        );
        for (_, m) in self.rooms.iter().enumerate().filter(|(i, m)| rings(*i, m)) {
            let url = clips(m.at, &m.id);
            let ask = Ask {
                method: "POST",
                headers: &[KEY, ("Content-Type", "application/json")],
                body: body.as_bytes(),
                anyone: true,
                ..Ask::get(&url)
            };
            // Once more if it doesn't take it: this is an alarm.
            for _ in 0..2 {
                let Ok(answer) = self.net.fetch(&ask).await else { continue };
                if answer.ok() {
                    let id = crate::json::text(answer.text(), "id").unwrap_or_default();
                    self.clips.push(Clip { at: m.at, player: m.id.clone(), id });
                    break;
                }
            }
        }
        if self.clips.is_empty() {
            self.news.push(News::Unheard);
        }
    }

    async fn hush(&mut self) {
        for clip in core::mem::take(&mut self.clips) {
            let url = format!("{}/{}", clips(clip.at, &clip.player), clip.id);
            let ask = Ask { method: "DELETE", headers: &[KEY], anyone: true, ..Ask::get(&url) };
            _ = self.net.fetch(&ask).await;
        }
    }
}

/// How the Sonos app itself asks for something of Spotify's.
fn queued(list: &List, service: &str) -> String {
    let (kind, class) = match list.kind {
        Kind::Liked => ("100e206c", "playlistContainer"),
        Kind::Playlist => ("1006206c", "playlistContainer"),
        Kind::Album => ("1004206c", "album.musicAlbum"),
    };
    let id = format!("{kind}{}", list.uri.replace(':', "%3a"));
    let about = format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">\
         <item id=\"{id}\" parentID=\"-1\" restricted=\"true\"><dc:title>{}</dc:title>\
         <upnp:class>object.container.{class}</upnp:class>\
         <desc id=\"cdudn\" nameSpace=\"urn:schemas-rinconnetworks-com:metadata-1-0/\">SA_RINCON{service}_X_#Svc{service}-0-Token</desc>\
         </item></DIDL-Lite>",
        escape(&list.title)
    );
    format!(
        "<EnqueuedURI>x-rincon-cpcontainer:{id}</EnqueuedURI><EnqueuedURIMetaData>{}</EnqueuedURIMetaData>\
         <DesiredFirstTrackNumberEnqueued>0</DesiredFirstTrackNumberEnqueued><EnqueueAsNext>0</EnqueueAsNext>",
        escape(&about)
    )
}

fn clips(at: SocketAddrV4, player: &str) -> String {
    format!("https://{}:1443/api/v1/players/{player}/audioClip", at.ip())
}
