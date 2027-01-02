//! What the shell and its host (firmware, simulator or browser) tell each
//! other. The host carries out each `Action`, and says how things are with an
//! `Event`.

use gfx::{Code, Image};

use crate::alarms::{MOST_ALARMS, Set};
use crate::app::{Lineup, Module};
use crate::sounds::Sound;
use crate::stations::Station;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Speakers(Order),
    Network(Seek),
    Assistant(Ask),
    Haptic(Haptic),
    /// Someone looks at what leaves from this stop, by its place in
    /// `Event::Stops`. Say it in `Event::Leaving`.
    Leaving(u8),
    /// Someone wants to see all of this show, by its number in `Event::Shows`.
    /// Say it in `Event::Episodes`.
    Episodes(u32),
    /// The one in that place of `Event::Playlists` wants no more to do with
    /// Spotify here.
    SignOut(u8),
    /// Someone looks at the lamps. Say how they are in `Event::Lamps`.
    Lamps,
    /// The one in that place of those.
    Lamp(u8, Dim),
    Coffee(Coffee),
    /// Remember these.
    Prefer(Preferences),
    /// Someone looks at the settings. If there's a newer version, say so in
    /// `Event::Latest`, and `Event::Looked` either way.
    Newest,
    /// Install it.
    Update,
    /// Whether a newer version may install itself now: nobody is there, and
    /// nothing would be missed while the knob restarts. Stop as soon as it can't.
    Unattended(bool),
}

/// Why an update didn't work out. The version they had still runs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setback {
    /// It didn't get here whole.
    Lost,
    /// It started, but not well, and the one before came back.
    Undone,
}

