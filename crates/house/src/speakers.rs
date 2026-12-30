//! The speakers and all that goes with them: what the interface asks of them,
//! everyone's playlists, and the covers of what they play.

use alloc::string::String;
use core::pin::{Pin, pin};

use embassy_futures::join::join3;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};

use crate::Memory;
use crate::covers::Covers;
use crate::link::{ordered, tell};
use crate::net::Net;
use crate::sonos::Sonos;
use crate::spotify::Desk;

pub async fn run<N: Net, M: Memory>(net: &N, memory: M, spotify: &Desk) {
    let wanted = Signal::<NoopRawMutex, String>::new();
    let got = Signal::<NoopRawMutex, _>::new();
    let leafed = Signal::<NoopRawMutex, _>::new();
    let speakers = async {
        let playlist = |id| spotify.start(id);
        let mut sonos = Sonos::new(net, memory, &playlist);
        loop {
            let now = Instant::now().as_millis();
            let due = Timer::after(Duration::from_millis(sonos.due().saturating_sub(now)));
            match select3(ordered(), got.wait(), due).await {
                Either3::First(order) => sonos.perform(order, Instant::now().as_millis()).await,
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
    let covers = Covers::new(net, spotify);
    let playing = async {
        let mut url = wanted.wait().await;
        loop {
            let picture = unless(pin!(covers.playing(&url)), &url, &wanted).await;
            let shown = match picture {
                Ok(Some(picture)) => {
                    got.signal((url.clone(), picture));
                    true
                }
                Ok(None) => false,
                Err(next) => {
                    url = next;
                    continue;
                }
            };
            let mut next = wanted.wait().await;
            // One that can't be shown isn't worth another try each second.
            while !shown && next == url {
                next = wanted.wait().await;
            }
            url = next;
        }
    };
    let lined_up = async {
        loop {
            let songs = leafed.wait().await;
            covers.show(&songs, || leafed.signaled()).await;
        }
    };
    join3(speakers, playing, lined_up).await;
}

/// What comes of `work` for `url`, or what's `wanted` instead by now.
async fn unless<T>(
    mut work: Pin<&mut impl Future<Output = T>>,
    url: &str,
    wanted: &Signal<NoopRawMutex, String>,
) -> Result<T, String> {
    loop {
        match select(work.as_mut(), wanted.wait()).await {
            Either::First(done) => return Ok(done),
            // It's asked for each second until it's there.
            Either::Second(same) if same == url => {}
            Either::Second(next) => return Err(next),
        }
    }
}
