use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddrV4};

use embassy_futures::block_on;
use embassy_time::Duration;
use house::art::Size;
use house::covers::Covers;
use house::link::Front;
use shell::knob::Host;
use house::net::{Answer, Ask, Net, Trouble};
use house::sonos::Leafed;
use house::spotify::{Desk, load};
use shell::{Event, Listed, Modules, Shell};

const PICTURE: &[u8] = include_bytes!("two-colors.jpg");

/// Knows the covers of tracks that start with `a` and `b`, one for each letter.
#[derive(Default)]
struct Web(RefCell<Vec<String>>);

impl Net for Web {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        self.0.borrow_mut().push(ask.url.into());
        let said = |body: Vec<u8>| Ok(Answer { status: 200, body });
        match ask.url.split_once("spotify:track:") {
            Some((_, track)) if track.starts_with(['a', 'b']) => {
                let picture = format!("https://i.scdn.co/image/ab67616d00001e02{}", &track[..1]);
                said(format!(r#"{{"title":"Song","thumbnail_url":"{picture}"}}"#).into())
            }
            Some(_) => Ok(Answer { status: 404, body: vec![] }),
            None => said(PICTURE.into()),
        }
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        None
    }
}

impl Web {
    fn pictures(&self) -> Vec<String> {
        self.0.take().into_iter().filter(|url| !url.contains("oembed")).collect()
    }
}

fn speaker(track: &str) -> String {
    format!("http://10.0.0.1:1400/getaa?s=1&u=x-sonos-spotify%3aspotify%253atrack%253a{track}%3fsid%3d9")
}

#[test]
fn the_speaker_is_only_asked_for_what_spotify_does_not_know() {
    let web = Web::default();
    let desk = Desk::new();
    let covers = Covers::new(&web, &desk);
    assert!(block_on(covers.playing(&speaker("a1"))).is_some());
    assert_eq!(web.pictures(), ["http://i.scdn.co/image/ab67616d00001e02a"]);
    // Another song of the same album.
    assert!(block_on(covers.playing(&speaker("a2"))).is_some());
    assert!(web.pictures().is_empty());
    assert!(block_on(covers.playing(&speaker("x1"))).is_some());
    assert_eq!(web.pictures(), [speaker("x1")]);
}

#[test]
fn a_list_gets_small_ones_first_and_large_ones_nearby() {
    let web = Web::default();
    let desk = Desk::new();
    let covers = Covers::new(&web, &desk);
    let songs = Leafed { first: 0, around: 0, covers: ["a1", "a2", "b1"].map(speaker).into() };
    block_on(covers.show(&songs, || false));
    let of = |size, album| format!("http://i.scdn.co/image/ab67616d0000{size}{album}");
    // The picture that stands in for a small one here is good for both sizes.
    assert_eq!(web.pictures(), [of("4851", "a"), of("4851", "b")]);
    let mut shell = Shell::new(Modules::ALL);
    let named = |title| Listed { title, about: "" };
    shell.event(Event::Queue { at: 0, of: 3 });
    shell.event(Event::Songs { first: 0, of: 3, songs: &["One", "Two", "Three"].map(named) });
    Front::new().tick(&mut shell, 0);
    for i in 0..3 {
        assert!(shell.services.queue.song(i).unwrap().cover.is_some_and(|c| c.large.is_some()));
    }
}

#[test]
fn asks_for_no_more_than_it_draws() {
    let web = Web::default();
    let album = "https://i.scdn.co/image/ab67616d0000b273abc";
    let elsewhere = "https://example.com/image/ab67616d0000b273abc";
    for (url, size, asked) in [
        (album, Size::Large, "http://i.scdn.co/image/ab67616d00001e02abc"),
        (album, Size::Small, "http://i.scdn.co/image/ab67616d00004851abc"),
        ("https://mosaic.scdn.co/300/ab", Size::Large, "http://mosaic.scdn.co/300/ab"),
        ("https://seed-mix-image.spotifycdn.com/ab", Size::Large, "https://seed-mix-image.spotifycdn.com/ab"),
        (elsewhere, Size::Small, elsewhere),
    ] {
        block_on(load(&web, url, size)).unwrap();
        assert_eq!(web.pictures(), [asked]);
    }
}
