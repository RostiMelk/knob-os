//! Everyone's playlists. People sign in on their phone, as Spotify wants it
//! for apps that can't keep a secret ("PKCE"). The music itself comes from the
//! speakers, which have an account of their own.
//!
//! 1. The knob shows a code that leads to `/spotify` on the knob.
//! 2. That sends the phone on to Spotify, where its owner agrees.
//! 3. Spotify sends the phone to a page on the web, `docs/callback`, as it only
//!    goes to safe addresses. That page has a button back to the knob.
//! 4. The knob trades what the button brought for a token that keeps working.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::Ipv4Addr;

use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use sha2::{Digest, Sha256};
use shell::assets::LIKED_SONGS;
use shell::services::{Account, MAX_LISTS};

use crate::HEAD;
use crate::art::Shelf;
use crate::json;
use crate::link::{News, tell};
use crate::net::{Answer, Ask, Net, Trouble};
use crate::portal::{self, field};
use crate::Memory;

/// Where the button on that page leads.
pub const PORT: u16 = 8888;
const PAGE: &str = "/spotify";
/// Where someone who just signed in sees how it went.
const GUEST: &str = "/signed-in";
/// Which app of Spotify's this is, once for every household. People can't
/// share one: five can use it.
const APP: &str = "spotify_app";
const PEOPLE: &str = "spotify";
const PLAYED: &str = "spotify_played";
const MOST_PEOPLE: usize = 5;

/// Where Spotify sends people. The app has to list the same.
pub const RETURN: &str = match option_env!("SPOTIFY_RETURN") {
    Some(at) => at,
    None => "https://rostimelk.github.io/knob-os/callback/",
};
const MAY: &str = "playlist-read-private%20playlist-read-collaborative%20user-read-recently-played";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const API: &str = "https://api.spotify.com/v1";

const LOOK_AGAIN: Duration = Duration::from_secs(3600);
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// The app a household has at Spotify, which everyone signs in with.
#[derive(Clone, PartialEq)]
enum App {
    None,
    /// Spotify hasn't heard of the one that was typed.
    Wrong,
    Asking(String),
    Known(String),
}

/// How it goes for whoever came last, for the phone they have in their hand.
enum Guest {
    None,
    Busy,
    In(String),
    Out(Failed),
}

/// What pages and the speakers need to know of it.
struct Desk {
    app: App,
    /// Only who has this can use what Spotify gives the phone.
    secret: String,
    lists: Vec<List>,
    guest: Guest,
    /// Someone has signed in with this app, so it's the right one.
    proven: bool,
}

const EMPTY: Desk =
    Desk { app: App::None, secret: String::new(), lists: Vec::new(), guest: Guest::None, proven: false };
static DESK: Mutex<CriticalSectionRawMutex, RefCell<Desk>> =
    Mutex::new(RefCell::new(EMPTY));
static CAME: Channel<CriticalSectionRawMutex, Came, 2> = Channel::new();

fn desk<R>(f: impl FnOnce(&mut Desk) -> R) -> R {
    DESK.lock(|d| f(&mut d.borrow_mut()))
}

enum Came {
    /// An app's id, typed on a phone.
    App(String),
    /// Someone, by what Spotify gave them for us.
    Someone(String),
}

/// What a speaker can be asked to play.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// The songs someone liked, of the account the speakers have.
    Liked,
    Playlist,
    Album,
}

#[derive(Clone, PartialEq, Debug)]
pub struct List {
    pub kind: Kind,
    pub title: String,
    pub uri: String,
    /// A line about it.
    pub about: String,
    pub cover: String,
}

/// The playlist in a place, for the speakers.
pub fn list(i: usize) -> Option<List> {
    desk(|d| d.lists.get(i).cloned())
}

