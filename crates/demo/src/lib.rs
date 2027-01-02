#![no_std]
//! Answers the shell's `Action`s the way a home would, on a fixed script.
//! Firmware puts the real Sonos, Spotify, voice and OTA code here instead.

use shell::assets::liked_songs;
use shell::knob::Host;
use shell::gfx::{self, Code, H, Image, W, pixels, rgb};
use shell::alarms::{self, Alarm, Days};
use shell::{
    Codes,
    Access, Account, Action, Ask, Clock, Coffee, Colleague, Cover, Departure, Dim, Episode, Event, HOURS, Hour, Lamp, Lamps, Listed, MAX_COLLEAGUES, MAX_LAMPS, MAX_NEXT, MAX_SONGS, Module, Modules, Network, Office, Order, Own, Photo, Playlist, Power, Preferences, Progress, Seek, Setback, Shell,
    Show, Sky, Source, State, THUMB, TILE, Tally, Token, Unfinished, Weather, first_song,
};

/// What the home has in it. The odd ones are where layouts break.
#[derive(Clone, Copy, PartialEq, Debug)]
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
    /// No cover gets here, and only a few songs.
    Slow,
    /// It has updated itself since someone was last there.
    Updated,
    /// It has just been switched on.
    Starting,
}

impl Data {
    pub const ALL: [Data; 8] = [Data::Normal, Data::Crowded, Data::Empty, Data::New, Data::Stranger, Data::Slow, Data::Updated, Data::Starting];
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

const LONG_SONG: (&str, &str) = (
    "Symphony in D Minor, Fourth Movement: Finale",
    "The Northern Lights Philharmonic Orchestra and Choir",
);

const PEOPLE: [&str; 2] = ["Ida", "Jonas"];
const IDA: u8 = 1;
const JONAS: u8 = 2;

const fn listed(id: u32, title: &'static str, about: &'static str, whose: u8) -> Playlist<'static> {
    Playlist { id, title, about, whose }
}

const LISTS: [Playlist; 8] = [
    listed(1, "Liked Songs", "On your speakers\u{2019} account", 0),
    listed(2, "Discover Weekly", "Made for Ida", IDA),
    listed(3, "Sunday Morning", "Playlist", IDA | JONAS),
    listed(4, "Kitchen Disco", "Playlist by Ida", IDA),
    listed(5, "Long Drive North", "Playlist by Jonas", JONAS),
    listed(6, "Fjord", "Album by Jonas", JONAS),
    listed(7, "Focus", "Playlist by Jonas", JONAS),
    listed(8, "Rainy Days", "Playlist by Ida", IDA),
];
const MANY_LISTS: [Playlist; 4] = [
    listed(9, "Songs we sang in the car on the way to the cabin", "Playlist by Maximilian Alexander the Third", JONAS),
    listed(10, "\u{1f525}\u{1f525} \u{6771}\u{4eac}", "Playlist by Ida", IDA),
    listed(11, "x", "Playlist by Ida", IDA),
    listed(12, "Everything I have ever liked, in no order at all", "Playlist by Ida", IDA),
];

/// In the order of `assets/covers`.
const SONGS: [(&str, &str); 9] = [
    ("Eple", "Röyksopp"),
    ("Strangers", "Sigrid"),
    ("The Less I Know the Better", "Tame Impala"),
    ("Something About Us", "Daft Punk"),
    ("People Everywhere", "Khruangbin"),
    ("Take On Me", "a-ha"),
    ("Weird Fishes / Arpeggi", "Radiohead"),
    ("Misread", "Kings of Convenience"),
    ("Dancing On My Own", "Robyn"),
];

enum Outcome {
    Timer(u32),
    Station(usize),
    Answer,
    Confused,
}

struct Talk {
    needs: Option<Module>,
    heard: &'static str,
    reply: &'static str,
    outcome: Outcome,
}

