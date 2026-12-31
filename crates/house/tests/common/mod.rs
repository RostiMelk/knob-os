//! A household that isn't there. It keeps what a real one would, and writes
//! down what it was asked to do.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4};

use embassy_futures::block_on;
use embassy_time::Duration;
use house::link::News;
use house::net::{Answer, Ask, Net, Trouble};
use house::sonos::{Kind, LIKED, Playable, Sonos};
use house::{Key, Memory, xml};
use shell::Order;
use shell::assets::STATIONS;

pub struct Speaker {
    pub id: &'static str,
    pub room: &'static str,
    pub lead: &'static str,
    pub hidden: bool,
    pub off: bool,
    pub player: &'static str,
    pub uri: String,
    pub about: String,
    /// How many songs are in its queue, and which one is on.
    pub queue: (usize, usize),
    /// How far it is in what's on, and how long that is.
    pub at: (u32, u32),
    /// It only goes to a place in what's on while that plays.
    pub stiff: bool,
    pub volume: u8,
    pub takes_clips: bool,
    /// What its Spotify goes by.
    pub spotify: &'static str,
}

#[derive(Default)]
pub struct Household {
    pub speakers: RefCell<Vec<Speaker>>,
    /// `Kitchen Play`, `Kitchen SetGroupVolume 12` and so on.
    pub asked: RefCell<Vec<String>>,
    pub offline: RefCell<bool>,
}

pub fn speaker(id: &'static str, room: &'static str, lead: &'static str) -> Speaker {
    Speaker {
        id,
        room,
        lead,
        hidden: false,
        off: false,
        player: "STOPPED",
        uri: String::new(),
        about: "NOT_IMPLEMENTED".into(),
        queue: (0, 0),
        at: (40, 226),
        stiff: false,
        volume: 20,
        takes_clips: true,
        spotify: "Svc3079",
    }
}

impl Household {
    /// A kitchen that leads the bathroom and has a second half, and an office.
    pub fn usual() -> Household {
        let mut half = speaker("K2", "Kitchen", "K1");
        half.hidden = true;
        let all = vec![speaker("K1", "Kitchen", "K1"), half, speaker("B1", "Bathroom", "K1"), speaker("O1", "Office", "O1")];
        Household { speakers: RefCell::new(all), ..Default::default() }
    }

    fn state(&self) -> String {
        let all = self.speakers.borrow();
        let mut groups: BTreeMap<&str, String> = BTreeMap::new();
        for (i, s) in all.iter().enumerate().filter(|(_, s)| !s.off) {
            *groups.entry(s.lead).or_default() += &format!(
                "<ZoneGroupMember UUID=\"{}\" Location=\"http://10.0.0.{}:1400/xml/device_description.xml\" \
                 ZoneName=\"{}\"{}><Satellite UUID=\"S\" Location=\"http://10.0.0.99:1400/\" Invisible=\"1\"/></ZoneGroupMember>",
                s.id,
                i + 1,
                xml::escape(s.room),
                if s.hidden { " Invisible=\"1\"" } else { "" }
            );
        }
        let groups: String = groups
            .iter()
            .map(|(lead, members)| format!("<ZoneGroup Coordinator=\"{lead}\" ID=\"{lead}:1\">{members}</ZoneGroup>"))
            .collect();
        let gone = "<VanishedDevices><Device UUID=\"X\" ZoneName=\"Gone\"/></VanishedDevices>";
        let state = format!("<ZoneGroupState><ZoneGroups>{groups}</ZoneGroups>{gone}</ZoneGroupState>");
        format!("<ZoneGroupState>{}</ZoneGroupState>", xml::escape(&state))
    }

