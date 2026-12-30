use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Mutex, MutexGuard};

#[allow(dead_code)]
mod common;

use common::Notes;
use embassy_futures::block_on;
use embassy_time::Duration;
use house::net::{Answer, Ask, Net, Trouble};
use house::spotify::{self, Failed, Spotify, answer, challenge, parse};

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

fn titles(all: &[spotify::List]) -> Vec<String> {
    all.iter().map(|l| format!("{} ({})", l.title, l.whose)).collect()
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
    let _s = Spotify::new(&net, &notes, || 7);
    let page = |method: &str, path: &str, body: &str| answer(method, path, body, US).unwrap();
    assert!(page("GET", "/spotify", "").body.contains("dashboard"), "it needs an app first");
    assert_eq!(page("POST", "/spotify", "id=%22%3E%3Cscript%3E0123456789").status, "400 Bad Request");
    assert_eq!(page("POST", "/spotify", &format!("id=+{APP}+")).to, "/spotify");
    let sign_in = page("GET", "/spotify", "");
    for part in [APP, "code_challenge_method=S256", "state=10.0.0.200", "redirect_uri=https%3A%2F%2F"] {
        assert!(sign_in.body.contains(part), "{part}");
    }
    assert!(page("GET", "/spotify?app", "").body.contains("dashboard"), "it could be the wrong one");
    assert_eq!(answer("GET", "/timer.wav", "", US), None);
    assert_eq!(page("GET", "/callback?error=access_denied", "").status, "400 Bad Request");
}

#[test]
fn everyones_playlists_take_turns() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = Spotify::new(&net, &notes, || 7);
    block_on(s.welcome("Ida")).unwrap();
    assert_eq!(titles(&block_on(s.lists()).unwrap()), ["Ida 1 ()", "Ida 2 ()"]);
    block_on(s.welcome("Jonas")).unwrap();
    // Once more is still the same person.
    block_on(s.welcome("Ida")).unwrap();
    let all = block_on(s.lists()).unwrap();
    assert_eq!(titles(&all), ["Jonas 1 (Jonas)", "Ida 1 (Ida)", "Jonas 2 ()"], "one is in both");
    assert_eq!(all[0].cover, "http://i/Jonas1/300");
    // After a restart it still knows them, and the page goes straight on.
    drop(s);
    let mut s = Spotify::new(&net, &notes, || 7);
    assert_eq!(block_on(s.lists()).unwrap().len(), 3);
    assert_eq!(answer("POST", "/spotify", &format!("id={APP}"), US), None, "nobody can swap the app now");
}

#[test]
fn only_someone_who_left_is_forgotten() {
    let _one = alone();
    let (net, notes) = (Web::default(), Notes::default());
    let mut s = Spotify::new(&net, &notes, || 7);
    block_on(s.welcome("Ida")).unwrap();
    for (status, text) in [(500, ""), (429, ""), (400, r#"{"error":"invalid_client"}"#), (401, "")] {
        *net.trouble.borrow_mut() = Some((status, text));
        assert_eq!(block_on(s.lists()), Err(Failed::Later), "{status} {text}");
    }
    *net.trouble.borrow_mut() = None;
    assert_eq!(block_on(s.lists()).unwrap().len(), 2);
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
