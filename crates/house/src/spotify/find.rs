//! Finding what someone asks for by name, for the assistant.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::api::{ask, cover};
use super::desk::Desk;
use super::{List, kind as kind_of};
use crate::assistant::pick;
use crate::form::escape;
use crate::json;
use crate::net::Net;

/// Something `Desk::start` can start.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub id: u32,
    pub title: String,
    pub by: String,
}

impl Desk {
    /// What the playlists that are here are called.
    pub fn titles(&self) -> Vec<String> {
        self.with(|s| s.lists.iter().map(|l| l.title.clone()).collect())
    }

    /// And the podcasts.
    pub fn podcasts(&self) -> Vec<String> {
        self.with(|s| s.shows.iter().map(|s| s.title.clone()).collect())
    }

    /// `kind` is a song, an album, an artist or a playlist. One of the playlists
    /// that are here comes before any other.
    pub async fn find(&self, net: &impl Net, search: &str, kind: &str) -> Result<Found, &'static str> {
        const NOTHING: &str = "Spotify has nothing like that.";
        let kind = kind.to_lowercase();
        let known = |k| kind.contains(k);
        let looks_for = if known("album") { "album" } else if known("song") || known("track") || known("artist") { "track" } else { "playlist" };
        if looks_for == "playlist" {
            let own = self.with(|s| {
                let i = pick(search, s.lists.iter().map(|l| l.title.as_str()))?;
                Some(Found { id: s.lists[i].id(), title: s.lists[i].title.clone(), by: String::new() })
            });
            if let Some(own) = own {
                return Ok(own);
            }
        }
        let token = self.works().ok_or("Nobody is signed in to Spotify on the knob.")?;
        let path = format!("/search?type={looks_for}&limit=5&market=from_token&q={}", escape(search));
        let answer = ask(net, &token, &path).await.map_err(|_| "Spotify doesn't answer.")?;
        let (found, list, first) = parse(answer.text(), looks_for).ok_or(NOTHING)?;
        self.with(|s| s.found = Some((list, first)));
        Ok(found)
    }

    /// The newest there is of one. With no name it's the newest of all.
    pub fn find_podcast(&self, name: &str) -> Result<Found, &'static str> {
        self.with(|s| {
            let i = if name.is_empty() { Some(0) } else { pick(name, s.shows.iter().map(|s| s.title.as_str())) };
            let show = i.and_then(|i| s.shows.get(i)).ok_or("They don't follow a podcast like that.")?;
            Ok(Found { id: show.latest.id(), title: show.latest.title.clone(), by: show.title.clone() })
        })
    }
}

/// The first that can be played, and how many songs come before it on what it's
/// on: a song is played from its album, which then goes on.
fn parse(answer: &str, kind: &str) -> Option<(Found, List, usize)> {
    let own = |of, name| json::own(of, name).and_then(json::plain);
    let all = json::own(json::own(answer, &format!("{kind}s"))?, "items")?;
    json::items(all).find_map(|item| {
        let title = own(item, "name")?;
        let number = |name| json::own(item, name).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
        let (on, first) = match kind {
            // Where another disc starts on its album, it doesn't say.
            "track" if number("disc_number") != 1 => return None,
            "track" => (json::own(item, "album")?, number("track_number").saturating_sub(1)),
            _ => (item, 0),
        };
        let artist = json::own(item, "artists").and_then(|a| own(json::items(a).next()?, "name")).unwrap_or_default();
        let uri = own(on, "uri")?;
        let list = List { kind: kind_of(&uri), title: own(on, "name")?, about: String::new(), cover: cover(on), uri, whose: 0 };
        Some((Found { id: list.id(), title, by: artist }, list, first))
    })
}
