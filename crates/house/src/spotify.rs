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

use embassy_futures::join::join_array;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use sha2::{Digest, Sha256};
use shell::assets::LIKED_SONGS;
use shell::services::{Account, MAX_LISTS};

use crate::HEAD;
use crate::art::{Shelf, Size, lighter};
use crate::json;
use crate::link::{News, tell};
use crate::net::{Answer, Ask, Net, Trouble};
use crate::portal::{self, field};
use crate::Memory;
use crate::zone::days;

/// Where the button on that page leads.
pub const PORT: u16 = 8888;
const PAGE: &str = "/spotify";
/// Where someone who just signed in sees how it went.
const GUEST: &str = "/signed-in";
/// Which app of Spotify's this is, once for every household. People can't
/// share one: five can use it.
const APP: &str = "spotify_app";
const PEOPLE: &str = "spotify";
const PLAYED: &str = "spotify_lately";
const MOST_PEOPLE: usize = 5;

/// Where Spotify sends people. The app has to list the same.
pub const RETURN: &str = match option_env!("SPOTIFY_RETURN") {
    Some(at) => at,
    None => "https://rostimelk.github.io/knob-os/callback/",
};
const MAY: &str = "playlist-read-private%20playlist-read-collaborative%20user-read-recently-played";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const API: &str = "https://api.spotify.com/v1";

/// What Spotify gives someone to ask with works for an hour.
const WORKS: Duration = Duration::from_secs(3600);
const LOOK_AGAIN: Duration = Duration::from_secs(55 * 60);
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
    /// What they were until just now. Someone may still be looking at these.
    before: Vec<List>,
    guest: Guest,
    /// Someone has signed in with this app, so it's the right one.
    proven: bool,
    /// To ask with, and until when.
    works: Option<(String, Instant)>,
}

const EMPTY: Desk =
    Desk { app: App::None, secret: String::new(), lists: Vec::new(), before: Vec::new(), guest: Guest::None, proven: false, works: None };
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
    /// One of the lists was started here.
    Started(List),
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

impl List {
    /// Short for where it is.
    pub fn id(&self) -> u32 {
        self.uri.bytes().fold(0x811c_9dc5, |hash, b| (hash ^ b as u32).wrapping_mul(0x0100_0193))
    }
}

/// The playlist with that number, for the speakers to play.
pub fn start(id: u32) -> Option<List> {
    let list = desk(|d| d.lists.iter().chain(&d.before).find(|l| l.id() == id).cloned())?;
    _ = CAME.try_send(Came::Started(list.clone()));
    Some(list)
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
}

/// Something that was played, and by whom. Spotify only says it of the last
/// fifty songs, so the knob remembers.
#[derive(Clone, PartialEq, Debug)]
struct Played {
    /// In seconds since 1970.
    at: i64,
    /// The `id` of everyone who did.
    who: Vec<String>,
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
    /// The latest first.
    played: Vec<Played>,
    /// What the knob shows as a code, for the address it had then.
    at: Option<Ipv4Addr>,
}

impl<'a, N: Net, M: Memory> Spotify<'a, N, M> {
    pub fn new(net: &'a N, memory: M, random: fn() -> u32) -> Self {
        let read = |key| memory.get(key).unwrap_or_default();
        let people: Vec<_> = (read(PEOPLE).split('\0').map(String::from).collect::<Vec<_>>().as_chunks().0.iter())
            .map(|[id, name, keeps]| Person { id: id.clone(), name: name.clone(), keeps: keeps.clone() })
            .collect();
        let played = (read(PLAYED).split('\0').map(String::from).collect::<Vec<_>>().as_chunks().0.iter())
            .map(|[at, who, uri, title, cover]| Played {
                at: at.parse().unwrap_or(0),
                who: who.split(',').map(String::from).collect(),
                uri: uri.clone(),
                title: title.clone(),
                cover: cover.clone(),
            })
            .collect();
        let app = memory.get(APP).or(option_env!("SPOTIFY_APP").filter(|id| !id.is_empty()).map(String::from));
        desk(|d| (d.app, d.proven) = (app.map_or(App::None, App::Known), !people.is_empty()));
        let mut spotify = Spotify { net, memory, random, people, played, at: None };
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
        let all: Vec<_> = (self.played.iter())
            .map(|p| format!("{}\0{}\0{}\0{}\0{}", p.at, p.who.join(","), p.uri, p.title, p.cover))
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
        checked(self.net.fetch(ask).await)
    }

