//! The speakers and all that goes with them: what the interface asks of them,
//! everyone's playlists, and the covers of what they play.

use alloc::string::String;

use embassy_futures::join::join3;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use shell::Station;

use crate::Memory;
use crate::boxed::boxed;
use crate::covers::Covers;
use crate::link::{ordered, outdated, tell};
use crate::net::{Net, Patient};
use crate::sonos::Sonos;
use crate::spotify::Desk;

pub async fn run<N: Net, M: Memory>(net: &N, memory: M, spotify: &Desk, stations: &'static [Station]) {
    let wanted = Signal::<NoopRawMutex, String>::new();
    let got = Signal::<NoopRawMutex, _>::new();
    let leafed = Signal::<NoopRawMutex, _>::new();
    let speakers = boxed(|| async {
        let playlist = |id| spotify.start(id);
        let mut sonos = Sonos::new(net, memory, &playlist, stations);
        loop {
            let now = Instant::now().as_millis();
            let due = Timer::after(Duration::from_millis(sonos.due().saturating_sub(now)));
            match select3(ordered(), got.wait(), due).await {
                Either3::First(order) => sonos.perform(order, Instant::now().as_millis()).await,
                Either3::Second((url, picture)) => sonos.got(url, picture),
                Either3::Third(()) => {}
            }
            for news in sonos.news() {
                tell(news).await;
            }
            sonos.tick(Instant::now().as_millis()).await;
            for news in sonos.news() {
                if !outdated(&news) {
                    tell(news).await;
                }
            }
            if let Some(url) = sonos.wanted() {
                wanted.signal(url);
            }
            if let Some(covers) = sonos.covers() {
                leafed.signal(covers);
            }
        }
    });
    // Beside the rest, so a slow picture holds nothing up.
    let net = Patient(net);
    let covers = Covers::new(&net, spotify);
    let playing = boxed(|| async {
        let mut url = wanted.wait().await;
        loop {
            url = match select(covers.playing(&url), wanted.wait()).await {
                Either::First(picture) => {
                    if let Some(picture) = picture {
                        got.signal((url, picture));
                    }
                    wanted.wait().await
                }
                Either::Second(next) => next,
            };
        }
    });
    let lined_up = boxed(|| async {
        loop {
            let songs = leafed.wait().await;
            covers.show(&songs, || leafed.signaled()).await;
        }
    });
    join3(speakers, playing, lined_up).await;
}
