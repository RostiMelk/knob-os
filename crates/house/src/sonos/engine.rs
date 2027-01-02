use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_time::{Duration, Instant};
use shell::gfx::Image;
use shell::{Event, MAX_ROOMS, MAX_SONGS, Order, RING_MS, Source, State, Station, first_song};

use super::household::{self, Member};
use super::track::{Now, Player, episode, songs, station_uri};
use super::unfinished::Unfinished;
use super::{CONTENT, Kind, Leafed, PORT, Playable, SOON, Service, TOPOLOGY, TRANSPORT, VOLUME, call, field};
use crate::chime;
use crate::link::{Line, News};
use crate::net::{Answer, Ask, Net, Trouble};
use crate::xml::escape;
use crate::{Key, Memory, assistant, sounds};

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
/// Longer than any sound of ours. There's nothing left to stop after that.
const CLIP: Duration = Duration::from_millis(RING_MS as u64 + 10_000);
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
    since: Instant,
}

/// Everything about the speakers. It does one thing at a time, so what it asks
/// and what it's told can't cross.
pub struct Sonos<'a, N, M> {
    net: &'a N,
    stations: &'static [Station],
    memory: M,
    playlist: &'a dyn Fn(u32) -> Option<Playable>,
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
    told_home: Option<u8>,
    online: bool,
    next_poll: u64,
    next_look: u64,
    /// For how long an order that was just carried out takes to show.
    settle: Option<u64>,
    /// Rooms were regrouped, and `rooms` doesn't say so yet.
    regrouped: bool,
    /// The ones someone would like together next, once it does.
    regroup: Option<Vec<String>>,
    /// How often in a row it got no answer.
    silent: u32,
    source: Source,
    /// What was on when it last asked what's lined up.
    lined_up: (String, u32),
    volume: u8,
    turned: Option<u64>,
    fade: Option<Fade>,
    clips: Vec<Clip>,
    /// Where the picture of what's on is, and the picture once it's there.
    picture: (String, Option<Image>),
    wanted: Option<String>,
    covers: Option<Leafed>,
    unfinished: Unfinished,
    /// Which episode is to go on, and from where.
    resumes: Option<(String, i32)>,
    news: Vec<News>,
}