    async fn tokens(&self, with: &str) -> Result<Tokens, Failed> {
        let App::Known(app) = desk(|d| d.app.clone()) else { return Err(Failed::Later) };
        let answer = self.fetch(&trade(&format!("client_id={app}&{with}"))).await?;
        let works = json::text(answer.text(), "access_token").ok_or(Failed::Later)?;
        Ok(Tokens { works, keeps: json::text(answer.text(), "refresh_token") })
    }

    async fn get(&self, token: &str, path: &str) -> Result<Answer, Failed> {
        checked(ask(self.net, token, path).await)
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
        self.people.retain(|p| p.id != id);
        self.people.push(Person { id, name: name.clone(), keeps });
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

    /// What everyone played lately, the latest first. Until that's a few, also
    /// what else they have.
    pub async fn lists(&mut self) -> Result<Vec<List>, Failed> {
        let lists = self.gather().await?;
        desk(|d| d.before = core::mem::replace(&mut d.lists, lists.clone()));
        Ok(lists)
    }

    async fn gather(&mut self) -> Result<Vec<List>, Failed> {
        let mut own = Vec::<List>::new();
        let mut later = false;
        for mut person in core::mem::take(&mut self.people) {
            match self.look(&mut person).await {
                Ok(lists) => lists.into_iter().for_each(|l| {
                    if !own.iter().any(|o| o.uri == l.uri) {
                        own.push(l);
                    }
                }),
                Err(Failed::Gone) => continue,
                Err(_) => later = true,
            }
            self.people.push(person);
        }
        self.forget();
        self.save();
        if self.people.is_empty() {
            return Ok(Vec::new());
        }
        if later && own.is_empty() {
            return Err(Failed::Later);
        }
        let liked = List {
            kind: Kind::Liked,
            title: "Liked Songs".into(),
            uri: LIKED.into(),
            about: "On your speakers\u{2019} account".into(),
            cover: String::new(),
        };
        let played = self.played.iter().map(|p| {
            let kind = kind(&p.uri);
            // Theirs could have a new name.
            let (title, cover) = own.iter().find(|l| l.uri == p.uri).map_or((&p.title, &p.cover), |l| (&l.title, &l.cover));
            let name = match &p.who[..] {
                [one] => self.people.iter().find(|p| p.id == *one).map(|p| p.name.as_str()),
                _ => None,
            };
            List { kind, title: title.clone(), uri: p.uri.clone(), about: about(kind, &p.uri, name), cover: cover.clone() }
        });
        let mut out: Vec<_> = core::iter::once(liked).chain(played).take(MAX_LISTS).collect();
        for l in own {
            if out.len() > FEW {
                break;
            }
            if !out.iter().any(|o| o.uri == l.uri) {
                out.push(l);
            }
        }
        Ok(out)
    }

    /// Finds out what someone has, and what they played since last time.
    async fn look(&mut self, person: &mut Person) -> Result<Vec<List>, Failed> {
        let tokens = self.tokens(&format!("grant_type=refresh_token&refresh_token={}", escape(&person.keeps))).await?;
        if let Some(keeps) = tokens.keeps {
            person.keeps = keeps;
        }
        desk(|d| d.works = Some((tokens.works.clone(), Instant::now() + WORKS)));
        let answer = self.get(&tokens.works, &format!("/me/playlists?limit={MAX_LISTS}")).await.map_err(|_| Failed::Later)?;
        let own = parse(answer.text(), &person.name);
        // Those who signed in before the knob asked for this have to again.
        let lately = self.get(&tokens.works, "/me/player/recently-played?limit=50").await;
        for (at, mut list) in lately.map(|a| recent(a.text())).unwrap_or_default() {
            if let Some(l) = own.iter().find(|l| l.uri == list.uri) {
                (list.title, list.cover) = (l.title.clone(), l.cover.clone());
            } else if list.kind == Kind::Playlist
                // Spotify's own get a new cover now and then.
                && let Some(new) = look_up(self.net, &list.uri).await
            {
                (list.title, list.cover) = new;
            }
            self.remember(at, &person.id, list);
        }
        Ok(own)
    }

    fn remember(&mut self, at: i64, who: &str, list: List) {
        let List { uri, mut title, mut cover, .. } = list;
        let mut all = Vec::from([String::from(who)]);
        let mut latest = at;
        if let Some(i) = self.played.iter().position(|p| p.uri == uri) {
            let old = self.played.remove(i);
            latest = latest.max(old.at);
            all.extend(old.who.into_iter().filter(|w| w != who));
            if title.is_empty() {
                (title, cover) = (old.title, old.cover);
            }
        }
        // Nobody can choose what has no name.
        if !title.is_empty() {
            self.played.push(Played { at: latest, who: all, uri, title, cover });
        }
    }

    /// It was started here. Spotify doesn't count what speakers play by
    /// themselves.
    pub fn started(&mut self, list: List) {
        let next = self.played.iter().map(|p| p.at).max().unwrap_or(0) + 1;
        if list.kind != Kind::Liked {
            // It could have been any of them, unless one is known for it.
            let known = self.played.iter().find(|p| p.uri == list.uri).map(|p| p.who.clone());
            for who in known.unwrap_or_else(|| self.people.iter().map(|p| p.id.clone()).collect()) {
                self.remember(next, &who, list.clone());
            }
            self.save();
        }
    }

    /// What nobody played for long, or whose people have gone. It goes by when
    /// they last played anything, so nothing is lost over a holiday.
    fn forget(&mut self) {
        let Spotify { played, people, .. } = self;
        let latest = played.iter().map(|p| p.at).max().unwrap_or(0);
        played.iter_mut().for_each(|p| p.who.retain(|w| people.iter().any(|p| p.id == *w)));
        played.retain(|p| !p.who.is_empty() && latest - p.at < LATELY);
        played.sort_by_key(|p| core::cmp::Reverse(p.at));
        played.truncate(MAX_LISTS);
    }

}

async fn ask(net: &impl Net, token: &str, path: &str) -> Result<Answer, Trouble> {
    let key = format!("Bearer {token}");
    let url = format!("{API}{path}");
    net.fetch(&Ask { headers: &[("Authorization", &key)], limit: 512 * 1024, wait: WAIT, ..Ask::get(&url) }).await
}

fn checked(answer: Result<Answer, Trouble>) -> Result<Answer, Failed> {
    let answer = answer.map_err(|_| Failed::Later)?;
    match answer.status {
        200..300 => Ok(answer),
        // Any other complaint isn't about them, and could be over soon.
        400 if json::text(answer.text(), "error").as_deref() == Some("invalid_grant") => Err(Failed::Gone),
        403 => Err(Failed::Uninvited),
        _ => Err(Failed::Later),
    }
}

/// Title and picture, as anyone gets to know them, also of playlists Spotify
/// keeps from apps.
async fn look_up(net: &impl Net, uri: &str) -> Option<(String, String)> {
    let url = format!("https://open.spotify.com/oembed?url={uri}");
    let answer = net.fetch(&Ask { wait: WAIT, ..Ask::get(&url) }).await.ok().filter(Answer::ok)?;
    let title = json::text(answer.text(), "title")?;
    Some((title, json::text(answer.text(), "thumbnail_url").unwrap_or_default()))
}

fn works() -> Option<String> {
    desk(|d| d.works.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(works, _)| works.clone()))
}

