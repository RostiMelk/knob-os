#![no_std]
//! Answers the shell's `Action`s the way a home would, on a fixed script.
//! Firmware puts the real Sonos, Spotify, voice and OTA code here instead.

use shell::assets::{LIKED_SONGS, STATIONS};
use shell::gfx::{Code, H, Image, W};
use shell::{
    Access, Account, Action, Ask, Clock, Cover, Event, Haptic, Listed, MAX_SONGS, Module, Network, Order, Own, Power, Progress, Seek, Shell,
    Sky, Source, State, THUMB, TILE, Weather, first_song,
};

/// What the home has in it. The odd ones are where layouts break.
#[derive(Clone, Copy, PartialEq)]
pub enum Data {
    Normal,
    /// The longest names and the most of everything.
    Crowded,
    /// No network, no speakers, nothing on.
    Empty,
    /// Just out of the box.
    New,
    /// Nobody has signed in to Spotify yet.
    Stranger,
}

/// "Knob 4F2A", "kobilamoduveta". A test in `house` checks it.
pub static CODE: Code = Code {
    side: 29,
    #[rustfmt::skip]
    rows: [
        0x1fcb167f, 0x1056d841, 0x17415f5d, 0x1741f95d, 0x17515b5d, 0x1045d941,
        0x1fd5557f, 0x000d9500, 0x07d7f67d, 0x0d4b1c26, 0x02e69fd7, 0x197dd424,
        0x0782b25e, 0x0db7772b, 0x04e7a257, 0x02514c9e, 0x1a9239c2, 0x0b6f619f,
        0x01c3bbc5, 0x1161d19d, 0x07f21e61, 0x05152500, 0x055ff67f, 0x0314bd41,
        0x1bf2db5d, 0x1b173d5d, 0x0fe4b95d, 0x0b519241, 0x034a537f,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
};

const ROOMS: [&str; 4] = ["Kitchen", "Living room", "Bathroom", "Office"];
const MANY_ROOMS: [&str; 6] =
    ["Living and dining room", "Children\u{2019}s bedroom", "Kitchen", "Upstairs bathroom", "Office", "Workshop in the garage"];

const LONG_SONG: (&str, &str, u32) = (
    "Symphony in D Minor, Fourth Movement: Finale",
    "The Northern Lights Philharmonic Orchestra and Choir",
    5999,
);

const fn listed(id: u32, title: &'static str, about: &'static str) -> (u32, Listed<'static>) {
    (id, Listed { title, about })
}

const LISTS: [(u32, Listed); 8] = [
    listed(1, "Liked Songs", "On your speakers\u{2019} account"),
    listed(2, "Discover Weekly", "Made for Ida"),
    listed(3, "Sunday Morning", "Playlist · Ida"),
    listed(4, "Kitchen Disco", "Playlist · Ida"),
    listed(5, "Long Drive North", "Playlist · Jonas"),
    listed(6, "Fjord", "Album · Jonas"),
    listed(7, "Focus", "Playlist · Jonas"),
    listed(8, "Rainy Days", "Playlist · Ida"),
];
const MANY_LISTS: [(u32, Listed); 4] = [
    listed(9, "Songs we sang in the car on the way to the cabin", "Playlist · Maximilian Alexander the Third"),
    listed(10, "\u{1f525}\u{1f525} \u{6771}\u{4eac}", "Playlist · Ida"),
    listed(11, "x", "Playlist · Ida"),
    listed(12, "Everything I have ever liked, in no order at all", "Playlist · Ida"),
];

/// In the order of `assets/covers`.
const SONGS: [(&str, &str, u32); 9] = [
    ("Eple", "Röyksopp", 218),
    ("Strangers", "Sigrid", 233),
    ("The Less I Know the Better", "Tame Impala", 217),
    ("Something About Us", "Daft Punk", 232),
    ("People Everywhere", "Khruangbin", 159),
    ("Take On Me", "a-ha", 228),
    ("Weird Fishes / Arpeggi", "Radiohead", 318),
    ("Misread", "Kings of Convenience", 188),
    ("Dancing On My Own", "Robyn", 288),
];

enum Outcome {
    Timer(u32),
    Station(usize),
    Confused,
}

struct Talk {
    needs: Option<Module>,
    heard: &'static str,
    reply: &'static str,
    outcome: Outcome,
}

const TALKS: [Talk; 3] = [
    Talk {
        needs: Some(Module::Timer),
        heard: "Set a timer for ten minutes",
        reply: "Ten minutes, starting now",
        outcome: Outcome::Timer(600),
    },
    Talk {
        needs: Some(Module::Radio),
        heard: "Play some jazz in the kitchen",
        reply: "NRK Jazz, in the kitchen",
        outcome: Outcome::Station(4),
    },
    Talk { needs: None, heard: "Ehm, what was it", reply: "Sorry, I missed that", outcome: Outcome::Confused },
];

const fn network(name: &'static str, bars: u8, access: Access) -> Network<'static> {
    Network { name, bars, access }
}

const NETWORKS: [Network; 5] = [
    network("Home", 3, Access::Here),
    network("Home upstairs", 3, Access::Locked),
    network("Cabin", 2, Access::Saved),
    network("Corner Café", 2, Access::Open),
    network("The neighbors\u{2019} guest network", 1, Access::Locked),
];

/// What happens to someone on their way to another network.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Found,
    Code,
    Phone,
    Joining,
    Joined,
}

/// Looking takes a while, and so do a phone and its owner.
const LOOKING: &[(u32, Step)] = &[(1800, Step::Found)];
const BY_PHONE: &[(u32, Step)] =
    &[(600, Step::Code), (5000, Step::Phone), (9000, Step::Joining), (11_500, Step::Joined)];
const KNOWN: &[(u32, Step)] = &[(2200, Step::Joined)];

/// The vector copy wants them aligned.
#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

const fn sky(px: &'static Aligned<[u8]>) -> Option<Image> {
    if px.0.is_empty() { None } else { Some(Image::new(W as u16, H as u16, &px.0)) }
}

#[cfg(feature = "pictures")]
static DAY: &Aligned<[u8]> = &Aligned(*include_bytes!("../baked/sky_day.565"));
#[cfg(feature = "pictures")]
static NIGHT: &Aligned<[u8]> = &Aligned(*include_bytes!("../baked/sky_night.565"));
#[cfg(not(feature = "pictures"))]
static DAY: &Aligned<[u8]> = &Aligned([]);
#[cfg(not(feature = "pictures"))]
static NIGHT: &Aligned<[u8]> = DAY;

#[cfg(feature = "pictures")]
static ART: (&Aligned<[u8]>, &Aligned<[u8]>) =
    (&Aligned(*include_bytes!("../baked/covers.565")), &Aligned(*include_bytes!("../baked/thumbs.565")));
#[cfg(not(feature = "pictures"))]
static ART: (&Aligned<[u8]>, &Aligned<[u8]>) = (DAY, DAY);

/// Of a song, or a list that goes by its cover.
fn cover(i: usize) -> Option<Cover> {
    let picture = |all: &'static Aligned<[u8]>, side: u16| {
        let each = side as usize * side as usize * 2;
        Some(Image::new(side, side, all.0.chunks_exact(each).nth(i % SONGS.len())?))
    };
    Some(Cover { small: picture(ART.1, THUMB as u16)?, large: picture(ART.0, TILE as u16) })
}