/// What to send a phone. `None` if it asked for something else.
pub fn answer(method: &str, path: &str, body: &str, us: Ipv4Addr) -> Option<Page> {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let page = |status, body: Cow<'static, str>| Some(Page { status, to: String::new(), body });
    let to = |to: &str| Some(Page { status: "303 See Other", to: to.into(), body: "".into() });
    match (method, path) {
        ("GET", PAGE) => {
            let (app, secret) = desk(|d| (d.app.clone(), d.secret.clone()));
            let form = |hidden| (String::from(HEAD) + &APP_PAGE.replace("{return}", RETURN).replace("{hidden}", hidden)).into();
            page("200 OK", match app {
                App::None => form("hidden"),
                App::Wrong => form(""),
                App::Asking(_) => wait("Checking with Spotify", "This takes a moment."),
                App::Known(app) => said(
                    "spotify",
                    "Sign in to Spotify",
                    "Your knob gets to see your playlists and what you played lately. It can\u{2019}t change anything.",
                    &format!("<a class=\"main\" href=\"{}\">Continue to Spotify</a>", authorize(&app, &secret, us).replace('&', "&amp;")),
                ),
            })
        }
        // Once it works, no page someone happens to open can break it.
        ("POST", PAGE) if !desk(|d| d.proven) => {
            // 32 letters and digits, and nothing that could go anywhere else.
            let id = field(body, "id").map(|id| String::from(id.trim()));
            let id = id.filter(|id| (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()));
            desk(|d| d.app = id.clone().map_or(App::Wrong, App::Asking));
            if let Some(id) = id {
                _ = CAME.try_send(Came::App(id));
            }
            to(PAGE)
        }
        ("GET", "/callback") => match field(query, "code").filter(|c| !c.is_empty()) {
            Some(code) => {
                desk(|d| d.guest = Guest::Busy);
                _ = CAME.try_send(Came::Someone(code));
                to(GUEST)
            }
            None => page("400 Bad Request", again("Scan the code on the knob once more.")),
        },
        ("GET", GUEST) => desk(|d| match &d.guest {
            Guest::None => to(PAGE),
            Guest::Busy => page("200 OK", wait("Signing you in", "Your playlists are on their way to the knob.")),
            Guest::In(name) => page("200 OK", said(
                "done",
                &format!("Hi, {}", html(name)),
                "Your playlists are on the knob. Someone else at home can sign in too: turn past the last one.",
                "",
            )),
            Guest::Out(Failed::Uninvited) => page("200 OK", said(
                "sorry",
                "You\u{2019}re not invited yet",
                "Whoever set up the knob has to add you under User Management in Spotify\u{2019}s dashboard, with the email you use for Spotify.",
                "<a class=\"main\" href=\"/spotify\">Try again</a>",
            )),
            Guest::Out(_) => page("200 OK", again("Spotify didn\u{2019}t let the knob in.")),
        }),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub status: &'static str,
    /// Somewhere else, if it's not empty.
    pub to: String,
    pub body: Cow<'static, str>,
}

impl Page {
    pub fn head(&self) -> String {
        let to = if self.to.is_empty() { String::new() } else { format!("Location: {}\r\n", self.to) };
        format!(
            "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{to}Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            self.status,
            self.body.len()
        )
    }
}

const APP_PAGE: &str = include_str!("../pages/app.html");

/// `shows` is what's on the knob on top, from `pages/page.css`.
fn said(shows: &str, title: &str, about: &str, more: &str) -> Cow<'static, str> {
    format!(
        concat!(
            "{}<title>{}</title><div class=\"stage\"><div class=\"knob {}\"></div></div>",
            "<main><h1>{}</h1><p>{}</p>{}</main>"
        ),
        HEAD, title, shows, title, about, more
    )
    .into()
}

/// Comes back by itself once there's more to say.
fn wait(title: &str, about: &str) -> Cow<'static, str> {
    said("spotify busy", title, about, "<script>setInterval(async()=>{try{if(!(await(await fetch(location.href)).text()).includes('spotify busy'))location.reload()}catch{}},800)</script>")
}

fn again(about: &str) -> Cow<'static, str> {
    said("sorry", "That didn\u{2019}t work", about, "<a class=\"main\" href=\"/spotify\">Try again</a>")
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Where someone lets us in. `state` comes back as it is, and that's how the
/// page on the web knows which knob it was.
fn authorize(app: &str, secret: &str, us: Ipv4Addr) -> String {
    format!(
        "https://accounts.spotify.com/authorize?client_id={app}&response_type=code&redirect_uri={}&scope={MAY}\
         &code_challenge_method=S256&code_challenge={}&state={us}&show_dialog=true",
        escape(RETURN),
        challenge(secret)
    )
}

/// Shows that we have the secret, without showing it.
pub fn challenge(secret: &str) -> String {
    letters(&Sha256::digest(secret.as_bytes()))
}