pub fn signed_in() -> bool {
    works().is_some()
}

/// Of tracks, by their ids, where their pictures are. One question for all of
/// them if someone is signed in, otherwise one for each.
pub async fn pictures(net: &impl Net, tracks: &[&str]) -> Vec<(String, String)> {
    let mut all = Vec::new();
    let mut found = |track: &str, picture: String| {
        if !picture.is_empty() {
            all.push((track.into(), picture));
        }
    };
    if let Some(works) = works()
        && let Ok(answer) = checked(ask(net, &works, &format!("/tracks?market=from_token&ids={}", tracks.join(","))).await)
    {
        // In the order they were asked for, also those with another id here.
        for (track, about) in tracks.iter().zip(json::own(answer.text(), "tracks").map(json::items).into_iter().flatten()) {
            found(track, json::own(about, "album").map(cover).unwrap_or_default());
        }
        return all;
    }
    for track in tracks {
        found(track, look_up(net, &format!("spotify:track:{track}")).await.unwrap_or_default().1);
    }
    all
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
/// Four weeks, in seconds.
const LATELY: i64 = 28 * 86_400;
/// Fewer than this isn't much of a choice.
const FEW: usize = 6;

fn kind(uri: &str) -> Kind {
    if uri.starts_with("spotify:playlist:") { Kind::Playlist } else { Kind::Album }
}

/// Without a name it's several people's.
fn about(kind: Kind, uri: &str, whose: Option<&str>) -> String {
    let what = if kind == Kind::Album { "Album" } else { "Playlist" };
    match whose {
        None => what.into(),
        Some(name) if MADE_FOR.iter().any(|m| uri.starts_with(m)) => format!("Made for {name}"),
        Some(name) => format!("{what} · {name}"),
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
            let about = about(Kind::Playlist, &uri, Some(whose));
            Some(List { kind: Kind::Playlist, title: own("name")?, uri, about, cover: cover(item) })
        })
        .collect()
}