fn art(i: usize) -> Option<Image> {
    cover(i)?.large
}

const MILD: Weather = Weather {
    sky: Sky::Partly, night: false, degrees: 7, high: 9, low: 2, wind: 4, damp: 71,
    sun: Some((9 * 60 + 18, 15 * 60 + 21)), image: sky(DAY),
};
/// As cold and as wordy as it gets.
const HARSH: Weather = Weather {
    sky: Sky::SnowShowers, night: true, degrees: -24, high: -18, low: -27, wind: 14, damp: 100,
    sun: Some((9 * 60 + 18, 15 * 60 + 21)), image: sky(NIGHT),
};

const fn time(hour: u32, minute: u32, second: u32, weekday: u8, day: u8) -> Clock {
    Clock { since_midnight: ((hour * 60 + minute) * 60 + second) * 1000, weekday, day }
}

const WORD_MS: u32 = 260;
const LEAD_MS: u32 = 700;
const THINK_MS: u32 = 1100;

pub struct Home {
    data: Data,
    started: bool,
    loading_until: Option<u32>,
    song: usize,
    talk: usize,
    listening_since: Option<u32>,
    words: usize,
    thinking_since: Option<u32>,
    update_since: Option<u32>,
    /// Since when, what's to come, and which network it's about, if it has a
    /// name.
    setup: Option<(u32, &'static [(u32, Step)], Option<usize>)>,
    /// For the motor. Whoever has one takes it.
    pub haptic: Option<Haptic>,
}

impl Home {
    pub const fn new() -> Home {
        Home {
            data: Data::Normal,
            started: false,
            loading_until: None,
            song: 0,
            talk: 0,
            listening_since: None,
            words: 0,
            thinking_since: None,
            update_since: None,
            setup: None,
            haptic: None,
        }
    }

