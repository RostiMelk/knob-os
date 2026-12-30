//! The podcasts people follow, and what's new on them.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embassy_futures::join::join_array;
use shell::{Event, MAX_EPISODES, MAX_SHOWS};

use super::api::{ask, cover, load};
use super::{COVERS_AT_ONCE, Desk};
use crate::art::{Shelf, Size};
use crate::json;
use crate::link::{News, tell, wondered};
use crate::net::Net;
use crate::sonos::{Kind, Playable};
use crate::zone::days;

/// Spotify gives no more at a time.
const FOLLOWED: usize = 50;

#[derive(Clone, PartialEq, Debug)]
pub struct Show {
    /// `spotify:show:38bS44xjbVVZ3No3ByF1dJ`
    pub uri: String,
    pub title: String,
    pub cover: String,
    pub latest: Episode,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Episode {
    pub uri: String,
    pub title: String,
    /// Days since 1970, or 0 if it doesn't say.
    pub date: u32,
    pub minutes: u16,
}

impl Show {
    pub fn id(&self) -> u32 {
        super::number(&self.uri)
    }
}

impl Episode {
    pub fn id(&self) -> u32 {
        super::number(&self.uri)
    }

    pub(super) fn playable(&self) -> Playable {
        Playable { kind: Kind::Episode, uri: self.uri.clone(), title: self.title.clone() }
    }
}

/// Someone's shows, without what's on them.
pub fn followed(answer: &str) -> Vec<Show> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    json::items(all)
        .filter_map(|item| {
            let show = json::own(item, "show")?;
            let own = |name| json::own(show, name).and_then(json::plain);
            let uri = own("uri").filter(|u| u.starts_with("spotify:show:"))?;
            let latest = Episode { uri: String::new(), title: String::new(), date: 0, minutes: 0 };
            Some(Show { uri, title: own("name")?, cover: cover(show), latest })
        })
        .collect()
}

/// The newest first, without those that can't be played here.
pub fn episodes(answer: &str) -> Vec<Episode> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    json::items(all)
        .filter_map(|item| {
            let own = |name| json::own(item, name).and_then(json::plain);
            if json::own(item, "is_playable").is_some_and(|v| v.trim_start().starts_with("false")) {
                return None;
            }
            let ms = json::number(item, "duration_ms").unwrap_or(0.0);
            Some(Episode {
                uri: own("uri").filter(|u| u.starts_with("spotify:episode:"))?,
                title: own("name")?,
                date: own("release_date").and_then(|d| date(&d)).unwrap_or(0),
                minutes: (ms / 60_000.0 + 0.5) as u16,
            })
        })
        .collect()
}

/// `2026-12-30`, or only its month or year.
fn date(text: &str) -> Option<u32> {
    let mut parts = text.split('-').map(|n| n.parse::<i32>().ok());
    let year = parts.next()??;
    let mut part = || parts.next().flatten().map_or(1, |n| n.clamp(1, 31) as u8);
    let (month, day) = (part(), part());
    u32::try_from(days(year, month.min(12), day)).ok()
}

async fn on(net: &impl Net, works: &str, show: &str, count: usize) -> Option<Vec<Episode>> {
    let id = show.strip_prefix("spotify:show:")?;
    let answer = ask(net, works, &format!("/shows/{id}/episodes?limit={count}")).await.ok()?;
    Some(episodes(answer.text()))
}

pub(super) async fn follows(net: &impl Net, works: &str) -> Option<Vec<Show>> {
    Some(followed(ask(net, works, &format!("/me/shows?limit={FOLLOWED}")).await.ok()?.text()))
}

/// Finds out what's new on all of them. Whatever has nothing to play is left
/// out, and so are the ones that were silent the longest if there are too many.
pub async fn fresh(net: &impl Net, desk: &Desk, shows: &[Show]) -> Vec<Show> {
    let mut all = Vec::new();
    for some in shows.chunks(COVERS_AT_ONCE) {
        let Some(works) = desk.works() else { break };
        // The very latest can be one that isn't out here.
        let ask = async |i: usize| on(net, &works, &some.get(i)?.uri, 3).await?.into_iter().next();
        let latest = join_array(core::array::from_fn::<_, COVERS_AT_ONCE, _>(ask)).await;
        all.extend(some.iter().zip(latest).filter_map(|(show, latest)| Some(Show { latest: latest?, ..show.clone() })));
    }
    all.sort_by_key(|show| core::cmp::Reverse(show.latest.date));
    all.truncate(MAX_SHOWS);
    all
}

/// Tells what's new, and then what it looks like.
pub(super) async fn look(net: &impl Net, desk: &Desk, shelf: &mut Shelf, followed: &[Show]) {
    let shows = fresh(net, desk, followed).await;
    log::info!("Spotify: {} podcasts, {} with something to play", followed.len(), shows.len());
    // Not an answer, so what was there stays.
    if shows.is_empty() && !followed.is_empty() {
        return;
    }
    desk.with(|d| d.shows = shows.clone());
    tell(News::Shows(shows.clone())).await;
    let wanted: Vec<_> = shows.iter().map(|s| s.cover.as_str()).collect();
    for show in &shows {
        if let Some(image) = shelf.find(&show.cover) {
            tell(Event::ShowCover(show.id(), image)).await;
        }
    }
    let missing: Vec<_> = shows.iter().filter(|s| !s.cover.is_empty() && shelf.find(&s.cover).is_none()).collect();
    for some in missing.chunks(COVERS_AT_ONCE) {
        let load = async |i: usize| load(net, &some.get(i)?.cover, Size::Large).await;
        let jpegs = join_array(core::array::from_fn::<_, COVERS_AT_ONCE, _>(load)).await;
        for (show, jpeg) in some.iter().zip(jpegs) {
            if let Some(image) = jpeg.and_then(|j| shelf.put(&show.cover, &j, &wanted)) {
                tell(Event::ShowCover(show.id(), image)).await;
            }
        }
    }
}

/// Looks up what else is on a show whenever someone wonders.
pub(super) async fn answer(net: &impl Net, desk: &Desk) -> ! {
    loop {
        let id = wondered().await;
        let show = desk.with(|d| d.shows.iter().find(|s| s.id() == id).map(|s| s.uri.clone()));
        let all = match show.zip(desk.works()) {
            Some((show, works)) => Box::pin(on(net, &works, &show, MAX_EPISODES)).await,
            None => None,
        };
        if let Some(all) = &all {
            desk.with(|d| d.episodes = all.clone());
        }
        tell(News::Episodes(id, all)).await;
    }
}