impl<'a, N: Net, M: Memory> Sonos<'a, N, M> {
    pub fn new(net: &'a N, memory: M, playlist: &'a dyn Fn(u32) -> Option<Playable>, stations: &'static [Station]) -> Self {
        let unfinished = Unfinished::new(&memory);
        let news = Vec::from([News::Unfinished(unfinished.all().into())]);
        Sonos {
            net,
            stations,
            playlist,
            members: Vec::new(),
            rooms: Vec::new(),
            room: memory.get(Key::Room).unwrap_or_default(),
            memory,
            away: None,
            stays: 0,
            next_round: 0,
            state: None,
            since: None,
            lead: None,
            told_rooms: None,
            told_home: None,
            online: false,
            next_poll: 0,
            next_look: 0,
            settle: None,
            regrouped: false,
            regroup: None,
            silent: 0,
            source: Source::Nothing,
            lined_up: Default::default(),
            volume: 0,
            turned: None,
            fade: None,
            clips: Vec::new(),
            picture: Default::default(),
            wanted: None,
            covers: None,
            unfinished,
            resumes: None,
            news,
        }
    }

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
        if self.picture.0 == url {
            self.picture.1 = Some(picture);
            self.next_poll = 0;
        }
    }

    /// When `tick` has something to do next.
    pub fn due(&self) -> u64 {
        let fade = self.fade.as_ref().map_or(u64::MAX, |f| f.next);
        let round = if self.state.is_some() { self.next_round } else { u64::MAX };
        let look = if self.settle.is_some() { 0 } else { self.next_look };
        self.next_poll.min(look).min(fade).min(round)
    }

    pub async fn tick(&mut self, now: u64) {
        let online = self.net.address().is_some();
        if !online {
            self.online = false;
            self.heard(None, now);
            self.settle = None;
            if self.regroup.take().is_some() {
                self.told_rooms = None;
            }
            (self.next_poll, self.next_look) = (now + POLL_MS, now + POLL_MS);
            if let Some(fade) = &mut self.fade {
                fade.next = now + POLL_MS;
            }
            return;
        }
        if let Some(ms) = self.settle.take() {
            self.next_poll = now + ms;
            if self.regrouped {
                self.next_look = now + REGROUP_MS;
            }
        }
        if !core::mem::replace(&mut self.online, true) {
            // They may have been regrouped meanwhile.
            self.next_look = now;
        }
        if now >= self.next_look {
            let found = self.look().await;
            self.next_look = now + if found { LOOK_MS } else { RETRY_MS };
            self.next_poll = now;
            if found {
                self.regrouped = false;
                match self.regroup.take() {
                    Some(ids) if self.rooms.iter().any(|m| ids.contains(&m.id)) => {
                        self.end_fade(true).await;
                        return self.group(&ids).await;
                    }
                    _ => self.tell_rooms(),
                }
            }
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

    pub async fn perform(&mut self, order: Order, now: u64) {
        let Some(ours) = self.net.address() else { return self.fail(order) };
        // Playing again calls a stop off. Anything else comes after it.
        if self.fade.is_some() && order != Order::Pause {
            self.end_fade(!matches!(order, Order::PlayStation(_) | Order::PlaySound { .. } | Order::Resume)).await;
        }
        if !matches!(order, Order::Songs(_) | Order::Ring | Order::Ready | Order::Say | Order::Hush) {
            self.stays = self.stays.max(now + PAUSED_MS);
        }
        let mut settle = SETTLE_MS;
        match order {
            Order::PlayStation(i) => {
                self.go_home();
                match self.set_uri(&station_uri(self.stations[i].url)).await {
                    Ok(_) => self.play().await,
                    Err(_) => self.fail(order),
                }
            }
            Order::PlaySound { sound, minutes } => {
                self.go_home();
                match self.set_uri(&sounds::address(ours, sound, minutes)).await {
                    Ok(_) => self.play().await,
                    Err(_) => self.fail(order),
                }
            }
            Order::PlayList(id) => {
                self.go_home();
                // The interface has forgotten it, whatever comes of this.
                self.lined_up = Default::default();
                self.resumes = None;
                let played = match (self.playlist)(id).or_else(|| self.unfinished.find(id)) {
                    Some(list) => self.play_list(&list).await,
                    None => Err(Trouble::Address),
                };
                match played {
                    Ok(()) => {}
                    Err(Trouble::Refused) => self.news.push(Event::Refused.into()),
                    Err(_) => self.fail(order),
                }
            }
            Order::PlaySong(_) | Order::Resume if self.lead.is_none() => return self.fail(order),
            Order::Resume => self.play().await,
            Order::Pause if matches!(self.source, Source::Station(_) | Source::Sound(_)) => {
                if self.fade.is_none() {
                    return self.start_fade(now).await;
                }
            }
            Order::Pause => _ = self.ask(&TRANSPORT, "Pause", "").await,
            Order::Skip(by) => {
                let way = if by > 0 { "Next" } else { "Previous" };
                for _ in 0..by.unsigned_abs().min(5) {
                    _ = self.ask(&TRANSPORT, way, "").await;
                }
            }
            Order::Jump(by) => {
                let Ok(position) = self.ask(&TRANSPORT, "GetPositionInfo", "").await else { return };
                let Some(at) = seconds(&field(&position, "RelTime")) else { return };
                // Past the end it would be refused.
                let end = seconds(&field(&position, "TrackDuration")).filter(|end| *end > 0).map_or(i32::MAX, |end| end - 2);
                let to = (at + by).min(end).max(0);
                self.resumes = None;
                self.go_to(to).await;
            }
            Order::Songs(around) => return self.tell_songs(around).await,
            Order::PlaySong(i) => {
                match self.go_to_song(i).await {
                    Ok(_) => self.play().await,
                    Err(_) => self.lined_up = Default::default(),
                }
            }
            Order::Volume(v) => {
                let gesture = self.turned.is_none_or(|t| now - t > GESTURE_MS);
                self.turned = Some(now);
                return self.set_volume(v, gesture).await;
            }
            Order::Group(bits) => {
                self.stays = now + CHOSEN_MS;
                let ids = self.rooms.iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, m)| m.id.clone()).collect();
                if self.regrouped {
                    self.regroup = Some(ids);
                    return;
                }
                return self.group(&ids).await;
            }
            Order::Room(i) => {
                let Some(room) = self.rooms.get(i as usize).cloned() else { return };
                self.stays = now + CHOSEN_MS;
                self.choose(&room);
                self.tell_rooms();
                settle = 0;
            }
            Order::Ring => return self.ring(ours).await,
            Order::Ready => return self.ready().await,
            Order::Say => return self.say(ours).await,
            Order::Hush => return self.hush().await,
        }
        self.settle = Some(settle);
    }

    /// The interface shows what was asked for right away. This takes it back.
    fn fail(&mut self, order: Order) {
        let news = match order {
            Order::Ring => Event::Unheard,
            Order::PlayStation(_) | Order::PlaySound { .. } | Order::PlayList(_) | Order::PlaySong(_) | Order::Resume => Event::State(State::Stopped),
            Order::Group(_) => return self.told_rooms = None,
            _ => return,
        };
        self.news.push(news.into());
    }

    /// What's started here plays in the knob's own room, or in the first there
    /// is until it has one.
    fn go_home(&mut self) {
        self.go(None);
        if self.room.is_empty()
            && let Some(first) = self.rooms.first().cloned()
        {
            self.choose(&first);
            self.tell_rooms();
        }
    }

    /// The household's Spotify plays it, so nobody has to be signed in here.
    async fn play_list(&mut self, list: &Playable) -> Result<(), Trouble> {
        let lead = self.lead.clone().ok_or(Trouble::Address)?;
        let mut added = Err(Trouble::Refused);
        // Which one it is depends on where the account is from.
        for service in ["2311", "3079"] {
            // It looks up all that's on it before it answers.
            let long = Duration::from_secs(15);
            added = call(self.net, lead.at, &TRANSPORT, "AddURIToQueue", &queued(list, service), long).await;
            if added != Err(Trouble::Refused) {
                break;
            }
        }
        // What was there before goes only now that there's something instead.
        let before = field(&added?, "FirstTrackNumberEnqueued").parse::<u32>().unwrap_or(1).saturating_sub(1);
        if before > 0 {
            let all = format!("<UpdateID>0</UpdateID><StartingIndex>1</StartingIndex><NumberOfTracks>{before}</NumberOfTracks>");
            _ = self.ask(&TRANSPORT, "RemoveTrackRangeFromQueue", &all).await;
        }
        self.set_uri(&format!("x-rincon-queue:{}#0", lead.id)).await?;
        if list.first > 0 {
            self.go_to_song(list.first).await?;
        }
        if list.kind == Kind::Episode
            && let Some(at) = self.unfinished.starts(list)
        {
            // Not every speaker does that before it plays; `poll` looks again.
            self.go_to(at).await;
            self.resumes = Some((list.uri.clone(), at));
        }
        self.play().await;
        Ok(())
    }

    async fn ask(&self, service: &Service, action: &str, with: &str) -> Result<String, Trouble> {
        let at = self.lead.as_ref().ok_or(Trouble::Address)?.at;
        call(self.net, at, service, action, with, SOON).await
    }

    async fn go_to_song(&self, i: usize) -> Result<(), Trouble> {
        let place = format!("<Unit>TRACK_NR</Unit><Target>{}</Target>", i + 1);
        self.ask(&TRANSPORT, "Seek", &place).await.map(|_| ())
    }

    /// So many seconds into what's on.
    async fn go_to(&self, to: i32) {
        let place = format!("<Unit>REL_TIME</Unit><Target>{}:{:02}:{:02}</Target>", to / 3600, to / 60 % 60, to % 60);
        _ = self.ask(&TRANSPORT, "Seek", &place).await;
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
        Player::parse(&call(self.net, lead.at, &TRANSPORT, "GetTransportInfo", "", SOON).await.ok()?)
    }

    /// Whether something plays there that has an app here. A TV hasn't.
    async fn plays(&self, lead: &Member) -> bool {
        if !matches!(self.player_of(lead).await, Some(Player::Playing | Player::Changing)) {
            return false;
        }
        let Ok(position) = call(self.net, lead.at, &TRANSPORT, "GetPositionInfo", "", SOON).await else { return false };
        matches!(Now::parse(&position, lead.at, self.stations).source, Source::Station(_) | Source::Spotify | Source::Podcast | Source::Sound(_))
    }

    /// Who runs the group a room is in.
    fn lead_of(&self, room: &str) -> Option<&Member> {
        let room = self.members.iter().find(|m| m.id == room)?;
        self.members.iter().find(|m| m.id == room.lead).or(Some(room))
    }

    fn go(&mut self, away: Option<String>) {
        if self.away != away {
            self.follow(away);
            self.tell_rooms();
        }
    }

    /// It's about another room from here on, or about its own again.
    fn follow(&mut self, away: Option<String>) {
        self.away = away;
        self.lead = self.followed().cloned();
        self.lined_up = Default::default();
        (self.state, self.since, self.silent, self.next_poll) = (None, None, 0, 0);
    }

    fn followed(&self) -> Option<&Member> {
        self.lead_of(self.away.as_ref().unwrap_or(&self.room))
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
            Some(state) if state.is_on() => false,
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
            let known = self.memory.get(Key::Speaker).and_then(|ip| ip.parse::<Ipv4Addr>().ok());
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
        self.lead = self.followed().cloned();
        if let Some(lead) = &self.lead {
            self.memory.set(Key::Speaker, &format!("{}", lead.at.ip()));
        }
        true
    }

    /// Any speaker can describe them all.
    async fn ask_anyone(&self) -> Option<String> {
        let saved = self.memory.get(Key::Speaker).and_then(|ip| Some(SocketAddrV4::new(ip.parse().ok()?, PORT)));
        let known = self.lead.iter().chain(&self.members).map(|m| m.at).chain(saved);
        for at in known.take(3) {
            if let Ok(answer) = call(self.net, at, &TOPOLOGY, "GetZoneGroupState", "", SOON).await {
                return Some(answer);
            }
        }
        let hello = self.net.shout(EVERYONE, ANY_SPEAKER, Duration::from_secs(3)).await?;
        let hello = String::from_utf8(hello).ok()?;
        let line = hello.lines().find(|l| l.get(..9).is_some_and(|name| name.eq_ignore_ascii_case("location:")))?;
        let at = household::address(line[9..].trim())?;
        call(self.net, at, &TOPOLOGY, "GetZoneGroupState", "", SOON).await.ok()
    }

    fn choose(&mut self, m: &Member) {
        self.room = m.id.clone();
        self.memory.set(Key::Room, &m.id);
        self.follow(None);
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
            self.told_home = None;
        }
        let home = self.rooms.iter().position(|m| m.id == self.room).map(|i| i as u8);
        if self.told_home != home {
            self.told_home = home;
            self.news.push(Event::Home(home).into());
        }
    }

    /// Makes these rooms the ones that play together. What plays goes on
    /// playing: rooms join before others leave, so there's always one to carry
    /// it over.
    async fn group(&mut self, ids: &Vec<String>) {
        let wanted: Vec<Member> = self.rooms.iter().filter(|m| ids.contains(&m.id)).cloned().collect();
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
            _ = call(self.net, m.at, &TRANSPORT, "SetAVTransportURI", &with, SOON).await;
        }
        // The lead goes last. The others then pick a new one.
        let mut leaving: Vec<&Member> = now.iter().filter(|m| !stays(m)).collect();
        leaving.sort_by_key(|m| m.id == lead.id);
        for m in leaving {
            _ = call(self.net, m.at, &TRANSPORT, "BecomeCoordinatorOfStandaloneGroup", "", SOON).await;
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
            self.memory.set(Key::Room, &self.room);
        }
        // The interface already shows what was asked for. What came of it
        // follows even if it's what it was.
        self.told_rooms = None;
        self.regrouped = true;
        self.settle = Some(REGROUP_MS);
    }

    async fn start_fade(&mut self, now: u64) {
        let from = self.volume;
        if from == 0 {
            _ = self.ask(&TRANSPORT, "Stop", "").await;
            self.settle = Some(SETTLE_MS);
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
        if self.fade.is_some() {
            return true;
        }
        let (Some(player), Ok(position)) =
            (self.player().await, self.ask(&TRANSPORT, "GetPositionInfo", "").await)
        else {
            self.silent += 1;
            if self.silent >= 3 {
                self.heard(Some(State::Stopped), now);
                self.source = Source::Nothing;
                self.news.push(Event::State(State::Stopped).into());
            }
            if self.silent == 3 {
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
            self.news.push(Event::Volume(self.volume).into());
        }
        let at = self.lead.as_ref().map(|l| l.at).unwrap();
        let track = Now::parse(&position, at, self.stations);
        let state = match player {
            Player::Playing => State::Playing,
            Player::Changing => State::Loading,
            // A phone that has gone leaves a player that's paused, on nothing.
            _ if track.known => State::Paused,
            _ => State::Stopped,
        };
        self.follow_episode(&position, &track, state, now).await;
        if state == State::Stopped || track.source == Source::Nothing {
            self.source = Source::Nothing;
            self.heard(Some(State::Stopped), now);
            self.news.push(Event::State(State::Stopped).into());
            return false;
        }
        self.heard(Some(state), now);
        self.source = track.source;
        if self.picture.0 != track.art {
            self.wanted = Some(track.art.clone()).filter(|url| !url.is_empty());
            self.picture = (track.art, None);
        }
        let art = self.picture.1;
        self.news.push(News::Track { source: track.source, title: track.title, by: track.by, art, state });
        let time = |name| seconds(&field(&position, name)).and_then(|s| u32::try_from(s).ok());
        if matches!(track.source, Source::Spotify | Source::Podcast)
            && let (Some(at), Some(of)) = (time("RelTime"), time("TrackDuration"))
        {
            self.news.push(Event::Along { at, of }.into());
        }
        state.is_on()
    }

    /// Remembers how far they are in a podcast.
    async fn follow_episode(&mut self, position: &str, track: &Now, state: State, now: u64) {
        let on = episode(&field(position, "TrackURI"));
        if let Some(uri) = &on
            && let (Some(at), Some(of)) = (seconds(&field(position, "RelTime")), seconds(&field(position, "TrackDuration")))
        {
            if state == State::Playing
                && let Some((_, to)) = self.resumes.take_if(|(resumes, _)| resumes == uri)
                && at < to - 20
            {
                return self.go_to(to).await;
            }
            self.unfinished.hears(uri, (&track.title, &track.by), at, of, now);
        }
        if self.unfinished.keep(&self.memory, on.is_some() && state.is_on(), now) {
            self.news.push(News::Unfinished(self.unfinished.all().into()));
        }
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
        self.news.push(Event::Queue { at, of }.into());
        // Nobody asked, but someone could go to the next one any moment.
        if of > 0 {
            self.tell_songs(at).await;
        }
    }

    /// The songs around one. Their covers follow by themselves.
    async fn tell_songs(&mut self, around: usize) {
        let first = first_song(around);
        let which = format!(
            "<ObjectID>Q:0</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>dc:title,dc:creator,upnp:albumArtURI</Filter>\
             <StartingIndex>{first}</StartingIndex><RequestedCount>{MAX_SONGS}</RequestedCount><SortCriteria></SortCriteria>"
        );
        let (Ok(answer), Some(lead)) = (self.ask(&CONTENT, "Browse", &which).await, &self.lead) else { return };
        let of = field(&answer, "TotalMatches").parse().unwrap_or(0);
        let (songs, covers) = songs(&answer, lead.at).into_iter().map(|(title, about, cover)| (Line { title, about }, cover)).unzip();
        self.covers = Some(Leafed { first, around, covers });
        self.news.push(News::Songs { first, of, songs });
    }

    /// Plays the sound of a timer or an alarm over whatever plays, on every speaker by
    /// itself. In a group that matters: a speaker that isn't its lead can't be
    /// given anything else to play.
    async fn ring(&mut self, ours: Ipv4Addr) {
        self.hush().await;
        // It's for whoever is at the knob, wherever the music is.
        let home = self.lead_of(&self.room).map(|l| l.id.clone());
        let volume = self.volume.max(RING_VOLUME);
        let how = format!("\"priority\":\"HIGH\",\"volume\":{volume}");
        for m in self.rooms.clone().iter().filter(|m| Some(&m.lead) == home.as_ref()) {
            // Once more if it doesn't take it: this is an alarm.
            if !self.play_over(m, &how, ours, chime::PATH).await {
                self.play_over(m, &how, ours, chime::PATH).await;
            }
        }
        if self.clips.is_empty() {
            self.news.push(Event::Unheard.into());
        }
    }

    /// The speaker in the knob's own room, and no other.
    fn nearest(&self) -> Option<&Member> {
        self.rooms.iter().find(|m| m.id == self.room)
    }

    async fn ready(&mut self) {
        if let Some(home) = self.nearest() {
            self.net.prepare(&clips(home.at, &home.id)).await;
        }
    }

    /// As loud as the music.
    async fn say(&mut self, ours: Ipv4Addr) {
        if let Some(home) = self.nearest().cloned() {
            self.play_over(&home, "\"priority\":\"LOW\"", ours, assistant::ANSWER).await;
        }
    }

    /// Plays something of ours over what one speaker plays. Says whether it
    /// takes that.
    async fn play_over(&mut self, m: &Member, how: &str, ours: Ipv4Addr, path: &str) -> bool {
        let body = format!(
            "{{\"name\":\"Knob\",\"appId\":\"knob-os\",\"clipType\":\"CUSTOM\",{how},\"streamUrl\":\"http://{ours}{path}\"}}"
        );
        let url = clips(m.at, &m.id);
        let ask = Ask {
            method: "POST",
            headers: &[KEY, ("Content-Type", "application/json")],
            body: body.as_bytes(),
            anyone: true,
            ..Ask::get(&url)
        };
        let Some(answer) = self.net.fetch(&ask).await.ok().filter(Answer::ok) else { return false };
        let id = crate::json::text(answer.text(), "id").unwrap_or_default();
        self.clips.push(Clip { at: m.at, player: m.id.clone(), id, since: Instant::now() });
        true
    }

    async fn hush(&mut self) {
        for clip in core::mem::take(&mut self.clips).into_iter().filter(|c| c.since.elapsed() < CLIP) {
            let url = format!("{}/{}", clips(clip.at, &clip.player), clip.id);
            let ask = Ask { method: "DELETE", headers: &[KEY], anyone: true, ..Ask::get(&url) };
            _ = self.net.fetch(&ask).await;
        }
    }
}

/// How the Sonos app itself asks for something of Spotify's.
fn queued(list: &Playable, service: &str) -> String {
    let (kind, class) = match list.kind {
        Kind::Liked => ("100e206c", "container.playlistContainer"),
        Kind::Playlist => ("1006206c", "container.playlistContainer"),
        Kind::Album => ("1004206c", "container.album.musicAlbum"),
        Kind::Episode => ("00032020", "item.audioItem.musicTrack"),
    };
    let uri = list.uri.replace(':', "%3a");
    let id = format!("{kind}{uri}");
    // One by itself goes by its own name.
    let what = if list.kind == Kind::Episode { uri } else { format!("x-rincon-cpcontainer:{id}") };
    let about = format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">\
         <item id=\"{id}\" parentID=\"-1\" restricted=\"true\"><dc:title>{}</dc:title>\
         <upnp:class>object.{class}</upnp:class>\
         <desc id=\"cdudn\" nameSpace=\"urn:schemas-rinconnetworks-com:metadata-1-0/\">SA_RINCON{service}_X_#Svc{service}-0-Token</desc>\
         </item></DIDL-Lite>",
        escape(&list.title)
    );
    format!(
        "<EnqueuedURI>{what}</EnqueuedURI><EnqueuedURIMetaData>{}</EnqueuedURIMetaData>\
         <DesiredFirstTrackNumberEnqueued>0</DesiredFirstTrackNumberEnqueued><EnqueueAsNext>0</EnqueueAsNext>",
        escape(&about)
    )
}

/// `1:02:03`
fn seconds(text: &str) -> Option<i32> {
    text.split(':').try_fold(0, |sum, part| Some(sum * 60 + part.parse::<i32>().ok()?))
}

fn clips(at: SocketAddrV4, player: &str) -> String {
    format!("https://{}:1443/api/v1/players/{player}/audioClip", at.ip())
}