    pub fn use_data(&mut self, kind: u32) {
        self.data = match kind {
            1 => Data::Crowded,
            2 => Data::Empty,
            3 => Data::New,
            4 => Data::Stranger,
            _ => Data::Normal,
        };
    }

    /// Call before every `Shell::tick`. Says whether something is under way.
    pub fn tick(&mut self, shell: &mut Shell, now: u32) -> bool {
        if !self.started {
            self.started = true;
            match self.data {
                Data::Normal | Data::Stranger => {
                    shell.event(Event::Wifi { name: "Home", bars: 3 });
                    shell.event(Event::Power(Power::Battery(76)));
                    shell.event(Event::Rooms(&ROOMS, 1));
                    shell.event(Event::UpdateReady("0.2.0"));
                    shell.event(Event::Time(time(13, 9, 36, 1, 30)));
                    shell.event(Event::Weather(Some(MILD)));
                }
                Data::Crowded => {
                    shell.event(Event::Wifi { name: "The neighbors\u{2019} guest network", bars: 1 });
                    shell.event(Event::Power(Power::Battery(8)));
                    shell.event(Event::Rooms(&MANY_ROOMS, 0b111111));
                    shell.event(Event::UpdateReady("10.20.30-beta.4"));
                    shell.event(Event::Time(time(22, 47, 5, 2, 28)));
                    shell.event(Event::Weather(Some(HARSH)));
                }
                Data::Empty => {}
                Data::New => {
                    shell.event(Event::Setup(Progress::New));
                    self.setup = Some((now, LOOKING, None));
                }
            }
            shell.event(Event::SignIn(&CODE));
            match self.data {
                Data::Normal => self.share(shell, "Ida and Jonas", &LISTS),
                Data::Crowded => self.share(shell, "Ida and Maximilian Alexander the Third", &MANY_LISTS),
                Data::Stranger => shell.event(Event::Account(Account::Nobody)),
                _ => {}
            }
            shell.event(Event::Volume(if self.data == Data::Crowded { 100 } else { 24 }));
        }
        while let Some(a) = shell.services.take_action() {
            self.perform(a, shell, now);
        }
        if self.loading_until.is_some_and(|t| now >= t) {
            self.loading_until = None;
            if shell.services.playback.state == State::Loading {
                shell.event(Event::State(State::Playing));
            }
        }
        self.hear(shell, now);
        self.step(shell, now);
        if let Some(t) = self.update_since {
            let percent = ((now - t) / 60).min(100) as u8;
            shell.event(Event::Updating(percent));
        }
        self.listening_since.is_some() || self.thinking_since.is_some() || self.loading_until.is_some()
            || self.update_since.is_some() || self.setup.is_some()
    }