/// For whichever installed module plays streams.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    PlayStation(usize),
    /// It fades out by itself.
    PlaySound { sound: Sound, minutes: u16 },
    /// By its number in `Event::Playlists`, or an episode's. If the speakers turn
    /// it down, send `Event::Refused`.
    PlayList(u32),
    /// By its place in the queue.
    PlaySong(usize),
    /// Someone looks at the songs around this place in the queue. Send them in
    /// `Event::Songs`, and then their covers, the nearest first.
    Songs(usize),
    Pause,
    Resume,
    Skip(i32),
    /// So many seconds further in what's on, or back.
    Jump(i32),
    Volume(u8),
    /// Bit per room.
    Group(u8),
    /// The knob belongs to this room from now on.
    Room(u8),
    /// Sound the timer in the knob's own room and all that play along with it,
    /// on every speaker by itself: one in a group can't be left to its group. If
    /// that fails, send `Event::Unheard`.
    Ring,
    /// There may be an answer to say soon, so have the speaker ready.
    Ready,
    /// Say the assistant's answer in the knob's own room, over what plays. It's
    /// on screen as well, so it doesn't matter much if that fails.
    Say,
    /// Stop either of those, and let what was playing go on.
    Hush,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seek {
    /// Look for networks, and keep at it.
    Look,
    /// Leave it at that.
    Leave,
    /// Go on this one, by its place in `Event::Networks`, or on one that keeps
    /// its name to itself.
    Join(Option<u8>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dim {
    /// On, as bright as it was.
    On,
    /// Percent. It's off at 0.
    To(u8),
}

/// Who made coffee at the office, and who drank it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Coffee {
    /// Someone looks at the one in that place of `Event::Colleagues`. Say how
    /// things are in that, and then send faces, the nearest first.
    Look(u8),
    /// The knob is in this one of `OFFICES`.
    Office(u8),
    /// The one with that number made so many pots, or had a cup if that's 0.
    Log { who: u32, pots: u8 },
    /// Never mind the last of those.
    Undo,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Listen,
    /// That was all.
    Answer,
    /// Never mind: whatever was asked, or is being worked out, must not happen.
    Forget,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Haptic {
    Tick,
    Click,
    Bump,
    Alarm,
}

impl From<Order> for Action {
    fn from(order: Order) -> Action {
        Action::Speakers(order)
    }
}

impl From<Seek> for Action {
    fn from(seek: Seek) -> Action {
        Action::Network(seek)
    }
}

impl From<Ask> for Action {
    fn from(ask: Ask) -> Action {
        Action::Assistant(ask)
    }
}

impl From<Haptic> for Action {
    fn from(haptic: Haptic) -> Action {
        Action::Haptic(haptic)
    }
}

#[derive(Clone, Copy)]
pub enum Event<'a> {
    Rooms(&'a [&'a str], u8),
    /// The one of those the knob belongs to, if it has one.
    Home(Option<u8>),
    /// What there is on the radio, instead of what it comes with.
    Stations(&'static [Station]),
    Volume(u8),
    State(State),
    /// What's on. Saying it again changes nothing.
    Track { source: Source, title: &'a str, by: &'a str, art: Option<Image>, state: State },
    /// How far it is, in seconds, if it ends.
    Along { at: u32, of: u32 },
    /// Loudness from the microphone, 0..=255.
    Level(u8),
    /// Everything heard so far.
    Heard(&'a str),
    /// They've stopped talking.
    Listened,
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
    /// The latest version there is, and what it brings. It may be this one.
    Latest { version: &'a str, notes: &'a [&'a str] },
    /// Whether it could find out about that, after `Action::Newest` too.
    Looked(bool),
    /// Percent written.
    Updating(u8),
    NotUpdated(Setback),
    /// First of all: it has restarted to update itself, with nobody there. If
    /// that didn't work, it's still the version from before.
    Alone { updated: bool },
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
    /// Where phones find the knob's own pages. Again if it gets another address.
    Codes(Codes),
    Account(Account),
    /// Who's signed in, and what they have. Pictures of both come after them.
    Playlists { people: &'a [&'a str], lists: &'a [Playlist<'a>] },
    /// Of the person in that place.
    Face(u8, Cover),
    /// Of the playlist in that place.
    Cover(u8, Image),
    /// The podcasts they follow, the one with the newest episode first.
    Shows(&'a [Show<'a>]),
    /// Of the show with that number.
    ShowCover(u32, Image),
    /// All there is of that show, the newest first, or nothing if nobody could
    /// say.
    Episodes(u32, Option<&'a [Episode<'a>]>),
    /// The last one they heard comes first.
    Unfinished(&'a [Unfinished<'a>]),
    /// The speakers don't do Spotify.
    Refused,
    /// What the speakers play is number `at` of the `of` they have lined up.
    /// With `of` 0 they only play what a phone sends.
    Queue { at: usize, of: usize },
    /// Some of those, `first` being the place of the first.
    Songs { first: usize, of: usize, songs: &'a [Listed<'a>] },
    /// Of the song in that place in the queue.
    SongCover(usize, Cover),
    Stops(&'a [&'a str]),
    /// From that one, or nothing if nobody could say.
    Leaving(u8, Option<&'a [Departure<'a>]>),
    Lamps(Lamps<'a>),
    Colleagues(Office<'a>),
    /// Of the one with that number.
    Portrait(u32, Cover),
    /// Where the weather and the time are from.
    Place(&'a str),
    Photo(Photo),
    /// The one someone is choosing on their phone right now, to see how it looks.
    Trial(Photo),
}

/// They lead phones to the settings the knob has for them: to all of them, or
/// right to some.
#[derive(Clone, Copy)]
pub struct Codes {
    pub all: &'static Code,
    pub spotify: &'static Code,
    pub stops: &'static Code,
    pub lamps: &'static Code,
    pub place: &'static Code,
    pub photo: &'static Code,
}

#[derive(Clone, Copy, Debug)]
pub enum Lamps<'a> {
    /// There's no gateway in this home.
    Nobody,
    /// There is, and it wants to know the code that's on it.
    Locked,
    /// It doesn't answer.
    Lost,
    All(&'a [Lamp<'a>]),
}

pub const MAX_LAMPS: usize = 32;

/// One, or some that go together. A room comes right before what's inside.
#[derive(Clone, Copy, Debug)]
pub struct Lamp<'a> {
    pub name: &'a str,
    pub on: bool,
    /// How bright it is when it's on, in percent, if that can be changed.
    pub level: Option<u8>,
    /// `0xRRGGBB`
    pub color: u32,
    /// Someone may have switched it off at the wall.
    pub there: bool,
    /// It's all of the others.
    pub all: bool,
    /// It's in the room above it.
    pub inside: bool,
}

/// Where there's a coffee machine with a knob.
pub struct Site {
    pub name: &'static str,
    /// As in the IANA time zone database.
    pub zone: &'static str,
    /// The most one person makes at a time.
    pub pots: u8,
}