/// From what it says of the songs they heard last: where those were played
/// from, and when, the latest first. Playlists don't come with a name.
fn recent(answer: &str) -> Vec<(i64, List)> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    let mut out = Vec::<(i64, List)>::new();
    for item in json::items(all) {
        let Some(uri) = json::own(item, "context").and_then(|c| json::own(c, "uri")).and_then(json::plain) else { continue };
        if out.iter().any(|(_, l)| l.uri == uri) {
            continue;
        }
        let kind = kind(&uri);
        let mut list = List { kind, title: String::new(), about: String::new(), uri, cover: String::new() };
        if kind == Kind::Album {
            let album = json::own(item, "track").and_then(|t| json::own(t, "album"));
            let Some(album) = album.filter(|_| list.uri.starts_with("spotify:album:")) else { continue };
            list.title = json::own(album, "name").and_then(json::plain).unwrap_or_default();
            list.cover = cover(album);
        }
        out.push((json::own(item, "played_at").and_then(json::plain).and_then(|t| moment(&t)).unwrap_or(0), list));
    }
    out
}

/// `2026-12-30T18:04:59.123Z`, in seconds since 1970.
fn moment(text: &str) -> Option<i64> {
    let part = |range: core::ops::Range<usize>| text.get(range)?.parse::<u8>().ok();
    let day = days(text.get(..4)?.parse().ok()?, part(5..7)?, part(8..10)?);
    Some(((day * 24 + part(11..13)? as i64) * 60 + part(14..16)? as i64) * 60 + part(17..19)? as i64)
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
            Either::First(Came::Started(list)) => spotify.started(list),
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
    tell(News::Playlists { who: spotify.names(), lists: lists.iter().map(|l| (l.id(), l.title.clone(), l.about.clone())).collect() }).await;
    if !spotify.people.is_empty() {
        tell(News::Account(Account::Someone)).await;
    }
    let wanted: Vec<_> = lists.iter().map(|l| l.cover.as_str()).collect();
    let mut missing = Vec::new();
    for (i, l) in lists.iter().enumerate() {
        let here = if l.kind == Kind::Liked { Some(LIKED_SONGS) } else { shelf.find(&l.cover) };
        match here {
            Some(image) => tell(News::Cover(i as u8, image)).await,
            None if l.cover.is_empty() => {}
            None => missing.push((i, l.cover.as_str())),
        }
    }
    for some in missing.chunks(3) {
        let answers = join_array([0, 1, 2].map(async |i| {
            let light = lighter(some.get(i)?.1, Size::Large);
            spotify.net.fetch(&Ask { limit: 1024 * 1024, wait: WAIT, ..Ask::get(&light) }).await.ok().filter(Answer::ok)
        }))
        .await;
        for ((i, name), answer) in some.iter().zip(answers) {
            if let Some(image) = answer.and_then(|a| shelf.put(name, &a.body, &wanted)) {
                tell(News::Cover(*i as u8, image)).await;
            }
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