const TALKS: [Talk; 4] = [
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
    Talk {
        needs: None,
        heard: "Will it rain later today",
        reply: "Yes, from around six this evening until midnight. It stays above freezing, so it won\u{2019}t turn into snow before the morning.",
        outcome: Outcome::Answer,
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

static COVERS: &[u16] = pixels!("../baked/covers.565");
static THUMBS: &[u16] = pixels!("../baked/thumbs.565");
static SHOW_COVERS: &[u16] = pixels!("../baked/shows.565");
/// From `assets/photos`.
static PHOTO: gfx::Photo = gfx::Photo {
    full: Image::new(W as u16, H as u16, pixels!("../baked/photo.565")),
    half: Image::new(W as u16 / 2, H as u16 / 2, pixels!("../baked/small_photo.565")),
    front: Some(gfx::photo::Front::new(include_bytes!("../baked/photo.front"))),
};
static FACE: &[u16] = pixels!("../baked/face.565");
static SMALL_FACE: &[u16] = pixels!("../baked/small_face.565");
/// Ida's.
static FACES: Cover = Cover { small: Image::new(THUMB as u16, THUMB as u16, SMALL_FACE), large: Some(Image::new(TILE as u16, TILE as u16, FACE)) };

/// Of a song, or a list that goes by its cover.
fn cover(i: usize) -> Option<Cover> {
    let picture = |all: &'static [u16], side: u16| {
        let each = side as usize * side as usize;
        Some(Image::new(side, side, all.chunks_exact(each).nth(i % SONGS.len())?))
    };
    Some(Cover { small: picture(THUMBS, THUMB as u16)?, large: picture(COVERS, TILE as u16) })
}

fn art(i: usize) -> Option<Image> {
    cover(i)?.large
}

/// Rain from six to nine.
const GETS_WET: [Hour; HOURS] = hours(&[
    (7, Sky::Partly, 0), (8, Sky::Partly, 0), (8, Sky::Fair, 0), (7, Sky::Cloudy, 0), (6, Sky::Cloudy, 0), (6, Sky::Drizzle, 5), (5, Sky::Rain, 24), (5, Sky::Rain, 12),
    (4, Sky::Partly, 0), (4, Sky::Fair, 0), (3, Sky::Clear, 0), (3, Sky::Clear, 0), (2, Sky::Clear, 0), (2, Sky::Clear, 0), (2, Sky::Clear, 0), (2, Sky::Fair, 0),
    (2, Sky::Fair, 0), (2, Sky::Partly, 0), (3, Sky::Partly, 0), (3, Sky::Clear, 0), (4, Sky::Clear, 0), (6, Sky::Clear, 0), (8, Sky::Clear, 0), (9, Sky::Clear, 0),
]);
const SNOWED_IN: [Hour; HOURS] = hours(&[
    (-24, Sky::SnowShowers, 14), (-24, Sky::Snow, 30), (-25, Sky::Snow, 41), (-25, Sky::Snow, 22), (-26, Sky::SnowShowers, 9), (-26, Sky::Cloudy, 0), (-27, Sky::Partly, 0), (-27, Sky::Clear, 0),
    (-27, Sky::Clear, 0), (-27, Sky::Clear, 0), (-26, Sky::Clear, 0), (-25, Sky::Fair, 0), (-23, Sky::Fair, 0), (-21, Sky::Partly, 0), (-19, Sky::Partly, 0), (-18, Sky::Cloudy, 0),
    (-18, Sky::Cloudy, 0), (-19, Sky::Snow, 8), (-20, Sky::Snow, 20), (-21, Sky::Snow, 20), (-22, Sky::Snow, 12), (-22, Sky::Cloudy, 0), (-23, Sky::Cloudy, 0), (-23, Sky::Clear, 0),
]);

const fn hours(all: &[(i8, Sky, u8); HOURS]) -> [Hour; HOURS] {
    let mut hours = [Hour { sky: Sky::Clear, degrees: 0, rain: 0 }; HOURS];
    let mut i = 0;
    while i < HOURS {
        let (degrees, sky, rain) = all[i];
        hours[i] = Hour { sky, degrees, rain };
        i += 1;
    }
    hours
}

const MILD: Weather = Weather {
    sky: Sky::Partly, night: false, degrees: 7, high: 9, low: 2, wind: 4, damp: 71, rain: 23,
    sun: Some((9 * 60 + 18, 15 * 60 + 21)), hours: GETS_WET, starts: 13,
};
/// As cold and as wordy as it gets.
const HARSH: Weather = Weather {
    sky: Sky::SnowShowers, night: true, degrees: -24, high: -18, low: -27, wind: 14, damp: 100, rain: 184,
    sun: Some((9 * 60 + 18, 15 * 60 + 21)), hours: SNOWED_IN, starts: 22,
};

/// Line, where to, its color, and in how many minutes the next ones leave.
type Line = (&'static str, &'static str, u32, [u32; MAX_NEXT]);

const AT_HOME: [Line; 4] =
    [("11", "Kjels\u{e5}s", 0x0b91ef, [4, 14, 24]), ("11", "Majorstuen", 0x0b91ef, [1, 11, 21]), ("17", "Rikshospitalet", 0x0b91ef, [7, 17, 27]), ("17", "Ljabru", 0x0b91ef, [9, 19, 29])];
const DOWNTOWN: [Line; 7] = [
    ("1", "Frognerseteren", 0x00b2f0, [6, 21, 36]),
    ("2", "\u{d8}ster\u{e5}s", 0xec700c, [0, 15, 30]),
    ("3", "Kols\u{e5}s", 0xec700c, [9, 24, 39]),
    ("31", "Snar\u{f8}ya", 0xe60000, [3, 13, 23]),
    ("81", "Fornebu", 0xe60000, [12, 32, 52]),
    ("RE10", "Drammen", 0x003a70, [18, 78, 138]),
    ("FB5A", "Oslo lufthavn via Bryn og Helsfyr", 0x7a1fa2, [64, 124, 184]),
];

const fn lamp(name: &'static str, on: bool, level: Option<u8>, color: u32) -> Lamp<'static> {
    Lamp { name, on, level, color, there: true, all: false, inside: false }
}

/// Rooms, with what's inside right after them.
const LAMPS: [Lamp; 12] = [
    lamp("Bedroom", false, Some(20), 0xefd275),
    lamp("Hall", true, Some(60), 0xf1e0b5),
    lamp("Kitchen", true, Some(80), 0xf1e0b5),
    inside(lamp("Ceiling", true, Some(80), 0xf1e0b5)),
    inside(lamp("Coffee maker", false, None, 0xf1e0b5)),
    inside(Lamp { there: false, ..lamp("Window", false, Some(60), 0xf1e0b5) }),
    lamp("Living room", true, Some(45), 0xefd275),
    inside(lamp("Couch", true, Some(45), 0xefd275)),
    inside(lamp("Floor lamp", true, Some(45), 0xefd275)),
    inside(lamp("Shelf", true, Some(45), 0xd9337c)),
    lamp("Office", false, Some(100), 0xf5faf6),
    Lamp { all: true, ..lamp("All lights", true, Some(65), 0xf1e0b5) },
];

const fn inside(lamp: Lamp<'static>) -> Lamp<'static> {
    Lamp { inside: true, ..lamp }
}

const LONG_LAMPS: [Lamp; MAX_LAMPS] = [lamp("Reading lamp by the window upstairs", true, Some(100), 0xffffff); MAX_LAMPS];

/// Pots, cups, and on how many days in a row they made some.
const COLLEAGUES: [(&str, Tally); 9] = [
    ("Amal", tally(9, 31, 0)),
    ("Bj\u{f8}rn", tally(0, 14, 0)),
    ("Camille", tally(21, 40, 6)),
    ("Dev", tally(5, 20, 0)),
    ("Ida", tally(14, 41, 3)),
    ("Jonas", tally(0, 0, 0)),
    ("Magnhild", tally(2, 11, 0)),
    ("Priya", tally(11, 43, 1)),
    ("Zo\u{eb}", tally(6, 27, 0)),
];
const LONG_NAMES: [&str; 3] = ["Maximilian Alexander von und zu Hohenstaufen", "Wilhelmina Montgomery-Featherstonehaugh", "X"];

const fn tally(pots: u16, cups: u16, streak: u16) -> Tally {
    Tally { pots, cups, balance: pots as i16 * 4 - cups as i16, streak, at_risk: streak > 4 }
}

fn leaving(shell: &mut Shell, stop: u8) {
    let Some(now) = shell.services.time() else { return };
    // The same ones whenever it asks, so that they get here.
    let now = now - (now + 60_000) % (5 * 60_000);
    let lines: &[Line] = if stop == 0 { &AT_HOME } else { &DOWNTOWN };
    let mut all = [Departure { line: "", to: "", color: 0, ink: 0xffff, at: [None; MAX_NEXT] }; DOWNTOWN.len()];
    for (leaves, (line, to, color, next)) in all.iter_mut().zip(lines) {
        let at = next.map(|minutes| Some((now + minutes * 60_000 + 25_000) % (24 * 3_600_000)));
        *leaves = Departure { line, to, color: gfx::rgb(*color), at, ..*leaves };
    }
    shell.event(Event::Leaving(stop, Some(&all[..lines.len()])));
}

const fn alarm(hour: u16, minute: u16, days: Days, on: bool) -> Option<Alarm> {
    Some(Alarm { minute: hour * 60 + minute, days, on })
}

const ALARMS: alarms::Set = [alarm(7, 0, Days::WEEKDAYS, true), alarm(9, 30, Days::WEEKENDS, false), None, None];
const MANY_ALARMS: alarms::Set =
    [alarm(5, 55, Days::WEEKDAYS, true), alarm(6, 40, Days::WEEKDAYS, true), alarm(10, 0, Days::WEEKENDS, true), alarm(22, 50, Days::DAILY, true)];

const fn time(hour: u32, minute: u32, second: u32, weekday: u8, day: u8) -> Clock {
    Clock { since_midnight: ((hour * 60 + minute) * 60 + second) * 1000, weekday, day, date: TODAY }
}

/// What comes in first, and when.
const STARTING: [(u32, Event); 5] = [
    (200, Event::Preferences(Preferences::DEFAULT)),
    (1900, Event::Wifi { name: "Home", bars: 3 }),
    (2600, Event::Time(time(13, 9, 36, 1, 30))),
    (3300, Event::Home(Some(0))),
    (3300, Event::State(State::Stopped)),
];

/// Some Wednesday.
const TODAY: u32 = 20_452;

/// In the order of `assets/shows`.
const SHOWS: [Show; 5] = [
    show(100, "99% Invisible", "The Quiet Storm", 0, 38),
    show(200, "Radiolab", "The Ceremony", 1, 54),
    show(300, "Planet Money", "How the price of eggs gets made", 2, 27),
    show(400, "Darknet Diaries", "The Pizza Problem", 8, 71),
    show(500, "Heavyweight", "Another Buzz", 43, 46),
];
const LONG_SHOWS: [Show; 2] = [
    show(600, "Everything you never wanted to know about concrete, weekly", "Episode 1204: A very long conversation about curing times, part two of nine", 0, 214),
    show(700, "x", "?", 900, 0),
];

const fn show(id: u32, title: &'static str, latest: &'static str, ago: u32, minutes: u16) -> Show<'static> {
    Show { id, title, latest: Episode { id: id + 1, title: latest, date: TODAY - ago, minutes } }
}

const OLDER: [&str; 7] =
    ["What the birds knew", "Lost and found, and lost again", "The man who counted everything", "A door in the forest", "Small talk", "Seven minutes late", "How it started"];

fn episodes(shell: &mut Shell, id: u32) {
    let Some(show) = SHOWS.iter().chain(&LONG_SHOWS).find(|s| s.id == id) else { return };
    let mut all = [show.latest; OLDER.len() + 1];
    for (i, e) in all.iter_mut().enumerate().skip(1) {
        let i = i as u32;
        *e = Episode { id: id + 1 + i, title: OLDER[(i as usize - 1 + id as usize / 100) % OLDER.len()], date: e.date - i * 7, minutes: 31 + (i * 17 % 29) as u16 };
    }
    shell.event(Event::Episodes(id, Some(&all)));
}

const WORD_MS: u32 = 260;
const LEAD_MS: u32 = 700;
const THINK_MS: u32 = 1100;
const SAY_MS: u32 = 40;

pub struct Home {
    data: Data,
    slow: bool,
    started: bool,
    /// How much of `STARTING` has come in, if it has just been switched on.
    booting: Option<usize>,
    loading_until: Option<u32>,
    /// Its place in the queue.
    song: usize,
    talk: usize,
    listening_since: Option<u32>,
    words: usize,
    thinking_since: Option<u32>,
    update_since: Option<u32>,
    looks_until: Option<u32>,
    /// Since when, what's to come, and which network it's about, if it has a
    /// name.
    setup: Option<(u32, &'static [(u32, Step)], Option<usize>)>,
    lamps: [Lamp<'static>; LAMPS.len()],
    office: Option<u8>,
    drank: [(&'static str, Tally); COLLEAGUES.len()],
    /// As it was before the last one.
    before: [(&'static str, Tally); COLLEAGUES.len()],
}

impl Home {
    pub const fn new() -> Home {
        Home {
            data: Data::Normal,
            slow: false,
            started: false,
            booting: None,
            loading_until: None,
            song: 0,
            talk: 0,
            listening_since: None,
            words: 0,
            thinking_since: None,
            update_since: None,
            looks_until: None,
            setup: None,
            lamps: LAMPS,
            office: Some(0),
            drank: COLLEAGUES,
            before: COLLEAGUES,
        }
    }

    /// Call before the first frame. Starts in the first app if it isn't told which.
    pub fn start(&mut self, shell: &mut Shell, data: Data, apps: Modules, calm: bool, app: Option<Module>) {
        self.slow = data == Data::Slow;
        if data == Data::Updated {
            shell.event(Event::Alone { updated: true });
        }
        if data == Data::Starting {
            shell.boot();
            self.booting = Some(0);
        }
        let data = if self.slow || matches!(data, Data::Updated | Data::Starting) { Data::Normal } else { data };
        self.data = data;
        shell.services.preferences.calm = calm;
        shell.services.preferences.alarms = match data {
            Data::Normal => ALARMS,
            Data::Crowded => MANY_ALARMS,
            _ => [None; 4],
        };
        shell.set_modules(apps);
        self.open(shell, app.unwrap_or(apps.first()));
    }

    /// Jumps straight to an app, with something for it to show.
    pub fn open(&mut self, shell: &mut Shell, app: Module) {
        // The simulator does it for its chip, which has no room for them.
        if app == Module::Coffee && !cfg!(target_arch = "xtensa") {
            shell::assets::paint_cups().for_each(drop);
        }
        if app == Module::Spotify && self.data != Data::Stranger {
            self.play_song(shell);
        }
        shell.open(app);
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
                shell.event(Event::Home(Some(0)));
            }
        }
    }

    fn share(&self, shell: &mut Shell, people: &[&str], lists: &[Playlist]) {
        shell.event(Event::Account(Account::Someone));
        shell.event(Event::Playlists { people, lists });
        shell.event(Event::Face(0, FACES));
        for (i, list) in lists.iter().enumerate() {
            let cover = if list.id == LISTS[0].id { Some(liked_songs()) } else { art(i) };
            if let Some(cover) = cover.filter(|_| !self.slow) {
                shell.event(Event::Cover(i as u8, cover));
            }
        }
    }

    /// Puts a song on, as if from the phone.
    fn play_song(&mut self, shell: &mut Shell) {
        if matches!(self.data, Data::Empty | Data::New) {
            return;
        }
        let (title, by) = self.named(self.song);
        shell.event(Event::Track { source: Source::Spotify, title, by, art: art(self.song).filter(|_| !self.slow), state: State::Playing });
        shell.event(Event::Along { at: 94, of: 252 });
        shell.event(Event::Queue { at: self.song, of: self.queued() });
        self.tell_songs(self.song, shell);
    }

    fn named(&self, song: usize) -> (&'static str, &'static str) {
        if self.data == Data::Crowded { LONG_SONG } else { SONGS[song % SONGS.len()] }
    }

    fn queued(&self) -> usize {
        if self.data == Data::Crowded { 1472 } else { SONGS.len() }
    }

    fn shine(&self, shell: &mut Shell) {
        match self.data {
            Data::Normal => shell.event(Event::Lamps(Lamps::All(&self.lamps))),
            Data::Crowded => shell.event(Event::Lamps(Lamps::All(&LONG_LAMPS))),
            Data::Stranger => shell.event(Event::Lamps(Lamps::Locked)),
            Data::Empty | Data::New | Data::Slow | Data::Updated | Data::Starting => {}
        }
    }

    fn switch(&mut self, which: usize, dim: Dim, shell: &mut Shell) {
        let Some(Lamp { all, inside, .. }) = LAMPS.get(which) else {
            return;
        };
        let within = if *inside { 0 } else { LAMPS[which + 1..].iter().take_while(|l| l.inside).count() };
        for (_, lamp) in self.lamps.iter_mut().enumerate().filter(|(i, _)| *all || (which..=which + within).contains(i)) {
            lamp.on = dim != Dim::To(0);
            if let Dim::To(to @ 1..) = dim {
                lamp.level = lamp.level.map(|_| to);
            }
        }
        self.shine(shell);
    }

    fn count(&self, shell: &mut Shell) {
        let mut all = [Colleague { id: 0, name: "", tally: None }; MAX_COLLEAGUES];
        let n = if self.data == Data::Crowded { MAX_COLLEAGUES } else { COLLEAGUES.len() };
        for (i, to) in all[..n].iter_mut().enumerate() {
            let (name, t) = self.drank[i % COLLEAGUES.len()];
            let long = self.data == Data::Crowded;
            *to = Colleague { id: i as u32 + 1, name: if long { LONG_NAMES[i % LONG_NAMES.len()] } else { name }, tally: Some(if long { tally(t.pots * 40, t.cups * 31, 212) } else { t }) };
        }
        let people = (self.office.is_some() && !matches!(self.data, Data::Empty | Data::New)).then_some(&all[..n]);
        let token = if self.data == Data::Empty { Token::Missing } else { Token::Fine };
        shell.event(Event::Colleagues(Office { which: self.office, token, waiting: if self.data == Data::Crowded { 48 } else { 0 }, people }));
    }

    fn pour(&mut self, what: Coffee, shell: &mut Shell) {
        match what {
            Coffee::Look(_) => return,
            Coffee::Office(i) => self.office = Some(i),
            Coffee::Log { who, pots } => {
                self.before = self.drank;
                let (_, t) = &mut self.drank[(who as usize - 1) % COLLEAGUES.len()];
                t.pots += pots as u16;
                t.cups += (pots == 0) as u16;
                t.balance += Tally::worth(pots);
                if pots > 0 && (t.at_risk || t.streak < 5) {
                    (t.streak, t.at_risk) = (t.streak + 1, false);
                }
            }
            Coffee::Undo => self.drank = self.before,
        }
        self.count(shell);
    }

    fn perform(&mut self, a: Action, shell: &mut Shell, now: u32) {
        match a {
            Action::Speakers(order) => self.play(order, shell, now),
            Action::Network(seek) => self.setup = self.seek(seek, now),
            Action::Assistant(ask) => self.talk(ask, shell, now),
            Action::Update => self.update_since = Some(now),
            Action::Newest => self.looks_until = Some(now + 900),
            Action::Leaving(stop) => leaving(shell, stop),
            Action::Episodes(show) => episodes(shell, show),
            Action::Lamps => self.shine(shell),
            Action::Lamp(which, dim) => self.switch(which as usize, dim, shell),
            Action::Coffee(what) => self.pour(what, shell),
            Action::Prefer(_) | Action::Haptic(_) | Action::SignOut(_) | Action::Unattended(_) => {}
        }
    }

    fn play(&mut self, order: Order, shell: &mut Shell, now: u32) {
        match order {
            Order::PlayStation(_) | Order::PlaySound { .. } => self.loading_until = Some(now + 600),
            Order::PlayList(_) => {
                self.loading_until = Some(now + 600);
                self.song = 0;
                shell.event(Event::Queue { at: 0, of: self.queued() });
            }
            Order::PlaySong(i) => {
                self.song = i;
                self.play_song(shell);
            }
            Order::Skip(by) => {
                self.song = (self.song as i32 + by).rem_euclid(self.queued() as i32) as usize;
                self.play_song(shell);
            }
            Order::Songs(around) => self.tell_songs(around, shell),
            Order::Room(i) => {
                shell.event(Event::Rooms(&ROOMS, 1 << i));
                shell.event(Event::Home(Some(i)));
            }
            Order::Jump(_) | Order::Ring | Order::Ready | Order::Say | Order::Hush | Order::Pause | Order::Resume | Order::Volume(_) | Order::Group(_) => {}
        }
    }

    fn tell_songs(&self, around: usize, shell: &mut Shell) {
        let first = first_song(around);
        let mut songs = [Listed { title: "", about: "" }; MAX_SONGS];
        let n = songs.len().min(self.queued() - first);
        for (i, song) in songs[..n].iter_mut().enumerate() {
            let (title, about) = self.named(first + i);
            *song = Listed { title, about };
        }
        let n = if self.slow { n.min(2) } else { n };
        shell.event(Event::Songs { first, of: self.queued(), songs: &songs[..n] });
        // Among many there are always some that have none.
        for i in (first..first + n).filter(|i| self.data != Data::Crowded || i % 7 != 3) {
            if let Some(cover) = cover(i).filter(|_| !self.slow) {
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
        if let Some(since) = self.thinking_since.map(|t| now - t).filter(|since| *since > THINK_MS) {
            // An answer comes word by word, faster than anyone says it.
            let words = ((since - THINK_MS) / SAY_MS) as usize;
            if let (Outcome::Answer, Some((end, _))) = (&talk.outcome, talk.reply.match_indices(' ').nth(words)) {
                if self.words != words {
                    self.words = words;
                    shell.event(Event::Reply(&talk.reply[..end]));
                }
                return;
            }
            self.thinking_since = None;
            match talk.outcome {
                Outcome::Timer(seconds) => {
                    shell.event(Event::SetTimer(seconds));
                    shell.event(Event::Reply(talk.reply));
                }
                Outcome::Station(i) => {
                    let i = i % shell.services.stations.len();
                    let title = shell.services.stations[i].name;
                    shell.event(Event::Track { source: Source::Station(i), title, by: "", art: None, state: State::Playing });
                    shell.event(Event::Reply(talk.reply));
                }
                Outcome::Answer => shell.event(Event::Reply(talk.reply)),
                Outcome::Confused => shell.event(Event::Failed(talk.reply)),
            }
            self.talk = (self.talk + 1) % TALKS.len();
        }
    }
}

const NOTES: [&str; 5] = [
    "Read what\u{2019}s new before you install it, here or on your phone.",
    "My Knob can live on your phone\u{2019}s home screen.",
    "A new game for the ring: Slip.",
    "One code leads to all of the settings on your phone.",
    "Timers and alarms can be heard when speakers play as a group.",
];

impl Host for Home {
    fn tick(&mut self, shell: &mut Shell, now: u32) -> bool {
        if let Some(i) = self.booting {
            if let Some((at, e)) = STARTING.into_iter().nth(i) {
                if now >= at {
                    shell.event(e);
                    self.booting = Some(i + 1);
                }
                return true;
            }
            self.booting = None;
        }
        if !self.started {
            self.started = true;
            match self.data {
                Data::Normal | Data::Stranger => {
                    shell.event(Event::Wifi { name: "Home", bars: 3 });
                    shell.event(Event::Power(Power::Battery(76)));
                    shell.event(Event::Rooms(&ROOMS, 1));
                    shell.event(Event::Home(Some(0)));
                    shell.event(Event::Latest { version: if shell.services.system.updated { shell::VERSION } else { "1.0.0" }, notes: &NOTES });
                    shell.event(Event::Time(time(13, 9, 36, 1, 30)));
                    shell.event(Event::Weather(Some(MILD)));
                }
                Data::Crowded => {
                    shell.event(Event::Wifi { name: "The neighbors\u{2019} guest network", bars: 1 });
                    shell.event(Event::Power(Power::Battery(8)));
                    shell.event(Event::Rooms(&MANY_ROOMS, 0b111111));
                    shell.event(Event::Home(Some(2)));
                    shell.event(Event::Latest { version: "10.20.300", notes: &NOTES });
                    shell.event(Event::Time(time(22, 47, 5, 2, 28)));
                    shell.event(Event::Weather(Some(HARSH)));
                }
                Data::Empty | Data::Slow | Data::Updated | Data::Starting => {}
                Data::New => {
                    shell.event(Event::Setup(Progress::New));
                    self.setup = Some((now, LOOKING, None));
                }
            }
            shell.event(Event::Codes(Codes { all: &CODE, spotify: &CODE, stops: &CODE, lamps: &CODE, place: &CODE, photo: &CODE }));
            shell.event(Event::Place(if self.data == Data::Crowded { "Llanfairpwllgwyngyllgogerychwyrndrobwll" } else { "Oslo" }));
            if self.data != Data::Stranger {
                shell.event(Event::Photo(Photo { picture: &PHOTO, ink: rgb(0xffdccc), low: self.data == Data::Crowded }));
            }
            match self.data {
                Data::Normal => shell.event(Event::Stops(&["Frydenlund", "Nationaltheatret"])),
                Data::Crowded => shell.event(Event::Stops(&["Oslo lufthavn Gardermoen bussterminal", "Jernbanetorget", "Majorstuen", "Stavanger S"])),
                _ => {}
            }
            match self.data {
                Data::Normal => self.share(shell, &PEOPLE, &LISTS),
                Data::Crowded => self.share(shell, &["Ida", "Maximilian Alexander the Third"], &MANY_LISTS),
                Data::Stranger => shell.event(Event::Account(Account::Nobody)),
                _ => {}
            }
            match self.data {
                Data::Normal => shell.event(Event::Shows(&SHOWS)),
                Data::Crowded => shell.event(Event::Shows(&LONG_SHOWS)),
                _ => {}
            }
            match self.data {
                Data::Normal => shell.event(Event::Unfinished(&[
                    Unfinished { id: 402, title: "Lost and found, and lost again", show: "Darknet Diaries", left: 23 },
                    Unfinished { id: 201, title: "The Ceremony", show: "Radiolab", left: 41 },
                ])),
                Data::Crowded => shell.event(Event::Unfinished(&[Unfinished { id: 1, title: LONG_SHOWS[0].latest.title, show: "Nobody follows it", left: 9999 }])),
                _ => {}
            }
            for (show, px) in SHOWS.iter().filter(|_| !self.slow).zip(SHOW_COVERS.chunks_exact((TILE * TILE) as usize)) {
                shell.event(Event::ShowCover(show.id, Image::new(TILE as u16, TILE as u16, px)));
            }
            self.office = (self.data != Data::Stranger).then_some(0);
            self.count(shell);
            if !self.slow {
                shell.event(Event::Portrait(5, FACES));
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
        if self.looks_until.is_some_and(|t| now >= t) {
            self.looks_until = None;
            shell.event(Event::Looked(shell.services.system.bars > 0));
        }
        if let Some(t) = self.update_since {
            let percent = ((now - t) / 60).min(100) as u8;
            if self.slow && percent > 30 {
                self.update_since = None;
                shell.event(Event::NotUpdated(Setback::Lost));
            } else {
                shell.event(Event::Updating(percent));
            }
        }
        self.listening_since.is_some() || self.thinking_since.is_some() || self.loading_until.is_some()
            || self.update_since.is_some() || self.looks_until.is_some() || self.setup.is_some()
    }
}

impl Default for Home {
    fn default() -> Self {
        Home::new()
    }
}