/// Base 64, the kind that can be in an address.
fn letters(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for some in bytes.chunks(3) {
        let n = some.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - some.len()));
        (0..=some.len()).for_each(|i| out.push(ALL[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b => out += &format!("%{b:02X}"),
        }
    }
    out
}

#[derive(Clone, PartialEq, Debug)]
struct Person {
    id: String,
    name: String,
    /// Trades for one that works, for an hour.
    keeps: String,
    /// Playlists of others that they played, the latest first. Spotify makes
    /// some for them, and won't list those.
    played: Vec<Played>,
}

#[derive(Clone, PartialEq, Debug)]
struct Played {
    uri: String,
    title: String,
    cover: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failed {
    /// They took back what they allowed.
    Gone,
    /// The app's owner hasn't added them.
    Uninvited,
    Later,
}

struct Tokens {
    works: String,
    keeps: Option<String>,
}

pub struct Spotify<'a, N, M> {
    net: &'a N,
    memory: M,
    random: fn() -> u32,
    people: Vec<Person>,
    /// What the knob shows as a code, for the address it had then.
    at: Option<Ipv4Addr>,
}

impl<'a, N: Net, M: Memory> Spotify<'a, N, M> {
    pub fn new(net: &'a N, memory: M, random: fn() -> u32) -> Self {
        let read = |key| memory.get(key).unwrap_or_default();
        let mut people: Vec<_> = (read(PEOPLE).split('\0').map(String::from).collect::<Vec<_>>().as_chunks().0.iter())
            .map(|[id, name, keeps]| Person { id: id.clone(), name: name.clone(), keeps: keeps.clone(), played: Vec::new() })
            .collect();
        for [who, uri, title, cover] in read(PLAYED).split('\0').map(String::from).collect::<Vec<_>>().as_chunks().0 {
            if let Some(person) = people.iter_mut().find(|p| p.id == *who) {
                person.played.push(Played { uri: uri.clone(), title: title.clone(), cover: cover.clone() });
            }
        }
        let app = memory.get(APP).or(option_env!("SPOTIFY_APP").map(String::from));
        desk(|d| (d.app, d.proven) = (app.map_or(App::None, App::Known), !people.is_empty()));
        let mut spotify = Spotify { net, memory, random, people, at: None };
        spotify.renew();
        spotify
    }

    /// A new secret, for whoever comes next.
    fn renew(&mut self) {
        let bytes: Vec<u8> = (0..8).flat_map(|_| (self.random)().to_le_bytes()).collect();
        desk(|d| d.secret = letters(&bytes));
    }

    fn save(&self) {
        let all: Vec<_> = self.people.iter().map(|p| format!("{}\0{}\0{}", p.id, p.name, p.keeps)).collect();
        self.memory.set(PEOPLE, &all.join("\0"));
        let all: Vec<_> = (self.people.iter())
            .flat_map(|p| p.played.iter().map(|l| format!("{}\0{}\0{}\0{}", p.id, l.uri, l.title, l.cover)))
            .collect();
        self.memory.set(PLAYED, &all.join("\0"));
    }

    /// Finds out whether Spotify knows an app, by asking for something with it
    /// that nobody has. If there's no telling, it's believed.
    pub async fn check(&mut self, id: &str) {
        let body = format!("client_id={id}&grant_type=authorization_code&code=x&redirect_uri={}&code_verifier=x", escape(RETURN));
        let wrong = (self.net.fetch(&trade(&body)).await)
            .is_ok_and(|a| json::text(a.text(), "error").as_deref() == Some("invalid_client"));
        if !wrong {
            self.memory.set(APP, id);
        }
        desk(|d| d.app = if wrong { App::Wrong } else { App::Known(id.into()) });
    }

    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Failed> {
        let answer = self.net.fetch(ask).await.map_err(|_: Trouble| Failed::Later)?;
        match answer.status {
            200..300 => Ok(answer),
            // Any other complaint isn't about them, and could be over soon.
            400 if json::text(answer.text(), "error").as_deref() == Some("invalid_grant") => Err(Failed::Gone),
            403 => Err(Failed::Uninvited),
            _ => Err(Failed::Later),
        }
    }