pub const OFFICES: [Site; 3] = [
    Site { name: "Oslo", zone: "Europe/Oslo", pots: 2 },
    Site { name: "San Francisco", zone: "America/Los_Angeles", pots: 2 },
    Site { name: "London", zone: "Europe/London", pots: 1 },
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Token {
    Missing,
    /// It doesn't get them in.
    Refused,
    Fine,
}

#[derive(Clone, Copy, Debug)]
pub struct Office<'a> {
    /// Its place in `OFFICES`, once they've said.
    pub which: Option<u8>,
    pub token: Token,
    /// How much of what they logged couldn't be sent so far.
    pub waiting: u8,
    /// By name, or nothing until someone has said.
    pub people: Option<&'a [Colleague<'a>]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Colleague<'a> {
    /// Stays with them wherever they go.
    pub id: u32,
    pub name: &'a str,
    /// Nothing until it has been counted.
    pub tally: Option<Tally>,
}

/// This year's.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tally {
    pub pots: u16,
    pub cups: u16,
    /// What they made, in cups, less what they drank. See `worth`.
    pub balance: i16,
    /// On how many weekdays in a row they made some.
    pub streak: u16,
    /// That's over unless they do today.
    pub at_risk: bool,
}

impl Tally {
    /// How many cups that many pots at once are worth. The second is hardly any
    /// more trouble.
    pub const fn worth(pots: u8) -> i16 {
        if pots == 0 { -1 } else { 2 + 2 * pots as i16 }
    }
}

pub const MAX_COLLEAGUES: usize = 96;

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

impl Account {
    /// Someone has to scan a code first.
    pub fn is_out(self) -> bool {
        matches!(self, Account::Nobody | Account::Failed | Account::Uninvited)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Listed<'a> {
    pub title: &'a str,
    pub about: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct Playlist<'a> {
    /// Stays with it wherever it goes.
    pub id: u32,
    pub title: &'a str,
    pub about: &'a str,
    /// A bit for each of the people who play it, the first one's being 1.
    pub whose: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Show<'a> {
    /// Stays with it wherever it goes.
    pub id: u32,
    pub title: &'a str,
    pub latest: Episode<'a>,
}

#[derive(Clone, Copy, Debug)]
pub struct Episode<'a> {
    pub id: u32,
    pub title: &'a str,
    /// When it came out, as `Clock::date` has it.
    pub date: u32,
    pub minutes: u16,
}

/// An episode someone heard a part of. Played again, it goes on from there.
#[derive(Clone, Copy, Debug)]
pub struct Unfinished<'a> {
    pub id: u32,
    pub title: &'a str,
    pub show: &'a str,
    /// Minutes.
    pub left: u16,
}

pub const MAX_UNFINISHED: usize = 8;

pub const MAX_SHOWS: usize = 24;
pub const MAX_EPISODES: usize = 24;

pub const MAX_STOPS: usize = 4;
pub const MAX_LEAVING: usize = 32;
/// How many times of each.
pub const MAX_NEXT: usize = 3;

/// One line in one direction.
#[derive(Clone, Copy, Debug)]
pub struct Departure<'a> {
    pub line: &'a str,
    pub to: &'a str,
    pub color: u16,
    pub ink: u16,
    /// Milliseconds since midnight, the soonest first.
    pub at: [Option<u32>; MAX_NEXT],
}

pub const MAX_LISTS: usize = 24;
/// Who can be signed in.
pub const MAX_PEOPLE: usize = 5;

pub const MAX_SONGS: usize = 24;

#[derive(Clone, Copy, PartialEq)]
pub struct Cover {
    /// As in a list.
    pub small: Image,
    pub large: Option<Image>,
}

/// How far the host is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    /// The knob knows no network at all.
    New,
    /// A phone joined; it has the page now.
    Phone,
    Joining,
    /// The network didn't take it.
    Refused,
}

/// What it takes to get on a network.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    /// It's the one the knob is on.
    Here,
    /// The knob knows its password.
    Saved,
    Open,
    Locked,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Network<'a> {
    pub name: &'a str,
    /// 1..=3.
    pub bars: u8,
    pub access: Access,
}

pub const MAX_NETWORKS: usize = 12;

/// The knob's own network, for a phone to join.
#[derive(Clone, Copy)]
pub struct Own<'a> {
    /// Says the other two to a phone's camera.
    pub code: &'static Code,
    pub name: &'a str,
    pub key: &'a str,
}

