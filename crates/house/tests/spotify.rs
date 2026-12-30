use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Mutex, MutexGuard};

#[allow(dead_code)]
mod common;

use common::Notes;
use house::Memory;
use embassy_futures::block_on;
use embassy_time::Duration;
use house::net::{Answer, Ask, Net, Trouble};
use house::spotify::{self, Failed, Kind, LIKED, Spotify, answer, challenge, parse};

const US: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 200);
const APP: &str = "0123456789abcdef0123456789abcdef";

/// What pages know is the same for every test, as there's one knob.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
    spotify::reset();
    guard
}

/// Knows Ida and Jonas, whose tokens are their names.
#[derive(Default)]
struct Web {
    asked: RefCell<Vec<String>>,
    /// What it answers to a token request instead.
    trouble: RefCell<Option<(u16, &'static str)>>,
    uninvited: RefCell<bool>,
    /// Where the songs Ida heard last were played from, the latest first, and
    /// on which day of December.
    heard: RefCell<Vec<(u8, &'static str)>>,
}

fn lists(of: &str) -> String {
    let one = |n: usize, uri: &str| {
        format!(
            r#"{{"collaborative":false,"images":[{{"height":640,"url":"http://i/{of}{n}/640","width":640}},{{"height":300,"url":"http://i/{of}{n}/300","width":300}},
            {{"height":60,"url":"http://i/{of}{n}/60","width":60}}],"name":"{of} {n}","owner":{{"display_name":"X","uri":"spotify:user:x"}},"type":"playlist","uri":"{uri}"}}"#
        )
    };
    let shared = one(2, "spotify:playlist:shared");
    format!(r#"{{"href":"x","items":[{},{shared}],"total":2}}"#, one(1, &format!("spotify:playlist:{of}")))
}

