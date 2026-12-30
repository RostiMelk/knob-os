//! What a speaker says it plays.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::net::SocketAddrV4;

use shell::assets::Station;
use shell::services::Source;

use super::field;
use crate::xml;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Player {
    Stopped,
    Playing,
    Paused,
    /// Between two of the others, or buffering.
    Changing,
}

impl Player {
    pub fn parse(answer: &str) -> Option<Player> {
        Some(match xml::text(answer, "CurrentTransportState")? {
            "PLAYING" => Player::Playing,
            "PAUSED_PLAYBACK" => Player::Paused,
            "TRANSITIONING" => Player::Changing,
            _ => Player::Stopped,
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Now {
    pub source: Source,
    /// The service or device, for people.
    pub from: &'static str,
    pub title: String,
    pub by: String,
    /// Where its picture is, if anywhere.
    pub art: String,
    /// Seconds, 0 for live.
    pub length: u32,
}

/// What to give a speaker to play a stream.
pub fn station_uri(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        format!("x-rincon-mp3radio://{}", bare(url))
    } else {
        url.into()
    }
}

/// Once it has played, a speaker reports a stream with the scheme it came with
/// inside its own: `x-rincon-mp3radio://http://host/path`. This takes them all
/// off.
fn bare(mut url: &str) -> &str {
    while let Some((scheme, rest)) = url.split_once("://") {
        if scheme.contains('/') {
            break;
        }
        url = rest;
    }
    url
}

fn station(uri: &str, stations: &[Station]) -> Option<usize> {
    uri.contains("://").then(|| stations.iter().position(|s| bare(s.url) == bare(uri)))?
}

/// Where sound comes from, by the numbers Sonos gives music services
/// (`...?sid=204&flags=...`) and the schemes it uses.
fn origin(uri: &str) -> &'static str {
    if let Some(session) = uri.strip_prefix("x-sonos-vli:") {
        return match session.split_once(',').map_or("", |(_, kind)| kind.split(':').next().unwrap_or("")) {
            "spotify" => "Spotify",
            "airplay" => "AirPlay",
            _ => "Music",
        };
    }
    let service = uri.split(['?', '&']).find_map(|part| part.strip_prefix("sid=")?.parse().ok()).unwrap_or(0);
    let named = match service {
        2 => "Deezer",
        9 | 12 => "Spotify",
        31 => "Qobuz",
        160 => "SoundCloud",
        174 => "TIDAL",
        201 => "Amazon Music",
        204 => "Apple Music",
        212 => "Plex",
        239 => "Audible",
        254 | 333 => "TuneIn",
        284 => "YouTube Music",
        303 => "Sonos Radio",
        _ => "",
    };
    if !named.is_empty() {
        return named;
    }
    match uri.split(':').next().unwrap_or("") {
        "" => "",
        "x-sonos-htastream" => "TV",
        "x-rincon-stream" => "Line-in",
        "x-sonos-spotify" => "Spotify",
        "x-rincon-mp3radio" | "x-sonosapi-stream" | "x-sonosapi-radio" | "x-sonosapi-hls" | "aac" | "hls-radio" => {
            "Radio"
        }
        "x-file-cifs" => "Music library",
        _ => "Music",
    }
}

/// `0:03:46`
fn seconds(time: &str) -> Option<u32> {
    time.split(':').try_fold(0, |sum, part| Some(sum * 60 + part.split('.').next()?.parse::<u32>().ok()?))
}

/// Radio puts `TYPE=SNG|TITLE x|ARTIST y` here, or `Artist - Title`.
fn on_air(stream: &str) -> Option<(&str, &str)> {
    let part = |name| stream.split('|').find_map(|p| p.trim().strip_prefix(name));
    if let Some(by) = part("ARTIST ") {
        return Some((by, part("TITLE ").unwrap_or("")));
    }
    stream.split_once(" - ")
}

/// Title and artist of each song in the answer to `Browse`, and where its
/// picture is.
pub fn songs(answer: &str, at: SocketAddrV4) -> Vec<(String, String, String)> {
    let all = field(answer, "Result");
    (all.split("<item ").skip(1))
        .map(|song| (field(song, "dc:title"), field(song, "dc:creator"), picture(song, at)))
        .collect()
}

fn picture(about: &str, at: SocketAddrV4) -> String {
    let art = field(about, "upnp:albumArtURI");
    if art.starts_with('/') { format!("http://{at}{art}") } else { art }
}

impl Now {
    /// From the answer to `GetPositionInfo`.
    pub fn parse(answer: &str, at: SocketAddrV4, stations: &[Station]) -> Now {
        let uri = field(answer, "TrackURI");
        let mut now = Now {
            source: Source::Nothing,
            from: origin(&uri),
            title: String::new(),
            by: String::new(),
            art: String::new(),
            length: 0,
        };
        if let Some(i) = station(&uri, stations) {
            now.source = Source::Station(i);
            now.title = stations[i].name.into();
            return now;
        }
        let from = now.from;
        if from.is_empty() {
            return now;
        }
        now.source = if from == "Spotify" { Source::Spotify } else { Source::Other };
        // A document inside the answer, with texts escaped once more.
        let about = field(answer, "TrackMetaData");
        now.title = field(&about, "dc:title");
        // Some streams have no name, and Sonos gives their address.
        if now.title.contains("://") || now.title.contains(".m3u8") {
            now.title.clear();
        }
        now.by = field(&about, "dc:creator");
        if now.by.is_empty()
            && let Some((by, title)) = on_air(&field(&about, "r:streamContent"))
        {
            now.by = by.trim().into();
            if now.title.is_empty() || !title.is_empty() {
                now.title = title.trim().into();
            }
        }
        now.art = picture(&about, at);
        now.length = seconds(&field(answer, "TrackDuration")).unwrap_or(0);
        // A TV says nothing about itself.
        if now.title.is_empty() && now.by.is_empty() && matches!(from, "TV" | "Line-in" | "Radio") {
            now.title = from.to_string();
        }
        now
    }

    /// Whether there's something to tell.
    pub fn known(&self) -> bool {
        self.source != Source::Nothing && !(self.title.is_empty() && self.by.is_empty())
    }
}
