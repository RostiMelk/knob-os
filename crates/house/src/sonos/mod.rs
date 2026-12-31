//! Sonos speakers, over the interface every one of them has had since the
//! first: SOAP on port 1400. Nothing here needs an account.

mod engine;
mod household;
mod track;
mod unfinished;

pub use engine::Sonos;
pub use household::{Member, parse as household};
pub use track::{Now, station_uri};
pub use unfinished::Part;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::SocketAddrV4;

use embassy_time::Duration;

use crate::net::{Ask, Net, Trouble};
use crate::xml;

const PORT: u16 = 1400;

/// Something of Spotify's a speaker can put in its queue.
#[derive(Clone, PartialEq, Debug)]
pub struct Playable {
    pub kind: Kind,
    pub uri: String,
    pub title: String,
    /// The show, of an episode.
    pub by: String,
    /// How many songs on it to skip at the start.
    pub first: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// The songs someone liked, of the account the speakers have.
    Liked,
    Playlist,
    Album,
    /// Of a podcast.
    Episode,
}

/// The `uri` of those.
pub const LIKED: &str = "your_songs";

/// Songs that are lined up, by where the speaker has their covers.
pub struct Leafed {
    /// Places in the queue: of the first one, and of what they look at.
    pub first: usize,
    pub around: usize,
    pub covers: Vec<String>,
}

/// Something a speaker does, and where to ask.
struct Service {
    name: &'static str,
    path: &'static str,
}

const TRANSPORT: Service = Service { name: "AVTransport", path: "/MediaRenderer/AVTransport/Control" };
const VOLUME: Service =
    Service { name: "GroupRenderingControl", path: "/MediaRenderer/GroupRenderingControl/Control" };
const CONTENT: Service = Service { name: "ContentDirectory", path: "/MediaServer/ContentDirectory/Control" };
const TOPOLOGY: Service = Service { name: "ZoneGroupTopology", path: "/ZoneGroupTopology/Control" };

/// Speakers answer at once, or won't at all.
const SOON: Duration = Duration::from_secs(4);

async fn call(
    net: &impl Net,
    at: SocketAddrV4,
    service: &Service,
    action: &str,
    with: &str,
    wait: Duration,
) -> Result<String, Trouble> {
    let Service { name, path } = service;
    let url = format!("http://{at}{path}");
    let kind = format!("\"urn:schemas-upnp-org:service:{name}:1#{action}\"");
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"urn:schemas-upnp-org:service:{name}:1\"><InstanceID>0</InstanceID>{with}</u:{action}>\
         </s:Body></s:Envelope>"
    );
    let answer = net
        .fetch(&Ask {
            method: "POST",
            headers: &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &kind)],
            body: body.as_bytes(),
            // Large households with stereo pairs and home theaters pass 16 KB.
            limit: 64 * 1024,
            wait,
            ..Ask::get(&url)
        })
        .await?;
    if !answer.ok() {
        return Err(Trouble::Refused);
    }
    String::from_utf8(answer.body).map_err(|_| Trouble::Garbled)
}

fn field(answer: &str, tag: &str) -> String {
    xml::text(answer, tag).map(xml::unescape).unwrap_or_default()
}