    fn step(&mut self, shell: &mut Shell, now: u32) {
        let Some((since, steps, network)) = self.setup else { return };
        let Some((&(at, step), rest)) = steps.split_first() else {
            self.setup = None;
            return;
        };
        if now - since < at {
            return;
        }
        self.setup = Some((since, rest, network));
        match step {
            Step::Found if self.data == Data::New => {
                let mut all = NETWORKS;
                all.iter_mut().filter(|n| n.access != Access::Open).for_each(|n| n.access = Access::Locked);
                shell.event(Event::Networks(&all));
            }
            Step::Found => shell.event(Event::Networks(&NETWORKS)),
            Step::Code => shell.event(Event::Welcome(Own { code: &CODE, name: "Knob 4F2A", key: "kobilamoduveta" })),
            Step::Phone => shell.event(Event::Setup(Progress::Phone)),
            Step::Joining => shell.event(Event::Setup(Progress::Joining)),
            Step::Joined => {
                let name = network.map_or("Hidden", |i| NETWORKS[i].name);
                shell.event(Event::Wifi { name, bars: 3 });
                shell.event(Event::Rooms(&ROOMS, 1));
            }
        }
    }

    pub fn signed_in(&self) -> bool {
        self.data != Data::Stranger
    }

    fn share(&self, shell: &mut Shell, who: &str, lists: &[(u32, Listed)]) {
        shell.event(Event::Account(Account::Someone));
        shell.event(Event::Playlists { who, lists });
        for (i, (id, _)) in lists.iter().enumerate() {
            let cover = if *id == LISTS[0].0 { Some(LIKED_SONGS) } else { art(i) };
            if let Some(cover) = cover {
                shell.event(Event::Cover(i as u8, cover));
            }
        }
    }

    /// Puts a song on, as if from the phone.
    pub fn play_song(&mut self, shell: &mut Shell) {
        if matches!(self.data, Data::Empty | Data::New) {
            return;
        }
        let (title, by, length) = if self.data == Data::Crowded { LONG_SONG } else { SONGS[self.song] };
        shell.event(Event::Track { source: Source::Spotify, title, by, art: art(self.song), length, state: State::Playing });
        shell.event(Event::Around([SONGS.len() - 1, 1].map(|by| art(self.song + by))));
        shell.event(Event::Queue { at: self.song, of: self.queued() });
    }

    fn queued(&self) -> usize {
        if self.data == Data::Crowded { 1472 } else { SONGS.len() }
    }

    fn perform(&mut self, a: Action, shell: &mut Shell, now: u32) {
        match a {
            Action::Speakers(order) => self.play(order, shell, now),
            Action::Network(seek) => self.setup = self.seek(seek, now),
            Action::Assistant(ask) => self.talk(ask, shell, now),
            Action::Haptic(h) => self.haptic = Some(h),
            Action::Update => self.update_since = Some(now),
            Action::Prefer(_) => {}
        }
    }

    fn play(&mut self, order: Order, shell: &mut Shell, now: u32) {
        match order {
            Order::PlayStation(_) => self.loading_until = Some(now + 600),
            Order::PlayList(_) => {
                self.loading_until = Some(now + 600);
                shell.event(Event::Queue { at: 0, of: self.queued() });
            }
            Order::PlaySong(i) => {
                self.song = i % SONGS.len();
                self.play_song(shell);
            }
            Order::Skip(by) => {
                self.song = (self.song as i32 + by).rem_euclid(SONGS.len() as i32) as usize;
                self.play_song(shell);
            }
            Order::Songs(around) => self.tell_songs(around, shell),
            Order::Room(i) => shell.event(Event::Rooms(&ROOMS, 1 << i)),
            Order::Ring(_) | Order::Hush | Order::Pause | Order::Resume | Order::Volume(_) | Order::Group(_) => {}
        }
    }

