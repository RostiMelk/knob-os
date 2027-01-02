//! What the knob remembers when it's switched off.

use alloc::string::String;
use alloc::vec::Vec;

/// A knob that's out there has these under their names, so a name can't
/// change, and it can't be longer than 15 letters.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Key {
    Networks,
    Zone,
    /// The town they chose, with its zone and where it is.
    Place,
    /// The id of the speaker in the knob's room.
    Room,
    /// The address of one to ask about all of them.
    Speaker,
    /// Which app of Spotify's to sign in with, for a household that has made its
    /// own.
    SpotifyApp,
    People,
    Played,
    /// Podcasts someone heard a part of, and how far they were.
    Unfinished,
    Light,
    Calm,
    Updates,
    Rest,
    Watch,
    App,
    Home,
    Order,
    Station,
    Minutes,
    Alarms,
    Best,
    Stops,
    /// Where the gateway for the lamps is, and what it knows the knob by.
    Ikea,
    /// Which room each lamp is in.
    Rooms,
    /// For the assistant.
    Openai,
    /// For the office's coffee: a token, which office it is, and what couldn't be
    /// sent yet.
    Sanity,
    Office,
    Coffee,
    /// It has taken over what the radio knew.
    Moved,
    /// What was last typed on the page that installs, in short: it only counts
    /// once, and what's changed on the knob since then stays.
    Typed,
    /// The version that was installed last, whether or not it stayed.
    Tried,
    /// The one that ran before that.
    Before,
    /// The one that was installed last if nobody was there, until it's known to stay.
    Alone,
}

impl Key {
    pub const fn name(self) -> &'static str {
        match self {
            Key::Networks => "networks",
            Key::Zone => "zone",
            Key::Place => "place",
            Key::Room => "room",
            Key::Speaker => "speaker",
            Key::SpotifyApp => "spotify_app",
            Key::People => "spotify",
            Key::Played => "spotify_lately",
            Key::Unfinished => "unfinished",
            Key::Light => "light",
            Key::Calm => "calm",
            // Up to 0.5.8 it was `updates`, off at first and kept together with
            // everything else, so what that says is not what anyone chose.
            Key::Updates => "auto_update",
            Key::Rest => "rest",
            Key::Watch => "watch",
            Key::App => "app",
            Key::Home => "home",
            Key::Order => "order",
            Key::Station => "station",
            Key::Minutes => "minutes",
            Key::Alarms => "alarms",
            Key::Best => "best",
            Key::Stops => "stops",
            Key::Ikea => "ikea",
            Key::Rooms => "rooms",
            Key::Openai => "openai",
            Key::Sanity => "sanity",
            Key::Office => "office",
            Key::Coffee => "coffee",
            Key::Moved => "moved",
            Key::Typed => "typed",
            Key::Tried => "tried",
            Key::Before => "before",
            Key::Alone => "alone",
        }
    }
}

pub trait Memory {
    fn get(&self, key: Key) -> Option<String>;
    fn set(&self, key: Key, value: &str);
}

impl<M: Memory> Memory for &M {
    fn get(&self, key: Key) -> Option<String> {
        (**self).get(key)
    }

    fn set(&self, key: Key, value: &str) {
        (**self).set(key, value)
    }
}

/// Several things in one text, each in `N` parts. No part has a zero in it.
pub fn pack<const N: usize>(all: impl IntoIterator<Item = [String; N]>) -> String {
    let all: Vec<_> = all.into_iter().flatten().collect();
    all.join("\0")
}

pub fn unpack<const N: usize>(text: &str) -> Vec<[String; N]> {
    let parts: Vec<_> = text.split('\0').map(String::from).collect();
    parts.as_chunks().0.to_vec()
}

#[derive(Clone, PartialEq, Debug)]
pub struct Network {
    pub name: String,
    pub password: String,
}

const MOST_NETWORKS: usize = 8;

/// The one that worked last comes first.
pub fn networks(memory: &impl Memory) -> Vec<Network> {
    let known = memory.get(Key::Networks).unwrap_or_default();
    unpack(&known).into_iter().map(|[name, password]| Network { name, password }).collect()
}

pub fn learn(memory: &impl Memory, network: Network) {
    if network.name.is_empty() {
        return;
    }
    let mut all = networks(memory);
    all.retain(|n| n.name != network.name);
    all.insert(0, network);
    all.truncate(MOST_NETWORKS);
    memory.set(Key::Networks, &pack(all.into_iter().map(|n| [n.name, n.password])));
}
