use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddrV4};

#[allow(dead_code)]
mod common;

use common::Notes;
use embassy_futures::block_on;
use embassy_time::Duration;
use house::net::{Answer, Ask, Net, Trouble};
use house::pages::{Reply, Request};
use house::sonos::{Kind, LIKED};
use house::spotify::{Desk, Show, fresh, Failed, List, Spotify, challenge, parse, shared};
use house::{Key, Memory};

const US: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 200);
const APP: &str = "0123456789abcdef0123456789abcdef";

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
    /// They signed in when the knob asked for less.
    long_ago: RefCell<bool>,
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

/// Both follow `b`.
fn shows(of: &str) -> String {
    let one = |id: &str| {
        format!(r#"{{"added_at":"2026-01-01T00:00:00Z","show":{{"description":"\"name\":\"no\"","id":"{id}","images":[{{"url":"http://i/{id}","width":300}}],"name":"Show {id}","uri":"spotify:show:{id}"}}}}"#)
    };
    let all = if of == "Ida" { ["a", "b", "silent"].map(one).join(",") } else { ["b", "c"].map(one).join(",") };
    format!(r#"{{"items":[{all}],"total":3}}"#)
}

fn on(show: &str) -> String {
    let one = |name: &str, date: &str, here: bool| {
        format!(r#"{{"description":"x","duration_ms":1686230,"images":[{{"url":"no"}}],"is_playable":{here},"name":"{name}","release_date":"{date}","uri":"spotify:episode:{name}"}}"#)
    };
    let all = match show {
        "a" => vec![one("a2", "2026-12-28", true), one("a1", "2026-12-01", true)],
        "b" => vec![one("b3", "2026-12-31", false), one("b2", "2026-12-30", true)],
        "c" => vec![one("c1", "2026-12", true)],
        _ => vec![],
    };
    format!(r#"{{"items":[{}]}}"#, all.join(","))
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
            let more = if *self.long_ago.borrow() { "" } else { "user-read-recently-played user-library-read " };
            let may = format!("{more}playlist-read-collaborative playlist-read-private");
            return said(200, format!(r#"{{"access_token":"{who}","refresh_token":"{who}","scope":"{may}","expires_in":3600}}"#));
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
            p if p.starts_with("/search?") => {
                let album = r#""album":{"images":[{"url":"http://i/arrival","width":300}],"name":"Arrival","uri":"spotify:album:arrival"}"#;
                let by = r#""artists":[{"name":"ABBA","type":"artist"},{"name":"no"}]"#;
                let song = |disc: u8, name: &str| format!(r#"{{{album},{by},"disc_number":{disc},"name":"{name}","track_number":2,"uri":"spotify:track:x"}}"#);
                let empty = r#"{"items":[],"total":0}"#;
                said(200, match p {
                    "/search?type=track&limit=5&market=from_token&q=dancing%20queen" => {
                        format!(r#"{{"tracks":{{"items":[null,{},{}]}}}}"#, song(2, "On another disc"), song(1, "Dancing Queen"))
                    }
                    p if p.contains("type=album") => format!(r#"{{"albums":{{"items":[{{{by},"images":[],"name":"Arrival","uri":"spotify:album:arrival"}}]}}}}"#),
                    _ => format!(r#"{{"tracks":{empty},"playlists":{empty}}}"#),
                })
            }
            "/me/shows?limit=50" => said(200, shows(who)),
            p if p.starts_with("/shows/") => said(200, on(p.split('/').nth(2).unwrap())),
            "/me" => said(200, format!(r#"{{"display_name":"{who} Berg","images":[{{"height":300,"url":"http://i/{who}/300","width":300}},{{"height":64,"url":"http://i/{who}/64","width":64}}],"external_urls":{{"id":"no"}},"id":"id-{who}"}}"#)),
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

const WEEKLY: &str = "spotify:playlist:37i9dQZEVXcAbcdefghijk";

/// Without the songs they liked, which always come first.
fn titles(all: &[List]) -> Vec<String> {
    assert_eq!((all[0].kind, all[0].uri.as_str()), (Kind::Liked, LIKED));
    all[1..].iter().map(|l| format!("{} ({})", l.title, l.about)).collect()
}

#[test]
fn the_secret_is_shown_the_way_spotify_checks_it() {
    // From RFC 7636.
    assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
}

fn names(s: &Spotify<Web, &Notes>) -> Vec<String> {
    s.people().iter().map(|p| p.name.clone()).collect()
}

fn ask(desk: &Desk, method: &str, path: &str, query: &str, body: &str) -> Reply {
    desk.answer(&Request { method, path, query, body, bytes: body.as_bytes(), from: 0 }, US)
}

fn see(desk: &Desk, path: &str) -> String {
    let Reply::Page(page) = ask(desk, "GET", path, "", "") else { panic!("{path} is no page") };
    page.into()
}

/// It says that what was typed is wrong.
fn complains(page: &str) -> bool {
    let tag = page.split_once("role=\"alert\"").unwrap().1.split_once('>').unwrap().0;
    !tag.contains("hidden")
}

fn leads(to: &str) -> Reply {
    Reply::See(to.into())
}

#[test]
fn a_phone_is_led_to_spotify() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = Spotify::new(&net, &notes, &desk, || 7);
    let first = see(&desk, "/spotify");
    assert!(first.contains("dashboard") && !complains(&first), "it needs an app first");
    assert_eq!(ask(&desk, "POST", "/spotify", "", "id=%22%3E%3Cscript%3E0123456789"), leads("/spotify"));
    assert!(complains(&see(&desk, "/spotify")), "that's no id");
    // It has the right shape, but Spotify hasn't heard of it.
    *net.trouble.borrow_mut() = Some((400, r#"{"error":"invalid_client"}"#));
    ask(&desk, "POST", "/spotify", "", &format!("id=+{APP}+"));
    assert!(see(&desk, "/spotify").contains("Checking"));
    block_on(s.check(APP));
    assert!(complains(&see(&desk, "/spotify")));
    // Now it has.
    *net.trouble.borrow_mut() = Some((400, r#"{"error":"invalid_grant"}"#));
    ask(&desk, "POST", "/spotify", "", &format!("id={APP}"));
    block_on(s.check(APP));
    // They can still change their mind.
    assert!(matches!(ask(&desk, "GET", "/spotify", "app", ""), Reply::Page(page) if page.contains("dashboard")));
    let sign_in = see(&desk, "/spotify");
    for part in [APP, "code_challenge_method=S256", "state=10.0.0.200", "redirect_uri=https%3A%2F%2F", "user-read-recently-played"] {
        assert!(sign_in.contains(part), "{part}");
    }
    assert_eq!(ask(&desk, "GET", "/elsewhere", "", ""), Reply::Unknown);
    assert!(matches!(ask(&desk, "GET", "/callback", "error=access_denied", ""), Reply::Bad(_)));
}

#[test]
fn a_phone_hears_how_it_went() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    // Where the page on the web sends them.
    let page = include_str!("../../../docs/callback/index.html");
    let back = page.split_once("http://${state}").unwrap().1.split_once("?code=").unwrap().0;
    assert_eq!(ask(&desk, "GET", "/signed-in", "", ""), leads("/spotify"), "nobody has");
    assert_eq!(ask(&desk, "GET", back, "code=Ida", ""), leads("/signed-in"));
    assert!(see(&desk, "/signed-in").contains("Signing in"));
    block_on(s.welcome("Ida")).unwrap();
    assert!(see(&desk, "/signed-in").contains("Hi, Ida"));
    let home = see(&desk, "/spotify");
    assert!(home.contains("Ida</span>") && home.contains("accounts.spotify.com"), "someone else can sign in too");
    *net.uninvited.borrow_mut() = true;
    ask(&desk, "GET", back, "code=Jonas", "");
    assert_eq!(block_on(s.welcome("Jonas")), Err(Failed::Uninvited));
    assert!(see(&desk, "/signed-in").contains("User Management"));
}

/// With an app that works.
fn signing_in<'a>(net: &'a Web, notes: &'a Notes, desk: &'a Desk) -> Spotify<'a, Web, &'a Notes> {
    notes.set(Key::SpotifyApp, APP);
    Spotify::new(net, notes, desk, || 7)
}

#[test]
fn one_question_finds_the_covers_of_many_songs() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut spotify = signing_in(&net, &notes, &desk);
    block_on(spotify.welcome("Ida")).unwrap();
    block_on(spotify.lists()).unwrap();
    let before = net.asked.borrow().len();
    let found = block_on(desk.pictures(&net, &["one", "two", "three"]));
    assert_eq!(found, [("one", "http://i/300"), ("three", "http://j/300")].map(|(a, b)| (a.into(), b.into())));
    assert_eq!(net.asked.borrow().len(), before + 1);
}

#[test]
fn what_someone_played_lately_comes_first_and_is_forgotten_in_time() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    let shared = "spotify:playlist:shared";
    *net.heard.borrow_mut() = vec![
        (2, ""), (2, WEEKLY), (2, "spotify:album:1"), (2, WEEKLY), (2, "spotify:artist:1"), (1, "spotify:playlist:gone"),
        (1, shared), (1, "spotify:user:ida:collection"),
    ];
    block_on(s.welcome("Ida")).unwrap();
    let all = block_on(s.lists()).unwrap();
    let (weekly, album) = ("Discover Weekly (Made for Ida)", "An album (Album by Ida)");
    assert_eq!(titles(&all), [weekly, album, "Ida 2 (Playlist by Ida)", "Ida 1 (Playlist by Ida)"]);
    assert_eq!((all[1].cover.as_str(), all[2].cover.as_str(), all[2].kind), ("http://i/weekly", "http://i/album", Kind::Album));
    // Fifty songs later Spotify doesn't say so any more. The knob still knows.
    drop(s);
    *net.heard.borrow_mut() = vec![(20, shared)];
    let mut s = Spotify::new(&net, &notes, &desk, || 7);
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 2 (Playlist by Ida)", weekly, album, "Ida 1 (Playlist by Ida)"]);
    // Signing in once more doesn't lose it, and what's started here counts.
    block_on(s.welcome("Ida")).unwrap();
    s.started(all[2].clone());
    assert_eq!(titles(&block_on(s.lists()).unwrap())[0], album);
    // Four weeks without it is long enough.
    *net.heard.borrow_mut() = vec![(31, shared)];
    let (first, dropped) = (all[2].id(), all[1].id());
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 2 (Playlist by Ida)", album, "Ida 1 (Playlist by Ida)"]);
    // Someone may have tapped one just before.
    assert_eq!([first, dropped, 1].map(|id| desk.start(id).map(|l| l.title)), [Some("An album".into()), Some("Discover Weekly".into()), None]);
}

#[test]
fn once_there_is_enough_it_s_only_what_was_played() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    *net.heard.borrow_mut() = ["1", "2", "3", "4", "5", "6"].map(|n| (2, &*format!("spotify:album:{n}").leak())).to_vec();
    block_on(s.welcome("Ida")).unwrap();
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["An album (Album by Ida)"; 6]);
}

#[test]
fn everyone_at_home_finds_theirs() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    block_on(s.welcome("Ida")).unwrap();
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 1 (Playlist by Ida)", "Ida 2 (Playlist by Ida)"]);
    block_on(s.welcome("Jonas")).unwrap();
    let all = block_on(s.lists()).unwrap();
    assert_eq!(titles(&all), ["Ida 1 (Playlist by Ida)", "Jonas 1 (Playlist by Jonas)", "Ida 2 (Playlist)"], "in turn");
    assert_eq!(all.iter().map(|l| l.whose).collect::<Vec<_>>(), [0, 1, 2, 3]);
    // Once more is still the same person.
    block_on(s.welcome("Ida")).unwrap();
    let all = block_on(s.lists()).unwrap();
    assert_eq!(all.len(), 4, "one is in both");
    assert!(all[1..].iter().any(|l| l.title == "Ida 1") && all[1..].iter().any(|l| l.title == "Jonas 1"));
    assert_eq!(all[1].cover, "http://i/Jonas1/300");
    assert_eq!(names(&s), ["Jonas", "Ida"]);
    assert_eq!(s.people()[1].picture, "http://i/Ida/300");
    // After a restart it still knows them, and the page goes straight on.
    drop(s);
    let mut s = Spotify::new(&net, &notes, &desk, || 7);
    assert_eq!(block_on(s.lists()).unwrap().len(), 4);
    assert_eq!(ask(&desk, "POST", "/spotify", "", &format!("id={APP}")), Reply::Unknown, "nobody can swap the app now");
}

#[test]
fn the_assistant_finds_what_someone_names() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    assert!(block_on(desk.find(&net, "dancing queen", "song")).unwrap_err().contains("signed in"));
    let mut s = signing_in(&net, &notes, &desk);
    block_on(s.welcome("Ida")).unwrap();
    block_on(s.lists()).unwrap();
    let song = block_on(desk.find(&net, "dancing queen", "song")).unwrap();
    assert_eq!((song.title.as_str(), song.by.as_str()), ("Dancing Queen", "ABBA"));
    let playable = desk.start(song.id).unwrap();
    assert_eq!((playable.kind, playable.uri.as_str(), playable.first), (Kind::Album, "spotify:album:arrival", 1));
    let album = block_on(desk.find(&net, "arrival", "album")).unwrap();
    assert_eq!(desk.start(album.id).unwrap().first, 0);
    assert!(block_on(desk.find(&net, "nonsense", "playlist")).is_err());
}

#[test]
fn nobody_crowds_out_the_others() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    *net.heard.borrow_mut() = (0..40).map(|n| (2, &*format!("spotify:album:{n}").leak())).collect();
    block_on(s.welcome("Ida")).unwrap();
    block_on(s.welcome("Jonas")).unwrap();
    let all = titles(&block_on(s.lists()).unwrap());
    assert!(all.contains(&"Jonas 1 (Playlist by Jonas)".into()), "{all:?}");
    assert!(all.iter().filter(|t| t.contains("Ida")).count() > 10);
    let all = titles(&block_on(s.lists()).unwrap());
    assert!(all.contains(&"Jonas 1 (Playlist by Jonas)".into()), "nor later on");
}

#[test]
fn whoever_allowed_less_than_it_takes_is_asked_again() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    block_on(s.welcome("Ida")).unwrap();
    *net.long_ago.borrow_mut() = true;
    assert_eq!(block_on(s.lists()), Ok(vec![]));
    assert!(s.people().is_empty());
}

#[test]
fn a_pasted_link_goes_first() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    let id = WEEKLY.strip_prefix("spotify:playlist:").unwrap();
    let link = format!("https://open.spotify.com/intl-no/playlist/{id}?si=abc");
    assert_eq!(shared(&link).as_deref(), Some(WEEKLY));
    for wrong in ["", "https://open.spotify.com/track/37i9dQZEVXcAbcdefghijk", "https://open.spotify.com/playlist/1%22", "https://example.com"] {
        assert_eq!(shared(wrong), None, "{wrong}");
    }
    block_on(s.welcome("Ida")).unwrap();
    let send = |link: &str| assert_eq!(ask(&desk, "POST", "/spotify", "", &format!("link={link}")), leads("/spotify?added"));
    let page = || match ask(&desk, "GET", "/spotify", "added", "") {
        Reply::Page(page) => page.into_owned(),
        other => panic!("{other:?}"),
    };
    assert!(!complains(&see(&desk, "/spotify")));
    send("nothing");
    assert!(complains(&page()) && !complains(&see(&desk, "/spotify")), "only whoever sent it hears about it");
    send(&link);
    assert!(page().contains("Adding playlist"));
    assert_eq!(block_on(s.add(WEEKLY)).as_deref(), Some("Discover Weekly"));
    assert_eq!(titles(&block_on(s.lists()).unwrap())[0], "Discover Weekly (Made for Ida)");
    assert_eq!(block_on(s.add("spotify:playlist:unknown")), None);
}

#[test]
fn someone_can_sign_out_and_takes_only_their_own_along() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
    block_on(s.welcome("Ida")).unwrap();
    block_on(s.welcome("Jonas")).unwrap();
    let both = block_on(s.lists()).unwrap().len();
    s.sign_out(5);
    s.sign_out(0);
    assert_eq!(s.people().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Jonas"]);
    assert!(!desk.knows_many(), "what Ida let it ask with is gone");
    let left = block_on(s.lists()).unwrap();
    assert!(left.len() < both && left.iter().all(|l| l.whose <= 1));
    s.sign_out(0);
    assert_eq!(left.iter().filter_map(|l| desk.start(l.id())).count(), 0);
    assert_eq!((notes.get(Key::People).unwrap(), notes.get(Key::Played).unwrap()), Default::default());
}

#[test]
fn only_someone_who_left_is_forgotten() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut s = signing_in(&net, &notes, &desk);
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
    );
    let got: Vec<_> = all.iter().map(|l| (l.title.as_str(), l.cover.as_str())).collect();
    assert_eq!(got, [("\"a, b\" ]}", ""), ("c", "http://i/1")]);
}

#[test]
fn whoever_makes_an_app_at_spotify_is_told_the_right_address() {
    let manifest = std::fs::read_to_string("../../apps/spotify/app.toml").unwrap();
    assert!(manifest.contains(&format!("`{}`", house::spotify::RETURN)), "it's in `steps`");
}

#[test]
fn the_podcast_with_the_newest_episode_comes_first() {
    let (net, notes, desk) = (Web::default(), Notes::default(), Desk::new());
    let mut spotify = signing_in(&net, &notes, &desk);
    block_on(spotify.welcome("Ida")).unwrap();
    block_on(spotify.welcome("Jonas")).unwrap();
    block_on(spotify.lists()).unwrap();
    let shows = block_on(fresh(&net, &desk, spotify.shows()));
    let about = |s: &Show| (s.title.clone(), s.cover.clone(), s.latest.title.clone(), s.latest.date, s.latest.minutes);
    let day = |month, day| house::zone::days(2026, month, day) as u32;
    let wanted = [("b", "b2", day(12, 30)), ("a", "a2", day(12, 28)), ("c", "c1", day(12, 1))];
    let wanted = wanted.map(|(show, latest, date)| (format!("Show {show}"), format!("http://i/{show}"), latest.into(), date, 28));
    assert_eq!(shows.iter().map(about).collect::<Vec<_>>(), wanted);
}