    fn tell_songs(&self, around: usize, shell: &mut Shell) {
        let first = first_song(around);
        let mut songs = [Listed { title: "", about: "" }; MAX_SONGS];
        let n = songs.len().min(self.queued() - first);
        for (i, song) in songs[..n].iter_mut().enumerate() {
            let (title, by, _) = if self.data == Data::Crowded { LONG_SONG } else { SONGS[(first + i) % SONGS.len()] };
            *song = Listed { title, about: by };
        }
        shell.event(Event::Songs { first, of: self.queued(), songs: &songs[..n] });
        // Some have none.
        for i in (first..first + n).filter(|i| i % 7 != 3) {
            if let Some(cover) = cover(i) {
                shell.event(Event::SongCover(i, cover));
            }
        }
    }

    fn seek(&self, seek: Seek, now: u32) -> Option<(u32, &'static [(u32, Step)], Option<usize>)> {
        match seek {
            Seek::Look => Some((now, LOOKING, None)),
            Seek::Leave => None,
            Seek::Join(which) => {
                let which = which.map(|i| i as usize);
                let locked = which.is_none_or(|i| match NETWORKS[i].access {
                    Access::Here | Access::Saved => self.data == Data::New,
                    access => access == Access::Locked,
                });
                Some((now, if locked { BY_PHONE } else { KNOWN }, which))
            }
        }
    }

    fn talk(&mut self, ask: Ask, shell: &Shell, now: u32) {
        match ask {
            Ask::Listen => {
                while TALKS[self.talk].needs.is_some_and(|m| !shell.services.modules.has(m)) {
                    self.talk = (self.talk + 1) % TALKS.len();
                }
                self.listening_since = Some(now);
                self.thinking_since = None;
                self.words = 0;
            }
            Ask::Answer => {
                if self.listening_since.take().is_some() && self.words > 0 {
                    self.thinking_since = Some(now);
                }
            }
            Ask::Forget => {
                self.listening_since = None;
                self.thinking_since = None;
            }
        }
    }

    fn hear(&mut self, shell: &mut Shell, now: u32) {
        let talk = &TALKS[self.talk];
        if let Some(t) = self.listening_since {
            let since = now - t;
            let total = talk.heard.split(' ').count();
            let words = (since.saturating_sub(LEAD_MS) / WORD_MS) as usize;
            if words != self.words && words <= total {
                self.words = words;
                let end = talk.heard.match_indices(' ').nth(words.max(1) - 1).map_or(talk.heard.len(), |(i, _)| i);
                shell.event(Event::Heard(&talk.heard[..end]));
            }
            // Syllables: a quick wave on a slower one.
            let speaking = since > LEAD_MS && words <= total;
            let wave = (gfx::trig::sin((since * 390) as u16) + 16384) >> 8;
            let slow = (gfx::trig::sin((since * 90) as u16) + 16384) >> 8;
            shell.event(Event::Level(if speaking { (60 + wave + slow / 2).min(255) as u8 } else { 12 }));
            if words > total + 2 {
                self.listening_since = None;
                self.thinking_since = Some(now);
                shell.event(Event::Listened);
            }
        }
        if self.thinking_since.is_some_and(|t| now - t > THINK_MS) {
            self.thinking_since = None;
            match talk.outcome {
                Outcome::Timer(seconds) => {
                    shell.event(Event::SetTimer(seconds));
                    shell.event(Event::Reply(talk.reply));
                }
                Outcome::Station(i) => {
                    let title = STATIONS[i].name;
                    shell.event(Event::Track { source: Source::Station(i), title, by: "", art: None, length: 0, state: State::Playing });
                    shell.event(Event::Reply(talk.reply));
                }
                Outcome::Confused => shell.event(Event::Failed(talk.reply)),
            }
            self.talk = (self.talk + 1) % TALKS.len();
        }
    }
}

impl Default for Home {
    fn default() -> Self {
        Home::new()
    }
}