/// Where to start when `around` is what someone looks at.
pub fn first_song(around: usize) -> usize {
    around.saturating_sub(MAX_SONGS / 2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Stopped,
    Loading,
    Playing,
    Paused,
}

impl State {
    pub fn is_on(self) -> bool {
        matches!(self, State::Playing | State::Loading)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Nothing,
    Station(usize),
    /// Music.
    Spotify,
    Podcast,
    Sound(Sound),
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
    /// Days since 1970.
    pub date: u32,
}

/// How long a speaker rings when it's asked to once.
pub const RING_MS: u32 = 120_000;

pub const USUAL_DAY: (u16, u16) = (6 * 60, 21 * 60);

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

/// How many hours a forecast is for.
pub const HOURS: usize = 24;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hour {
    pub sky: Sky,
    pub degrees: i8,
    /// What falls during it, in 1/10 mm.
    pub rain: u8,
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
    /// What falls in the next six hours, in 1/10 mm.
    pub rain: u8,
    /// When it rises and sets, in minutes since midnight. Not every day has
    /// both; then it's `USUAL_DAY`.
    pub sun: Option<(u16, u16)>,
    pub hours: [Hour; HOURS],
    /// The hour of the day the first of those is, 0..24.
    pub starts: u8,
}

pub const MAX_ROOMS: usize = 8;

/// What it runs on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Power {
    Unknown,
    Cable,
    /// Percent left.
    Battery(u8),
}

impl Power {
    /// An update takes this much, in percent. One that stops halfway does no
    /// harm, but the knob would be empty soon after.
    pub const ENOUGH: u8 = 30;

    pub fn is_enough(&self) -> bool {
        !matches!(self, Power::Battery(left) if *left < Power::ENOUGH)
    }

    /// The battery is about to run out, at so many percent.
    pub fn low(&self) -> Option<u8> {
        match self {
            Power::Battery(left @ 0..=15) => Some(*left),
            _ => None,
        }
    }
}

/// For behind a clock.
#[derive(Clone, Copy, PartialEq)]
pub struct Photo {
    pub picture: &'static gfx::Photo,
    /// The color of a clock that goes with it.
    pub ink: u16,
    /// The clock goes at the bottom, where nothing stands in front of it.
    pub low: bool,
}

/// What the clock looks like while nothing plays; see `faces`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Watch {
    Quarters,
    Track,
    Sunburst,
    Contour,
    Spotlight,
    Bloom,
    Sand,
    Bubble,
    Prism,
    Glance,
    /// Over one they chose.
    Photo,
}

impl Watch {
    pub const ALL: [Watch; 11] =
        [Watch::Quarters, Watch::Track, Watch::Sunburst, Watch::Contour, Watch::Spotlight, Watch::Bloom, Watch::Sand, Watch::Bubble, Watch::Prism, Watch::Glance, Watch::Photo];

    /// On screen, and where it's kept.
    pub const fn name(self) -> &'static str {
        match self {
            Watch::Quarters => "Quarters",
            Watch::Track => "Track",
            Watch::Sunburst => "Sunburst",
            Watch::Contour => "Contour",
            Watch::Spotlight => "Spotlight",
            Watch::Bloom => "Bloom",
            Watch::Sand => "Sand",
            Watch::Bubble => "Bubble",
            Watch::Prism => "Prism",
            Watch::Glance => "Glance",
            Watch::Photo => "Photo",
        }
    }

    /// Whether there's more behind it than one color.
    pub fn fills(self) -> bool {
        matches!(self, Watch::Sunburst | Watch::Bloom | Watch::Sand | Watch::Prism | Watch::Photo)
    }

    /// Whether something in it moves all the time.
    pub fn sweeps(self) -> bool {
        !matches!(self, Watch::Bloom | Watch::Glance)
    }
}

/// How they like it, and what they used last.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Preferences {
    /// How bright the screen is with someone there, in percent.
    pub light: u8,
    /// Things change place at once instead of moving there.
    pub calm: bool,
    /// Newer versions install themselves while nobody is there.
    pub updates: bool,
    pub watch: Watch,
    /// With nothing on, the clock comes up this many seconds after someone was
    /// last there. One of `RESTS`.
    pub rest: u16,
    /// The app they used last, and whether they've gone from there to all apps.
    pub app: Option<Module>,
    pub home: bool,
    pub order: Lineup,
    pub station: u8,
    /// How long the timer was.
    pub minutes: u8,
    pub alarms: Set,
    /// The longest anyone lasted in Slip, in seconds.
    pub best: u16,
}

impl Preferences {
    pub const RESTS: [u16; 6] = [15, 30, 60, 120, 300, 600];
    pub const DEFAULT: Preferences = Preferences { light: 80, calm: false, updates: true, watch: Watch::Quarters, rest: 60, app: None, home: true, order: Module::ALL, station: 0, minutes: 5, alarms: [None; MOST_ALARMS], best: 0 };
}
