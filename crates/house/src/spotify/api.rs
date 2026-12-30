//! How to ask Spotify, and what to make of its answers.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use embassy_time::Duration;
use sha2::{Digest, Sha256};

use super::desk::{Desk, RETURN};
use super::{List, kind};
use crate::art::Size;
use crate::form::escape;
use crate::json;
use crate::net::{Answer, Ask, Net, Trouble};
use crate::sonos::Kind;
use crate::zone::days;

/// What the knob asks people for. The last is where their podcasts are.
pub(super) const MAY: [&str; 4] = ["playlist-read-private", "playlist-read-collaborative", "user-read-recently-played", "user-library-read"];
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const API: &str = "https://api.spotify.com/v1";
const WAIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failed {
    /// They took back what they allowed, or the knob asks for more by now.
    Gone,
    /// The app's owner hasn't added them.
    Uninvited,
    Later,
}

/// Where someone lets us in. `state` comes back as it is, and that's how the
/// page on the web knows which knob it was.
pub(super) fn authorize(app: &str, secret: &str, us: Ipv4Addr) -> String {
    format!(
        "https://accounts.spotify.com/authorize?client_id={app}&response_type=code&redirect_uri={}&scope={}\
         &code_challenge_method=S256&code_challenge={}&state={us}&show_dialog=true",
        escape(RETURN),
        MAY.join("%20"),
        challenge(secret)
    )
}

/// Shows that we have the secret, without showing it.
pub fn challenge(secret: &str) -> String {
    letters(&Sha256::digest(secret.as_bytes()))
}

