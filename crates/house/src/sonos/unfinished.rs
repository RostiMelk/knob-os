//! Episodes someone heard only a part of. A speaker forgets where it was as soon
//! as it plays something else.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use shell::MAX_UNFINISHED;

use super::{Kind, Playable};
use crate::memory::{pack, unpack};
use crate::spotify::number;
use crate::{Key, Memory};

/// In seconds. Before this nobody is really into it.
const INTO_IT: i32 = 60;
/// The rest is thanks and advertising.
const THE_REST: i32 = 90;
/// It goes on a little before where it stopped.
const RECAP: i32 = 5;
/// How often to keep it while it plays, in case someone pulls the plug.
const KEEP_MS: u64 = 3 * 60_000;

#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub uri: String,
    pub title: String,
    pub show: String,
    /// How far they were, in seconds, and how long it is.
    pub at: i32,
    pub of: i32,
}

impl Part {
    pub fn id(&self) -> u32 {
        number(&self.uri)
    }

    /// Minutes.
    pub fn left(&self) -> u16 {
        ((self.of - self.at + 59) / 60).clamp(1, 9999) as u16
    }
}

#[derive(Default)]
pub(super) struct Unfinished {
    /// The last one first.
    all: Vec<Part>,
    /// Started here, so it's known what they're called.
    started: Option<Playable>,
    /// Since when there's something to keep.
    news: Option<u64>,
}

impl Unfinished {
    pub fn new(memory: &impl Memory) -> Unfinished {
        let kept = unpack(&memory.get(Key::Unfinished).unwrap_or_default());
        let all = (kept.into_iter())
            .filter_map(|[uri, title, show, at, of]| Some(Part { uri, title, show, at: at.parse().ok()?, of: of.parse().ok()? }))
            .collect();
        Unfinished { all, ..Unfinished::default() }
    }

    pub fn all(&self) -> &[Part] {
        &self.all
    }

    pub fn find(&self, id: u32) -> Option<Playable> {
        let part = self.all.iter().find(|p| p.id() == id)?;
        Some(Playable { kind: Kind::Episode, uri: part.uri.clone(), title: part.title.clone(), by: part.show.clone(), first: 0 })
    }

    /// Where to go on with it.
    pub fn starts(&mut self, it: &Playable) -> Option<i32> {
        self.started = Some(it.clone());
        self.all.iter().find(|p| p.uri == it.uri).map(|p| p.at - RECAP)
    }

    /// It's at `at` of `of` now.
    pub fn hears(&mut self, uri: &str, (title, by): (&str, &str), at: i32, of: i32, now: u64) {
        let old = self.all.iter().position(|p| p.uri == uri);
        let done = at > of - THE_REST;
        if of <= 0 || at < INTO_IT || done && old.is_none() || old == Some(0) && self.all[0].at == at {
            return;
        }
        let old = old.map(|i| self.all.remove(i));
        self.news.get_or_insert(now);
        if done {
            return;
        }
        let (title, show) = match (&old, &self.started) {
            (_, Some(it)) if it.uri == uri => (it.title.as_str(), it.by.as_str()),
            (Some(old), _) => (old.title.as_str(), old.show.as_str()),
            _ => (title, by),
        };
        let part = Part { uri: uri.into(), title: title.into(), show: show.into(), at, of };
        self.all.insert(0, part);
        self.all.truncate(MAX_UNFINISHED);
    }

    /// Whether anything changed since last time that's worth telling.
    pub fn keep(&mut self, memory: &impl Memory, playing: bool, now: u64) -> bool {
        if self.news.is_none_or(|since| playing && now - since < KEEP_MS) {
            return false;
        }
        self.news = None;
        let all = self.all.iter().cloned().map(|Part { uri, title, show, at, of }| [uri, title, show, at.to_string(), of.to_string()]);
        memory.set(Key::Unfinished, &pack(all));
        true
    }
}