    /// `None` is a refusal.
    fn act(&self, i: usize, action: &str, body: &str) -> Option<String> {
        let get = |tag| xml::text(body, tag).map(xml::unescape).unwrap_or_default();
        let mut all = self.speakers.borrow_mut();
        let room = all[i].room;
        let note = |more: &str| {
            let text = format!("{room} {action} {more}");
            self.asked.borrow_mut().push(text.trim_end().into());
        };
        let leads = all[i].lead == all[i].id;
        match action {
            "GetZoneGroupState" => {
                drop(all);
                return Some(self.state());
            }
            "GetTransportInfo" => {
                return Some(format!("<CurrentTransportState>{}</CurrentTransportState>", all[i].player));
            }
            "GetPositionInfo" => {
                let (uri, about) = (xml::escape(&all[i].uri), xml::escape(&all[i].about));
                let time = |s: u32| format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
                let (at, of) = (time(all[i].at.0), time(all[i].at.1));
                return Some(format!("<Track>{}</Track><TrackDuration>{of}</TrackDuration><RelTime>{at}</RelTime><TrackMetaData>{about}</TrackMetaData><TrackURI>{uri}</TrackURI>", all[i].queue.1));
            }
            "GetMediaInfo" => {
                let (all, at) = all[i].queue;
                let uri = if at > 0 { "x-rincon-queue:K1#0" } else { "x-sonos-vli:K1:2,spotify:abc" };
                return Some(format!("<NrTracks>{}</NrTracks><CurrentURI>{uri}</CurrentURI>", all.max(1)));
            }
            "Browse" => {
                let (first, all) = (get("StartingIndex").parse::<usize>().unwrap(), all[i].queue.0);
                let songs: Vec<_> = (first..all.min(first + get("RequestedCount").parse::<usize>().unwrap()))
                    .map(|n| format!("<item id=\"Q:0/{n}\"><dc:title>Song &amp; {n}</dc:title><dc:creator>Band {n}</dc:creator></item>"))
                    .collect();
                let list = xml::escape(&format!("<DIDL-Lite>{}</DIDL-Lite>", songs.join("")));
                return Some(format!("<Result>{list}</Result><NumberReturned>{}</NumberReturned><TotalMatches>{all}</TotalMatches>", songs.len()));
            }
            "Seek" => {
                note(&get("Target"));
                if get("Unit") == "TRACK_NR" {
                    all[i].queue.1 = get("Target").parse().unwrap();
                } else if all[i].stiff && all[i].player != "PLAYING" {
                    return None;
                } else {
                    all[i].at.0 = get("Target").split(':').fold(0, |sum, part| sum * 60 + part.parse::<u32>().unwrap());
                }
                return Some(String::new());
            }
            "GetGroupVolume" => return Some(format!("<CurrentVolume>{}</CurrentVolume>", all[i].volume)),
            "BecomeCoordinatorOfStandaloneGroup" => {
                note("");
                let me = all[i].id;
                if leads && let Some(next) = all.iter().position(|s| s.lead == me && s.id != me && !s.hidden) {
                    let (id, uri, player) = (all[next].id, all[i].uri.clone(), all[i].player);
                    all.iter_mut().filter(|s| s.lead == me && s.id != me && !s.hidden).for_each(|s| s.lead = id);
                    (all[next].uri, all[next].player) = (uri, player);
                    all[i].player = "STOPPED";
                }
                all[i].lead = me;
                return Some(String::new());
            }
            "SetAVTransportURI" => {
                let uri = get("CurrentURI");
                note(&uri);
                if let Some(lead) = uri.strip_prefix("x-rincon:") {
                    let lead = all.iter().find(|s| s.id == lead)?.id;
                    all[i].lead = lead;
                } else {
                    all[i].player = "STOPPED";
                }
                all[i].uri = uri;
                return Some(String::new());
            }
            "AddURIToQueue" => {
                note(&get("EnqueuedURI"));
                let about = xml::unescape(xml::text(body, "EnqueuedURIMetaData").unwrap());
                return about.contains(all[i].spotify).then(|| "<FirstTrackNumberEnqueued>5</FirstTrackNumberEnqueued>".into());
            }
            "RemoveTrackRangeFromQueue" => {
                note(&get("NumberOfTracks"));
                return Some(String::new());
            }
            "SetGroupVolume" => {
                note(&get("DesiredVolume"));
                all[i].volume = get("DesiredVolume").parse().unwrap();
                return leads.then(String::new);
            }
            "Play" => all[i].player = "PLAYING",
            "Pause" => all[i].player = "PAUSED_PLAYBACK",
            "Stop" => all[i].player = "STOPPED",
            _ => {}
        }
        note("");
        leads.then(String::new)
    }
}