    async fn tokens(&self, with: &str) -> Result<Tokens, Failed> {
        let App::Known(app) = desk(|d| d.app.clone()) else { return Err(Failed::Later) };
        let answer = self.fetch(&trade(&format!("client_id={app}&{with}"))).await?;
        let works = json::text(answer.text(), "access_token").ok_or(Failed::Later)?;
        Ok(Tokens { works, keeps: json::text(answer.text(), "refresh_token") })
    }

    async fn get(&self, token: &str, path: &str) -> Result<Answer, Failed> {
        let key = format!("Bearer {token}");
        let url = format!("{API}{path}");
        self.fetch(&Ask { headers: &[("Authorization", &key)], limit: 512 * 1024, wait: WAIT, ..Ask::get(&url) }).await
    }

    /// Lets someone in, by what Spotify gave them for us.
    pub async fn welcome(&mut self, code: &str) -> Result<(), Failed> {
        let came = self.let_in(code).await;
        desk(|d| d.guest = match &came {
            Ok(name) => Guest::In(name.clone()),
            Err(failed) => Guest::Out(*failed),
        });
        came.map(|_| ())
    }

    async fn let_in(&mut self, code: &str) -> Result<String, Failed> {
        let secret = desk(|d| d.secret.clone());
        let with =
            format!("grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={secret}", escape(code), escape(RETURN));
        let tokens = self.tokens(&with).await?;
        let keeps = tokens.keeps.ok_or(Failed::Later)?;
        let me = self.get(&tokens.works, "/me").await?;
        let own = |name| json::own(me.text(), name).and_then(json::plain);
        let id = own("id").ok_or(Failed::Later)?;
        let name = own("display_name").filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
        // A first name is enough at home.
        let name = String::from(name.split(' ').next().unwrap_or(&name));
        let before = self.people.iter().position(|p| p.id == id).map(|i| self.people.remove(i));
        let played = before.map(|p| p.played).unwrap_or_default();
        self.people.push(Person { id, name: name.clone(), keeps, played });
        if self.people.len() > MOST_PEOPLE {
            self.people.remove(0);
        }
        self.save();
        desk(|d| d.proven = true);
        self.renew();
        Ok(name)
    }

    /// Who's signed in, as one would say it.
    pub fn names(&self) -> String {
        match &self.people[..] {
            [] => String::new(),
            [all @ .., last] if !all.is_empty() => {
                let all: Vec<_> = all.iter().map(|p| p.name.as_str()).collect();
                format!("{} and {}", all.join(", "), last.name)
            }
            [one, ..] => one.name.clone(),
        }
    }

    /// Everyone's playlists, taking turns so that nobody's are cut off.
    pub async fn lists(&mut self) -> Result<Vec<List>, Failed> {
        let mut all = Vec::new();
        let mut later = false;
        for mut person in core::mem::take(&mut self.people) {
            match self.lists_of(&mut person).await {
                Ok(lists) => all.push(lists.into_iter()),
                Err(Failed::Gone) => continue,
                Err(_) => later = true,
            }
            self.people.push(person);
        }
        self.save();
        if later && all.is_empty() {
            return Err(Failed::Later);
        }
        if all.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::from([List {
            kind: Kind::Liked,
            title: "Liked Songs".into(),
            uri: LIKED.into(),
            about: "On your speakers\u{2019} account".into(),
            cover: String::new(),
        }]);
        while out.len() < MAX_LISTS {
            let before = out.len();
            for list in all.iter_mut().filter_map(Iterator::next) {
                // The same one can be in several people's.
                match out.iter_mut().find(|l| l.uri == list.uri) {
                    Some(l) => l.about = "Playlist".into(),
                    None => out.push(list),
                }
            }
            if out.len() == before && all.iter().all(|l| l.len() == 0) {
                break;
            }
        }
        out.truncate(MAX_LISTS);
        Ok(out)
    }

    async fn lists_of(&self, person: &mut Person) -> Result<Vec<List>, Failed> {
        let tokens = self.tokens(&format!("grant_type=refresh_token&refresh_token={}", escape(&person.keeps))).await?;
        if let Some(keeps) = tokens.keeps {
            person.keeps = keeps;
        }
        let answer = self.get(&tokens.works, &format!("/me/playlists?limit={MAX_LISTS}")).await.map_err(|_| Failed::Later)?;
        let own = parse(answer.text(), &person.name);
        // Those who signed in before the knob asked for this have to again.
        let lately = self.get(&tokens.works, "/me/player/recently-played?limit=50").await;
        let lately = lately.map(|a| recent(a.text(), &person.name)).unwrap_or_default();
        Ok(self.sort(own, lately, person).await)
    }

