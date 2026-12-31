//! What a speaker says it plays.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::SocketAddrV4;

use shell::{Source, Station};

use super::field;
use crate::sounds::Piece;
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
    pub title: String,
    pub by: String,
    /// Where its picture is, if anywhere.
    pub art: String,
    /// Whether anything says what it is. Without that the title is where it
    /// comes from.
    pub known: bool,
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

/// Which episode that is, as Spotify has it.
pub fn episode(uri: &str) -> Option<String> {
    let (_, rest) = uri.split_once("spotify%3aepisode%3a").or_else(|| uri.split_once("spotify:episode:"))?;
    Some(format!("spotify:episode:{}", rest.split(['?', '&']).next()?))
}

/// Where sound comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origin {
    Nothing,
    Spotify,
    Radio,
    Tv,
    LineIn,
    /// A service or device by its name.
    Named(&'static str),
}

impl Origin {
    /// By the numbers Sonos gives music services (`...?sid=204&flags=...`) and
    /// the schemes it uses.
    fn of(uri: &str) -> Origin {
        if let Some(session) = uri.strip_prefix("x-sonos-vli:") {
            return match session.split_once(',').map_or("", |(_, kind)| kind.split(':').next().unwrap_or("")) {
                "spotify" => Origin::Spotify,
                "airplay" => Origin::Named("AirPlay"),
                _ => Origin::Named("Music"),
            };
        }
        let service = uri.split(['?', '&']).find_map(|part| part.strip_prefix("sid=")?.parse().ok()).unwrap_or(0);
        match (service, uri.split(':').next().unwrap_or("")) {
            (2, _) => Origin::Named("Deezer"),
            (9 | 12, _) => Origin::Spotify,
            (31, _) => Origin::Named("Qobuz"),
            (160, _) => Origin::Named("SoundCloud"),
            (174, _) => Origin::Named("TIDAL"),
            (201, _) => Origin::Named("Amazon Music"),
            (204, _) => Origin::Named("Apple Music"),
            (212, _) => Origin::Named("Plex"),
            (239, _) => Origin::Named("Audible"),
            (254 | 333, _) => Origin::Named("TuneIn"),
            (284, _) => Origin::Named("YouTube Music"),
            (303, _) => Origin::Named("Sonos Radio"),
            (_, "") => Origin::Nothing,
            (_, "x-sonos-htastream") => Origin::Tv,
            (_, "x-rincon-stream") => Origin::LineIn,
            (_, "x-sonos-spotify") => Origin::Spotify,
            (_, "x-rincon-mp3radio" | "x-sonosapi-stream" | "x-sonosapi-radio" | "x-sonosapi-hls" | "aac" | "hls-radio") => Origin::Radio,
            (_, "x-file-cifs") => Origin::Named("Music library"),
            _ => Origin::Named("Music"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Origin::Nothing => "",
            Origin::Spotify => "Spotify",
            Origin::Radio => "Radio",
            Origin::Tv => "TV",
            Origin::LineIn => "Line-in",
            Origin::Named(name) => name,
        }
    }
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
            title: String::new(),
            by: String::new(),
            art: String::new(),
            known: false,
        };
        if let Some(i) = station(&uri, stations) {
            now.source = Source::Station(i);
            now.title = stations[i].name.into();
            now.known = true;
            return now;
        }
        if let Some(piece) = Piece::parse(&uri) {
            now.source = Source::Sound(piece.sound);
            now.title = piece.sound.name().into();
            now.known = true;
            return now;
        }
        let from = Origin::of(&uri);
        now.source = match from {
            Origin::Nothing => return now,
            Origin::Spotify if episode(&uri).is_some() => Source::Podcast,
            Origin::Spotify => Source::Spotify,
            _ => Source::Other,
        };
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
        now.known = !(now.title.is_empty() && now.by.is_empty());
        if !now.known {
            now.title = from.name().into();
            // These never say anything about themselves.
            now.known = matches!(from, Origin::Tv | Origin::LineIn | Origin::Radio);
        }
        now
    }
}
