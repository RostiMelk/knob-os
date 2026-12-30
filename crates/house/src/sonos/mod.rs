//! Sonos speakers, over the interface every one of them has had since the
//! first: SOAP on port 1400. Nothing here needs an account.

mod engine;
mod household;
mod track;

use engine::Leafed;
pub use engine::Sonos;
pub use household::{Member, parse as household};
pub use track::{Now, Player, songs, station_uri};

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_futures::join::{join_array, join3};
use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use shell::Action;
use shell::assets::Station;

use crate::art::{Album, Sleeves, lighter};
use crate::link::{News, asked, tell};
use crate::net::{Ask, Net, Trouble};
use crate::{Memory, spotify, xml};

pub const PORT: u16 = 1400;

/// Something a speaker does, and where to ask.
pub struct Service {
    name: &'static str,
    path: &'static str,
}

pub const TRANSPORT: Service = Service { name: "AVTransport", path: "/MediaRenderer/AVTransport/Control" };
pub const VOLUME: Service =
    Service { name: "GroupRenderingControl", path: "/MediaRenderer/GroupRenderingControl/Control" };
pub const CONTENT: Service = Service { name: "ContentDirectory", path: "/MediaServer/ContentDirectory/Control" };
pub const TOPOLOGY: Service = Service { name: "ZoneGroupTopology", path: "/ZoneGroupTopology/Control" };

/// Has a speaker do something. The answer is XML.
pub async fn call(
    net: &impl Net,
    at: SocketAddrV4,
    service: &Service,
    action: &str,
    with: &str,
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
            // It looks up all that's on a playlist before it answers.
            wait: Duration::from_secs(if action == "AddURIToQueue" { 15 } else { 4 }),
            ..Ask::get(&url)
        })
        .await?;
    // It answers 500 to what it can't do right now.
    if !answer.ok() {
        return Err(Trouble::Garbled);
    }
    String::from_utf8(answer.body).map_err(|_| Trouble::Garbled)
}

fn field(answer: &str, tag: &str) -> String {
    xml::text(answer, tag).map(xml::unescape).unwrap_or_default()
}

/// Everything about the speakers, for as long as the knob is on.
pub async fn run<N: Net, M: Memory>(
    net: &N,
    memory: M,
    stations: &'static [Station],
    chime: fn(Ipv4Addr) -> String,
) {
    let wanted = Signal::<NoopRawMutex, String>::new();
    let got = Signal::<NoopRawMutex, _>::new();
    let leafed = Signal::<NoopRawMutex, _>::new();
    let speakers = async {
        let mut sonos = Sonos::new(net, memory, stations, chime);
        loop {
            let now = Instant::now().as_millis();
            let due = Timer::after(Duration::from_millis(sonos.due().saturating_sub(now)));
            match select3(asked(), got.wait(), due).await {
                Either3::First(Action::PlayList(i)) => {
                    if let Some(list) = spotify::start(i as usize) {
                        sonos.play_list(&list, Instant::now().as_millis()).await;
                    }
                }
                Either3::First(action) => sonos.perform(action, Instant::now().as_millis()).await,
                Either3::Second((url, picture)) => sonos.got(url, picture),
                Either3::Third(()) => {}
            }
            sonos.tick(Instant::now().as_millis()).await;
            for news in sonos.news() {
                tell(news).await;
            }
            if let Some(url) = sonos.wanted() {
                wanted.signal(url);
            }
            if let Some(covers) = sonos.covers() {
                leafed.signal(covers);
            }
        }
    };
    // Beside the rest, so a slow picture holds nothing up.
    let pictures = async {
        let mut album = Album::default();
        // One that can't be shown isn't worth another try each second.
        let mut hopeless = String::new();
        loop {
            let url = wanted.wait().await;
            if url == hopeless {
                continue;
            }
            let mut picture = album.find(&url);
            if picture.is_none() {
                let light = lighter(&url);
                let ask = Ask { limit: 1024 * 1024, ..Ask::get(&light) };
                match net.fetch(&ask).await {
                    Ok(answer) if answer.ok() => picture = album.add(&url, &answer.body),
                    _ => {}
                }
            }
            match picture {
                Some(picture) => got.signal((url, picture)),
                None => hopeless = url,
            }
        }
    };
    let sleeves = async {
        let mut all = Sleeves::default();
        loop {
            let songs = leafed.wait().await;
            show(net, &mut all, &songs, || leafed.signaled()).await;
        }
    };
    join3(speakers, pictures, sleeves).await;
}

/// Tells the covers of songs, the nearest first. That's a few seconds' work,
/// unless someone has `moved_on`.
async fn show(net: &impl Net, all: &mut Sleeves, songs: &Leafed, moved_on: impl Fn() -> bool) {
    let Leafed { first, around, covers: urls } = songs;
    let mut order: Vec<usize> = (0..urls.len()).collect();
    order.sort_by_key(|i| (first + i).abs_diff(*around));
    let mut left: Vec<&String> = Vec::new();
    for i in order {
        if !urls[i].is_empty() && !left.contains(&&urls[i]) {
            left.push(&urls[i]);
        }
    }
    let tell_all = async |url: &String, cover| {
        for (i, _) in urls.iter().enumerate().filter(|(_, u)| *u == url) {
            tell(News::SongCover(first + i, cover)).await;
        }
    };
    let mut missing = Vec::new();
    for url in left {
        match all.find(url) {
            Some(cover) => tell_all(url, cover).await,
            None => missing.push(url),
        }
    }
    // A speaker takes most of the time to find them, so it's asked for a few
    // at once.
    for some in missing.chunks(3) {
        if moved_on() {
            return;
        }
        let answers = join_array([0, 1, 2].map(async |i| {
            let light = lighter(some.get(i)?);
            net.fetch(&Ask { limit: 1024 * 1024, ..Ask::get(&light) }).await.ok().filter(|a| a.ok())
        }))
        .await;
        for (url, answer) in some.iter().zip(answers) {
            if let Some(cover) = answer.and_then(|a| all.put(url, &a.body, urls)) {
                tell_all(url, cover).await;
            }
        }
    }
}