    /// What someone played lately comes first, and then the rest of theirs.
    async fn sort(&self, mut own: Vec<List>, lately: Vec<List>, person: &mut Person) -> Vec<List> {
        let mut first = Vec::new();
        let mut played = Vec::new();
        for mut list in lately {
            if let Some(i) = own.iter().position(|l| l.uri == list.uri) {
                first.push(own.remove(i));
                continue;
            }
            if list.kind == Kind::Playlist {
                if played.len() == MOST_PLAYED {
                    continue;
                }
                // They get new songs, and some a new cover, under the same name.
                let known = match self.look_up(&list.uri).await {
                    Some(new) => new,
                    None => match person.played.iter().find(|p| p.uri == list.uri) {
                        Some(old) => old.clone(),
                        None => continue,
                    },
                };
                (list.title, list.cover) = (known.title.clone(), known.cover.clone());
                played.push(known);
            }
            first.push(list);
        }
        // A while ago, but still worth a place.
        for old in &person.played {
            if played.len() < MOST_PLAYED && !played.iter().any(|p| p.uri == old.uri) && !own.iter().any(|l| l.uri == old.uri) {
                first.push(List {
                    kind: Kind::Playlist,
                    title: old.title.clone(),
                    uri: old.uri.clone(),
                    about: about(Kind::Playlist, &old.uri, &person.name),
                    cover: old.cover.clone(),
                });
                played.push(old.clone());
            }
        }
        person.played = played;
        first.append(&mut own);
        first
    }

    /// What anyone gets to know of a playlist, also of those Spotify keeps from
    /// apps.
    async fn look_up(&self, uri: &str) -> Option<Played> {
        let url = format!("https://open.spotify.com/oembed?url={uri}");
        let answer = self.net.fetch(&Ask { wait: WAIT, ..Ask::get(&url) }).await.ok().filter(Answer::ok)?;
        let title = json::text(answer.text(), "title")?;
        Some(Played { uri: uri.into(), title, cover: json::text(answer.text(), "thumbnail_url").unwrap_or_default() })
    }
}

/// For something that works.
fn trade(body: &str) -> Ask<'_> {
    Ask {
        method: "POST",
        headers: &[("Content-Type", "application/x-www-form-urlencoded")],
        body: body.as_bytes(),
        wait: WAIT,
        ..Ask::get(TOKEN)
    }
}

/// Spotify makes these for one person, and their addresses all start alike.
const MADE_FOR: [&str; 2] = ["spotify:playlist:37i9dQZEVX", "spotify:playlist:37i9dQZF1E"];
/// What a speaker calls them.
pub const LIKED: &str = "your_songs";
const MOST_PLAYED: usize = 6;
const MOST_ALBUMS: usize = 3;

fn about(kind: Kind, uri: &str, whose: &str) -> String {
    match kind {
        Kind::Album => format!("Album · {whose}"),
        _ if MADE_FOR.iter().any(|m| uri.starts_with(m)) => format!("Made for {whose}"),
        _ => format!("Playlist · {whose}"),
    }
}

const WAIT: Duration = Duration::from_secs(15);

/// From what Spotify says of someone's playlists.
pub fn parse(answer: &str, whose: &str) -> Vec<List> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    json::items(all)
        .filter_map(|item| {
            let own = |name| json::own(item, name).and_then(json::plain);
            let uri = own("uri").filter(|u| u.starts_with("spotify:playlist:"))?;
            let about = about(Kind::Playlist, &uri, whose);
            Some(List { kind: Kind::Playlist, title: own("name")?, uri, about, cover: cover(item) })
        })
        .collect()
}

/// From what it says of the songs they heard last: where those were played
/// from. Playlists don't come with a name.
pub fn recent(answer: &str, whose: &str) -> Vec<List> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    let mut out = Vec::<List>::new();
    let mut albums = 0;
    for item in json::items(all) {
        let Some(uri) = json::own(item, "context").and_then(|c| json::own(c, "uri")).and_then(json::plain) else { continue };
        if out.iter().any(|l| l.uri == uri) {
            continue;
        }
        let kind = if uri.starts_with("spotify:playlist:") { Kind::Playlist } else { Kind::Album };
        let mut list = List { kind, title: String::new(), about: about(kind, &uri, whose), uri, cover: String::new() };
        if kind == Kind::Album {
            let album = json::own(item, "track").and_then(|t| json::own(t, "album"));
            let Some(album) = album.filter(|_| list.uri.starts_with("spotify:album:") && albums < MOST_ALBUMS) else { continue };
            let Some(title) = json::own(album, "name").and_then(json::plain) else { continue };
            (list.title, list.cover) = (title, cover(album));
            albums += 1;
        }
        out.push(list);
    }
    out
}

