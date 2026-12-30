//! The covers of songs, for as little waiting as can be.
//!
//! A speaker hands out covers of 640x640, and takes seconds for one. Spotify
//! has the same in smaller, once it's clear which picture belongs to a song.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_futures::join::join_array;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::mutex::Mutex;
use shell::gfx::Image;
use shell::services::Cover;

use crate::art::{Size, Sleeves, lighter};
use crate::link::{News, tell};
use crate::net::{Ask, Net};
use crate::spotify;

/// How many song's pictures to remember the address of.
const KNOWN: usize = 300;
/// As many at once as doesn't slow each of them down.
const AT_ONCE: usize = 4;
/// Songs someone could go to next, and so should find in large.
const NEAR: usize = 4;

/// Songs that are lined up, by where the speaker has their covers.
pub struct Leafed {
    /// Places in the queue: of the first one, and of what they look at.
    pub first: usize,
    pub around: usize,
    pub covers: Vec<String>,
}

pub struct Covers<'a, N> {
    net: &'a N,
    all: RefCell<Sleeves>,
    /// Of a track, where its picture is.
    known: RefCell<Vec<(String, String)>>,
    /// Held while asking, so two who want the same don't both ask.
    asking: Mutex<NoopRawMutex, ()>,
}

impl<'a, N: Net> Covers<'a, N> {
    pub fn new(net: &'a N) -> Self {
        Covers { net, all: Default::default(), known: Default::default(), asking: Mutex::new(()) }
    }

    /// The cover of what plays.
    pub async fn playing(&self, url: &str) -> Option<Image> {
        self.look_up(&[url]).await;
        let address = self.address(url);
        self.all.borrow_mut().keep(&address);
        self.get(&address, Size::Large).await
    }

    /// Tells the covers of songs, the nearest first, unless someone has
    /// `moved_on`.
    pub async fn show(&self, songs: &Leafed, moved_on: impl Fn() -> bool) {
        let Leafed { first, around, covers } = songs;
        let mut order: Vec<_> = (0..covers.len()).filter(|&i| !covers[i].is_empty()).collect();
        order.sort_by_key(|i| (first + i).abs_diff(*around));
        // Signed in, it's one question for all of them.
        let together = if spotify::signed_in() { order.len() } else { 1 };
        for some in order.chunks(together.max(1)) {
            if moved_on() {
                return;
            }
            let urls: Vec<_> = some.iter().map(|&i| covers[i].as_str()).collect();
            self.look_up(&urls).await;
            for some in self.pictures(&urls).chunks(AT_ONCE) {
                if moved_on() {
                    return;
                }
                join_array([0, 1, 2, 3].map(async |i| {
                    let address = some.get(i)?;
                    self.get(address, Size::Small).await?;
                    self.tell(songs, address).await;
                    Some(())
                }))
                .await;
            }
        }
        let near: Vec<_> = order.iter().take(NEAR).map(|&i| covers[i].as_str()).collect();
        for address in self.pictures(&near) {
            if moved_on() {
                return;
            }
            if self.get(&address, Size::Large).await.is_some() {
                self.tell(songs, &address).await;
            }
        }
    }

    async fn tell(&self, songs: &Leafed, address: &str) {
        let find = |size| self.all.borrow_mut().find(address, size);
        let Some(small) = find(Size::Small) else { return };
        let cover = Cover { small, large: find(Size::Large) };
        for (i, _) in songs.covers.iter().enumerate().filter(|(_, url)| self.address(url) == address) {
            tell(News::SongCover(songs.first + i, cover)).await;
        }
    }

    /// Songs of one album have one picture.
    fn pictures(&self, urls: &[&str]) -> Vec<String> {
        let mut all = Vec::new();
        for address in urls.iter().map(|url| self.address(url)) {
            if !all.contains(&address) {
                all.push(address);
            }
        }
        all
    }

    fn address(&self, url: &str) -> String {
        let known = self.known.borrow();
        track(url).and_then(|t| known.iter().find(|(k, _)| k == t)).map_or(url, |(_, address)| address).into()
    }

    async fn look_up(&self, urls: &[&str]) {
        let _one = self.asking.lock().await;
        let mut new: Vec<_> = urls.iter().filter_map(|url| track(url)).collect();
        new.retain(|t| !self.known.borrow().iter().any(|(k, _)| k == t));
        if new.is_empty() {
            return;
        }
        let found = spotify::pictures(self.net, &new).await;
        let mut known = self.known.borrow_mut();
        known.extend(found);
        let over = known.len().saturating_sub(KNOWN);
        known.drain(..over);
    }

    async fn get(&self, address: &str, size: Size) -> Option<Image> {
        if let Some(image) = self.all.borrow_mut().find(address, size) {
            return Some(image);
        }
        let light = lighter(address, size);
        let answer = self.net.fetch(&Ask { limit: 1024 * 1024, ..Ask::get(&light) }).await.ok().filter(|a| a.ok())?;
        let mut all = self.all.borrow_mut();
        all.put(address, &answer.body)?;
        all.find(address, size)
    }
}

/// Which of Spotify's tracks a speaker's address of a cover is about.
fn track(url: &str) -> Option<&str> {
    url.split_once("spotify%253atrack%253a")?.1.split(|c: char| !c.is_ascii_alphanumeric()).next().filter(|t| !t.is_empty())
}