impl Net for Web {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        assert!(!ask.anyone, "{} has to show who it is", ask.url);
        let body = std::str::from_utf8(ask.body).unwrap();
        if let Some(uri) = ask.url.strip_prefix("https://open.spotify.com/oembed?url=") {
            assert!(ask.headers.is_empty(), "it's for anyone");
            let known = uri == WEEKLY;
            let text = r#"{"html":"<iframe title=\"no\">","title":"Discover Weekly","thumbnail_url":"http://i/weekly"}"#;
            return Ok(Answer { status: if known { 200 } else { 404 }, body: if known { text.into() } else { vec![] } });
        }
        self.asked.borrow_mut().push(format!("{} {body}", ask.url));
        let said = |status, text: String| Ok(Answer { status, body: text.into_bytes() });
        if ask.url.ends_with("/api/token") {
            if let Some((status, text)) = *self.trouble.borrow() {
                return said(status, text.into());
            }
            let who = body.split(['&', '=']).find(|w| w.starts_with("Ida") || w.starts_with("Jonas")).unwrap();
            return said(200, format!(r#"{{"access_token":"{who}","refresh_token":"{who}","expires_in":3600}}"#));
        }
        let who = ask.headers[0].1.strip_prefix("Bearer ").unwrap();
        if *self.uninvited.borrow() {
            return said(403, "User not registered in the Developer Dashboard".into());
        }
        match ask.url.strip_prefix("https://api.spotify.com/v1").unwrap() {
            p if p.starts_with("/me/player/recently-played") => {
                let heard = self.heard.borrow();
                if who != "Ida" || heard.is_empty() {
                    return said(403, "Insufficient client scope".into());
                }
                let items: Vec<_> = heard.iter().map(|(day, uri)| format!(
                    r#"{{"played_at":"2026-12-{day:02}T08:00:00.000Z","track":{{"album":{{"images":[{{"url":"http://i/album","width":300}}],"name":"An album","uri":"x"}},"name":"no"}},"context":{}}}"#,
                    if uri.is_empty() { "null".into() } else { format!(r#"{{"type":"x","uri":"{uri}"}}"#) }
                )).collect();
                said(200, format!(r#"{{"items":[{}]}}"#, items.join(",")))
            }
            p if p.starts_with("/tracks?") => {
                // Another id for the same song here, and one nobody knows.
                let one = r#"{"album":{"artists":[{"id":"no"}],"images":[{"url":"http://i/640","width":640},{"url":"http://i/300","width":300}]},"id":"other"}"#;
                assert!(p.ends_with("ids=one,two,three"));
                said(200, format!(r#"{{"tracks":[{one},null,{}]}}"#, one.replace("i/", "j/")))
            }
            "/me" => said(200, format!(r#"{{"display_name":"{who} Berg","external_urls":{{"id":"no"}},"id":"id-{who}"}}"#)),
            _ => said(200, lists(who)),
        }
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        Some(US)
    }
}

const WEEKLY: &str = "spotify:playlist:37i9dQZEVXcAbc";

/// Without the songs they liked, which always come first.
fn titles(all: &[spotify::List]) -> Vec<String> {
    assert_eq!((all[0].kind, all[0].uri.as_str()), (Kind::Liked, LIKED));
    all[1..].iter().map(|l| format!("{} ({})", l.title, l.about)).collect()
}

#[test]
fn the_secret_is_shown_the_way_spotify_checks_it() {
    // From RFC 7636.
    assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
}

#[test]
fn a_phone_is_led_to_spotify() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = Spotify::new(&net, &notes, || 7);
    let page = |method: &str, path: &str, body: &str| answer(method, path, body, US).unwrap();
    let first = page("GET", "/spotify", "");
    assert!(first.body.contains("dashboard") && first.body.contains("role=\"alert\" hidden"), "it needs an app first");
    assert_eq!(page("POST", "/spotify", "id=%22%3E%3Cscript%3E0123456789").to, "/spotify");
    assert!(page("GET", "/spotify", "").body.contains("role=\"alert\" >"), "that's no id");
    // It has the right shape, but Spotify hasn't heard of it.
    *net.trouble.borrow_mut() = Some((400, r#"{"error":"invalid_client"}"#));
    page("POST", "/spotify", &format!("id=+{APP}+"));
    assert!(page("GET", "/spotify", "").body.contains("Checking"));
    block_on(s.check(APP));
    assert!(page("GET", "/spotify", "").body.contains("role=\"alert\" >"));
    // Now it has.
    *net.trouble.borrow_mut() = Some((400, r#"{"error":"invalid_grant"}"#));
    page("POST", "/spotify", &format!("id={APP}"));
    block_on(s.check(APP));
    let sign_in = page("GET", "/spotify", "");
    for part in [APP, "code_challenge_method=S256", "state=10.0.0.200", "redirect_uri=https%3A%2F%2F", "user-read-recently-played"] {
        assert!(sign_in.body.contains(part), "{part}");
    }
    assert_eq!(answer("GET", "/timer.wav", "", US), None);
    assert_eq!(page("GET", "/callback?error=access_denied", "").status, "400 Bad Request");
}

#[test]
fn a_phone_hears_how_it_went() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = signing_in(&net, &notes);
    let page = |path: &str| answer("GET", path, "", US).unwrap();
    assert_eq!(page("/signed-in").to, "/spotify", "nobody has");
    assert_eq!(page("/callback?code=Ida").to, "/signed-in");
    assert!(page("/signed-in").body.contains("Signing you in"));
    block_on(s.welcome("Ida")).unwrap();
    assert!(page("/signed-in").body.contains("Hi, Ida"));
    *net.uninvited.borrow_mut() = true;
    page("/callback?code=Jonas");
    assert_eq!(block_on(s.welcome("Jonas")), Err(Failed::Uninvited));
    assert!(page("/signed-in").body.contains("User Management"));
}

/// With an app that works.
fn signing_in<'a>(net: &'a Web, notes: &'a Notes) -> Spotify<'a, Web, &'a Notes> {
    notes.set("spotify_app", APP);
    Spotify::new(net, notes, || 7)
}

#[test]
fn one_question_finds_the_covers_of_many_songs() {
    let _alone = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut spotify = signing_in(&net, &notes);
    block_on(spotify.welcome("Ida")).unwrap();
    block_on(spotify.lists()).unwrap();
    let before = net.asked.borrow().len();
    let found = block_on(spotify::pictures(&net, &["one", "two", "three"]));
    assert_eq!(found, [("one", "http://i/300"), ("three", "http://j/300")].map(|(a, b)| (a.into(), b.into())));
    assert_eq!(net.asked.borrow().len(), before + 1);
}

#[test]
fn what_someone_played_lately_comes_first_and_is_forgotten_in_time() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = signing_in(&net, &notes);
    let shared = "spotify:playlist:shared";
    *net.heard.borrow_mut() = vec![
        (2, ""), (2, WEEKLY), (2, "spotify:album:1"), (2, WEEKLY), (2, "spotify:artist:1"), (1, "spotify:playlist:gone"),
        (1, shared), (1, "spotify:user:ida:collection"),
    ];
    block_on(s.welcome("Ida")).unwrap();
    let all = block_on(s.lists()).unwrap();
    let (weekly, album) = ("Discover Weekly (Made for Ida)", "An album (Album · Ida)");
    assert_eq!(titles(&all), [weekly, album, "Ida 2 (Playlist · Ida)", "Ida 1 (Playlist · Ida)"]);
    assert_eq!((all[1].cover.as_str(), all[2].cover.as_str(), all[2].kind), ("http://i/weekly", "http://i/album", Kind::Album));
    // Fifty songs later Spotify doesn't say so any more. The knob still knows.
    drop(s);
    *net.heard.borrow_mut() = vec![(20, shared)];
    let mut s = Spotify::new(&net, &notes, || 7);
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 2 (Playlist · Ida)", weekly, album, "Ida 1 (Playlist · Ida)"]);
    // Signing in once more doesn't lose it, and what's started here counts.
    block_on(s.welcome("Ida")).unwrap();
    s.started(all[2].clone());
    assert_eq!(titles(&block_on(s.lists()).unwrap())[0], album);
    // Four weeks without it is long enough.
    *net.heard.borrow_mut() = vec![(31, shared)];
    let (first, dropped) = (all[2].id(), all[1].id());
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 2 (Playlist · Ida)", album, "Ida 1 (Playlist · Ida)"]);
    // Someone may have tapped one just before.
    assert_eq!([first, dropped, 1].map(|id| spotify::start(id).map(|l| l.title)), [Some("An album".into()), Some("Discover Weekly".into()), None]);
}

#[test]
fn once_there_is_enough_it_s_only_what_was_played() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = signing_in(&net, &notes);
    *net.heard.borrow_mut() = ["1", "2", "3", "4", "5", "6"].map(|n| (2, &*format!("spotify:album:{n}").leak())).to_vec();
    block_on(s.welcome("Ida")).unwrap();
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["An album (Album · Ida)"; 6]);
}

#[test]
fn everyone_at_home_finds_theirs() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = signing_in(&net, &notes);
    block_on(s.welcome("Ida")).unwrap();
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 1 (Playlist · Ida)", "Ida 2 (Playlist · Ida)"]);
    block_on(s.welcome("Jonas")).unwrap();
    // Once more is still the same person.
    block_on(s.welcome("Ida")).unwrap();
    let all = block_on(s.lists()).unwrap();
    assert_eq!(all.len(), 4, "one is in both");
    assert!(all[1..].iter().any(|l| l.title == "Ida 1") && all[1..].iter().any(|l| l.title == "Jonas 1"));
    assert_eq!(all[1].cover, "http://i/Jonas1/300");
    assert_eq!(s.names(), "Jonas and Ida");
    // After a restart it still knows them, and the page goes straight on.
    drop(s);
    let mut s = Spotify::new(&net, &notes, || 7);
    assert_eq!(block_on(s.lists()).unwrap().len(), 4);
    assert_eq!(answer("POST", "/spotify", &format!("id={APP}"), US), None, "nobody can swap the app now");
}

#[test]
fn only_someone_who_left_is_forgotten() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = signing_in(&net, &notes);
    block_on(s.welcome("Ida")).unwrap();
    for (status, text) in [(500, ""), (429, ""), (400, r#"{"error":"invalid_client"}"#), (401, "")] {
        *net.trouble.borrow_mut() = Some((status, text));
        assert_eq!(block_on(s.lists()), Err(Failed::Later), "{status} {text}");
    }
    *net.trouble.borrow_mut() = None;
    assert_eq!(block_on(s.lists()).unwrap().len(), 3);
    *net.trouble.borrow_mut() = Some((400, r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#));
    assert_eq!(block_on(s.lists()), Ok(vec![]));
    *net.trouble.borrow_mut() = None;
    *net.uninvited.borrow_mut() = true;
    assert_eq!(block_on(s.welcome("Jonas")), Err(Failed::Uninvited));
}

#[test]
fn a_playlist_without_a_cover_or_with_a_strange_name_is_fine() {
    let all = parse(
        r#"{"items":[null,{"images":null,"name":"\"a, b\" ]}","uri":"spotify:playlist:1"},{"images":[{"height":null,"url":"http://i/1","width":null}],"name":"c","uri":"spotify:playlist:2"},{"name":"d","uri":"spotify:album:3"}]}"#,
        "Ida",
    );
    let got: Vec<_> = all.iter().map(|l| (l.title.as_str(), l.cover.as_str())).collect();
    assert_eq!(got, [("\"a, b\" ]}", ""), ("c", "http://i/1")]);
}