/// The smallest that isn't smaller than it's drawn. They come from large to
/// small, and not all of them say how large.
fn cover(of: &str) -> String {
    let covers = json::own(of, "images").map(|i| json::items(i).collect::<Vec<_>>()).unwrap_or_default();
    let large = |i: &&&str| json::number(i, "width").is_none_or(|w| w >= crate::art::SIZE as f64);
    covers.iter().rev().find(large).and_then(|i| json::text(i, "url")).unwrap_or_default()
}

/// Signs people in and keeps their playlists up to date, for as long as the
/// knob is on.
pub async fn run<N: Net, M: Memory>(net: &N, memory: M, random: fn() -> u32) -> ! {
    let mut spotify = Spotify::new(net, memory, random);
    let mut shelf = Shelf::default();
    let mut look_at = Instant::now();
    let mut alone = false;
    loop {
        let Some(us) = net.address() else {
            Timer::after(Duration::from_secs(2)).await;
            continue;
        };
        if spotify.at != Some(us) {
            spotify.at = Some(us);
            // Leaked, as the interface may keep it. It's rarely a new address.
            tell(News::SignIn(Box::leak(Box::new(portal::draw(&format!("http://{us}{PAGE}")))))).await;
            look_at = Instant::now();
        }
        if spotify.people.is_empty() != alone {
            alone = !alone;
            if alone {
                tell(News::Account(Account::Nobody)).await;
            }
        }
        if !alone && Instant::now() >= look_at {
            look_at = Instant::now() + look(&mut spotify, &mut shelf).await;
            continue;
        }
        // The address can change meanwhile.
        let next = Instant::now() + Duration::from_secs(10);
        match select(CAME.receive(), Timer::at(next)).await {
            Either::First(Came::App(id)) => spotify.check(&id).await,
            Either::First(Came::Someone(code)) => {
                tell(News::Account(Account::Busy)).await;
                match spotify.welcome(&code).await {
                    Ok(()) => look_at = Instant::now(),
                    Err(Failed::Uninvited) => tell(News::Account(Account::Uninvited)).await,
                    Err(_) => tell(News::Account(Account::Failed)).await,
                }
            }
            Either::Second(()) => {}
        }
    }
}

/// Gets the playlists and then their covers. Returns when to do it again.
async fn look<N: Net, M: Memory>(spotify: &mut Spotify<'_, N, M>, shelf: &mut Shelf) -> Duration {
    let Ok(lists) = spotify.lists().await else { return TRY_AGAIN };
    desk(|d| d.lists = lists.clone());
    tell(News::Playlists { who: spotify.names(), lists: lists.iter().map(|l| (l.title.clone(), l.about.clone())).collect() }).await;
    if !spotify.people.is_empty() {
        tell(News::Account(Account::Someone)).await;
    }
    let wanted: Vec<_> = lists.iter().map(|l| l.cover.as_str()).collect();
    for (i, l) in lists.iter().enumerate() {
        let image = match l.kind {
            Kind::Liked => Some(LIKED_SONGS),
            _ if l.cover.is_empty() => None,
            _ => match shelf.find(&l.cover) {
                Some(image) => Some(image),
                None => {
                    let ask = Ask { limit: 1024 * 1024, wait: WAIT, ..Ask::get(&l.cover) };
                    let answer = spotify.net.fetch(&ask).await.ok().filter(Answer::ok);
                    answer.and_then(|a| shelf.put(&l.cover, &a.body, &wanted))
                }
            },
        };
        if let Some(image) = image {
            tell(News::Cover(i as u8, image)).await;
        }
    }
    LOOK_AGAIN
}

/// Forgets what an earlier test left.
#[doc(hidden)]
pub fn reset() {
    desk(|d| *d = EMPTY);
    while CAME.try_receive().is_ok() {}
}