impl Net for Household {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let (scheme, host, port, path) = house::net::split(ask.url).unwrap();
        let i = host.rsplit('.').next().unwrap().parse::<usize>().unwrap() - 1;
        if self.speakers.borrow()[i].off {
            return Err(Trouble::Unreachable);
        }
        let body = std::str::from_utf8(ask.body).unwrap();
        let said = |status, text: String| Ok(Answer { status, body: text.into_bytes() });
        if scheme == "https" {
            let s = &self.speakers.borrow()[i];
            assert!(port == 1443 && path.starts_with(&format!("/api/v1/players/{}/audioClip", s.id)));
            if !s.takes_clips {
                return said(400, "{}".into());
            }
            let what = if ask.method == "POST" { "clip" } else { "hush" };
            self.asked.borrow_mut().push(format!("{} {what}", s.room));
            return said(200, format!("{{\"_objectType\":\"audioClip\",\"id\":\"clip-{i}\"}}"));
        }
        let kind = ask.headers.iter().find(|h| h.0 == "SOAPAction").unwrap().1;
        let action = kind.trim_matches('"').split('#').nth(1).unwrap();
        match self.act(i, action, body) {
            Some(text) => said(200, text),
            None => said(500, "<errorCode>800</errorCode>".into()),
        }
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        let i = self.speakers.borrow().iter().position(|s| !s.off)? + 1;
        Some(format!("HTTP/1.1 200 OK\r\nLocation: http://10.0.0.{i}:1400/xml/device_description.xml\r\n\r\n").into())
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        (!*self.offline.borrow()).then_some(Ipv4Addr::new(10, 0, 0, 200))
    }
}

#[derive(Default)]
pub struct Notes(pub RefCell<BTreeMap<Key, String>>);

impl Memory for Notes {
    fn get(&self, key: Key) -> Option<String> {
        self.0.borrow().get(&key).cloned()
    }

    fn set(&self, key: Key, value: &str) {
        self.0.borrow_mut().insert(key, value.into());
    }
}

pub const PLAYLIST: u32 = 1;
pub const ALBUM: u32 = 2;
pub const LIKED_SONGS: u32 = 3;
pub const EPISODE: u32 = 4;
pub const FROM_THE_THIRD: u32 = 5;

fn playlist(id: u32) -> Option<Playable> {
    let (kind, uri) = match id {
        PLAYLIST => (Kind::Playlist, "spotify:playlist:abc"),
        ALBUM | FROM_THE_THIRD => (Kind::Album, "spotify:album:x"),
        LIKED_SONGS => (Kind::Liked, LIKED),
        EPISODE => (Kind::Episode, "spotify:episode:x"),
        _ => return None,
    };
    Some(Playable { kind, uri: uri.into(), title: "Songs & such".into(), by: String::new(), first: if id == FROM_THE_THIRD { 2 } else { 0 } })
}

/// The knob, in time that only passes when told to.
pub struct Try<'a> {
    pub home: &'a Household,
    pub sonos: Sonos<'a, Household, &'a Notes>,
    pub now: u64,
}

impl<'a> Try<'a> {
    pub fn new(home: &'a Household, notes: &'a Notes) -> Try<'a> {
        let sonos = Sonos::new(home, notes, &playlist, STATIONS);
        Try { home, sonos, now: 0 }
    }

    pub fn perform(&mut self, order: Order) {
        block_on(self.sonos.perform(order, self.now));
    }

    /// Lets time pass, and gives back the news from it.
    pub fn wait(&mut self, ms: u64) -> Vec<News> {
        let until = self.now + ms;
        let mut news = self.sonos.news();
        while self.sonos.due() <= until {
            self.now = self.now.max(self.sonos.due());
            block_on(self.sonos.tick(self.now));
            news.extend(self.sonos.news());
        }
        self.now = until;
        news
    }

    /// What the speakers were asked to do since last time.
    pub fn asked(&self) -> Vec<String> {
        self.home.asked.take()
    }
}