/// Base 64, the kind that can be in an address.
pub(super) fn letters(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for some in bytes.chunks(3) {
        let n = some.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - some.len()));
        (0..=some.len()).for_each(|i| out.push(ALL[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

/// Trades something for a token.
pub(super) async fn trade(net: &impl Net, body: &str) -> Result<Answer, Trouble> {
    let headers = &[("Content-Type", "application/x-www-form-urlencoded")];
    net.fetch(&Ask { method: "POST", headers, body: body.as_bytes(), wait: WAIT, ..Ask::get(TOKEN) }).await
}

pub(super) async fn ask(net: &impl Net, token: &str, path: &str) -> Result<Answer, Failed> {
    let key = format!("Bearer {token}");
    let url = format!("{API}{path}");
    checked(net.fetch(&Ask { headers: &[("Authorization", &key)], limit: 512 * 1024, wait: WAIT, ..Ask::get(&url) }).await)
}

pub(super) fn checked(answer: Result<Answer, Trouble>) -> Result<Answer, Failed> {
    let answer = answer.map_err(|_| Failed::Later)?;
    match answer.status {
        200..300 => Ok(answer),
        // Any other complaint isn't about them, and could be over soon.
        400 if json::text(answer.text(), "error").as_deref() == Some("invalid_grant") => Err(Failed::Gone),
        403 => Err(Failed::Uninvited),
        _ => Err(Failed::Later),
    }
}

/// What someone copied from Spotify's Share menu, as Spotify itself calls it.
pub fn shared(text: &str) -> Option<String> {
    let rest = text.split_once("open.spotify.com/")?.1;
    let mut parts = rest.split(['/', '?', '#', ' ']).skip_while(|p| p.starts_with("intl-"));
    let kind = parts.next().filter(|k| ["playlist", "album"].contains(k))?;
    let id = parts.next().filter(|id| id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()))?;
    Some(format!("spotify:{kind}:{id}"))
}

/// Title and picture, as anyone gets to know them, also of playlists Spotify
/// keeps from apps.
pub(super) async fn look_up(net: &impl Net, uri: &str) -> Option<(String, String)> {
    let url = format!("https://open.spotify.com/oembed?url={uri}");
    let answer = net.fetch(&Ask { wait: WAIT, ..Ask::get(&url) }).await.ok().filter(Answer::ok)?;
    let title = json::text(answer.text(), "title")?;
    Some((title, json::text(answer.text(), "thumbnail_url").unwrap_or_default()))
}

impl Desk {
    /// Whether it takes one question to find the pictures of many songs.
    pub fn knows_many(&self) -> bool {
        self.works().is_some()
    }

    /// Of tracks, by their ids, where their pictures are.
    pub async fn pictures(&self, net: &impl Net, tracks: &[&str]) -> Vec<(String, String)> {
        let mut all = Vec::new();
        let mut found = |track: &str, picture: String| {
            if !picture.is_empty() {
                all.push((track.into(), picture));
            }
        };
        if let Some(works) = self.works()
            && let Ok(answer) = ask(net, &works, &format!("/tracks?market=from_token&ids={}", tracks.join(","))).await
        {
            // In the order they were asked for, also those with another id here.
            for (track, about) in tracks.iter().zip(json::own(answer.text(), "tracks").map(json::items).into_iter().flatten()) {
                found(track, json::own(about, "album").map(cover).unwrap_or_default());
            }
            return all;
        }
        for track in tracks {
            found(track, look_up(net, &format!("spotify:track:{track}")).await.unwrap_or_default().1);
        }
        all
    }
}

/// The JPEG of a cover, wherever it is.
pub async fn load(net: &impl Net, url: &str, size: Size) -> Option<Vec<u8>> {
    get(net, &lighter(url, size)).await
}

pub(super) async fn get(net: &impl Net, url: &str) -> Option<Vec<u8>> {
    let answer = net.fetch(&Ask { limit: 1024 * 1024, wait: WAIT, ..Ask::get(url) }).await.ok().filter(Answer::ok)?;
    Some(answer.body)
}

/// Whoever it was that signed in.
pub(super) struct Me {
    pub id: String,
    /// The first one, which is enough at home.
    pub name: String,
    pub picture: String,
}

pub(super) async fn me(net: &impl Net, token: &str) -> Result<Me, Failed> {
    let answer = ask(net, token, "/me").await?;
    let own = |name| json::own(answer.text(), name).and_then(json::plain);
    let id = own("id").ok_or(Failed::Later)?;
    let name = own("display_name").filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
    Ok(Me { name: name.split(' ').next().unwrap_or(&name).into(), picture: cover(answer.text()), id })
}

/// Where to get the same picture with less to download and decode, and
/// without a secret handshake for something that isn't secret: that takes five
/// times as long as the picture.
fn lighter(url: &str, size: Size) -> String {
    // What Spotify calls an album's cover starts with how large it is.
    const ALBUM: &str = "/image/ab67616d0000";
    let Some((host, path)) = url.strip_prefix("https://").or(url.strip_prefix("http://")).and_then(|u| u.split_at_checked(u.find('/')?)) else {
        return url.into();
    };
    if !(host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com")) {
        return url.into();
    }
    let side = if size == Size::Small { "4851" } else { "1e02" };
    match path.strip_prefix(ALBUM).and_then(|rest| rest.get(4..)) {
        Some(id) => format!("http://{host}{ALBUM}{side}{id}"),
        None => format!("http://{host}{path}"),
    }
}

/// From what Spotify says of someone's playlists.
pub fn parse(answer: &str) -> Vec<List> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    json::items(all)
        .filter_map(|item| {
            let own = |name| json::own(item, name).and_then(json::plain);
            let uri = own("uri").filter(|u| u.starts_with("spotify:playlist:"))?;
            Some(List { kind: Kind::Playlist, title: own("name")?, uri, about: String::new(), cover: cover(item), whose: 0 })
        })
        .collect()
}

/// From what it says of the songs they heard last: where those were played
/// from, and when, the latest first. Playlists don't come with a name.
pub(super) fn recent(answer: &str) -> Vec<(i64, List)> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    let mut out = Vec::<(i64, List)>::new();
    for item in json::items(all) {
        let Some(uri) = json::own(item, "context").and_then(|c| json::own(c, "uri")).and_then(json::plain) else { continue };
        if out.iter().any(|(_, l)| l.uri == uri) {
            continue;
        }
        let kind = kind(&uri);
        let mut list = List { kind, title: String::new(), about: String::new(), uri, cover: String::new(), whose: 0 };
        if kind == Kind::Album {
            let album = json::own(item, "track").and_then(|t| json::own(t, "album"));
            let Some(album) = album.filter(|_| list.uri.starts_with("spotify:album:")) else { continue };
            list.title = json::own(album, "name").and_then(json::plain).unwrap_or_default();
            list.cover = cover(album);
        }
        out.push((json::own(item, "played_at").and_then(json::plain).and_then(|t| moment(&t)).unwrap_or(0), list));
    }
    out
}

/// `2026-12-30T18:04:59.123Z`, in seconds since 1970.
fn moment(text: &str) -> Option<i64> {
    let part = |range: core::ops::Range<usize>| text.get(range)?.parse::<u8>().ok();
    let day = days(text.get(..4)?.parse().ok()?, part(5..7)?, part(8..10)?);
    Some(((day * 24 + part(11..13)? as i64) * 60 + part(14..16)? as i64) * 60 + part(17..19)? as i64)
}

/// The smallest that isn't smaller than it's drawn. They come from large to
/// small, and not all of them say how large.
pub(super) fn cover(of: &str) -> String {
    let covers = json::own(of, "images").map(|i| json::items(i).collect::<Vec<_>>()).unwrap_or_default();
    let large = |i: &&&str| json::number(i, "width").is_none_or(|w| w >= crate::art::SIZE as f64);
    covers.iter().rev().find(large).and_then(|i| json::text(i, "url")).unwrap_or_default()
}
