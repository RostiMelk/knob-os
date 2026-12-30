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
use shell::services::{Account, MAX_LISTS};

use crate::art::Shelf;
use crate::json;
use crate::link::{News, tell};
use crate::net::{Answer, Ask, Net, Trouble};
use crate::portal::{self, field};
use crate::Memory;

/// Where the button on that page leads.
pub const PORT: u16 = 8888;
const PAGE: &str = "/spotify";
/// Which app of Spotify's this is, once for every household. People can't
/// share one: five can use it.
const APP: &str = "spotify_app";
const PEOPLE: &str = "spotify";
const MOST_PEOPLE: usize = 5;

/// Where Spotify sends people. The app has to list the same.
pub const RETURN: &str = match option_env!("SPOTIFY_RETURN") {
    Some(at) => at,
    None => "https://rostimelk.github.io/knob-os/callback/",
};
const MAY: &str = "playlist-read-private%20playlist-read-collaborative";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const API: &str = "https://api.spotify.com/v1";

const LOOK_AGAIN: Duration = Duration::from_secs(3600);
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// What pages and the speakers need to know of it.
struct Desk {
    app: String,
    /// Only who has this can use what Spotify gives the phone.
    secret: String,
    lists: Vec<List>,
    /// Someone has signed in with this app, so it's the right one.
    proven: bool,
}

const EMPTY: Desk = Desk { app: String::new(), secret: String::new(), lists: Vec::new(), proven: false };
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

#[derive(Clone, PartialEq, Debug)]
pub struct List {
    pub title: String,
    pub uri: String,
    pub whose: String,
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
    match (method, path) {
        ("GET", PAGE) => {
            let (app, secret, proven) = desk(|d| (d.app.clone(), d.secret.clone(), d.proven));
            if app.is_empty() || query == "app" && !proven {
                return page("200 OK", APP_PAGE.replace("{return}", RETURN).into());
            }
            let to = authorize(&app, &secret, us);
            if !proven {
                // With the wrong id Spotify only shows an error, and there'd be
                // no way back.
                let links = format!(
                    "<a class=\"main\" href=\"{}\">Continue to Spotify</a>\
                     <p><a href=\"{PAGE}?app\">Use another Client ID</a></p>",
                    to.replace('&', "&amp;")
                );
                return page("200 OK", said("Sign in to Spotify", "The knob gets to see your playlists, and nothing else.", &links).into());
            }
            Some(Page { status: "302 Found", to, body: "".into() })
        }
        // Once it works, no page someone happens to open can break it.
        ("POST", PAGE) if !desk(|d| d.proven) => {
            // 32 letters and digits, and nothing that could go anywhere else.
            let id = field(body, "id").map(|id| String::from(id.trim()));
            match id.filter(|id| (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())) {
                Some(id) => {
                    desk(|d| d.app = id.clone());
                    _ = CAME.try_send(Came::App(id));
                    Some(Page { status: "303 See Other", to: PAGE.into(), body: "".into() })
                }
                None => page("400 Bad Request", said("That isn\u{2019}t a Client ID", "Go back and copy it once more.", "").into()),
            }
        }
        ("GET", "/callback") => match field(query, "code").filter(|c| !c.is_empty()) {
            Some(code) => {
                _ = CAME.try_send(Came::Someone(code));
                page("200 OK", said("You\u{2019}re in", "Your playlists are on their way to the knob.", "").into())
            }
            None => page("400 Bad Request", said("That didn\u{2019}t work", "Scan the code on the knob again.", "").into()),
        },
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

const APP_PAGE: &str = include_str!("spotify.html");

fn said(title: &str, about: &str, more: &str) -> String {
    let style = &APP_PAGE[..APP_PAGE.find("<main>").unwrap_or(0)];
    format!("{style}<main><h1>{title}</h1><p>{about}</p>{more}</main>")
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

#[derive(PartialEq, Debug)]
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
        let saved = memory.get(PEOPLE).unwrap_or_default();
        let mut parts = saved.split('\0').map(String::from);
        let mut people = Vec::new();
        while let (Some(id), Some(name), Some(keeps)) = (parts.next(), parts.next(), parts.next()) {
            people.push(Person { id, name, keeps });
        }
        let app = memory.get(APP).or(option_env!("SPOTIFY_APP").map(String::from)).unwrap_or_default();
        desk(|d| (d.app, d.proven) = (app, !people.is_empty()));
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
        let body = format!("client_id={}&{with}", desk(|d| d.app.clone()));
        let answer = self
            .fetch(&Ask {
                method: "POST",
                headers: &[("Content-Type", "application/x-www-form-urlencoded")],
                body: body.as_bytes(),
                wait: WAIT,
                ..Ask::get(TOKEN)
            })
            .await?;
        let works = json::text(answer.text(), "access_token").ok_or(Failed::Later)?;
        Ok(Tokens { works, keeps: json::text(answer.text(), "refresh_token") })
    }

    async fn get(&self, token: &str, path: &str) -> Result<Answer, Failed> {
        let key = format!("Bearer {token}");
        let url = format!("{API}{path}");
        self.fetch(&Ask { headers: &[("Authorization", &key)], limit: 256 * 1024, wait: WAIT, ..Ask::get(&url) }).await
    }

    /// Lets someone in, by what Spotify gave them for us.
    pub async fn welcome(&mut self, code: &str) -> Result<(), Failed> {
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
        let name = name.split(' ').next().unwrap_or(&name).into();
        self.people.retain(|p| p.id != id);
        self.people.push(Person { id, name, keeps });
        if self.people.len() > MOST_PEOPLE {
            self.people.remove(0);
        }
        self.save();
        desk(|d| d.proven = true);
        self.renew();
        Ok(())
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
        let mut out = Vec::<List>::new();
        while out.len() < MAX_LISTS {
            let before = out.len();
            for list in all.iter_mut().filter_map(Iterator::next) {
                // The same one can be in several people's.
                match out.iter_mut().find(|l| l.uri == list.uri) {
                    Some(l) => l.whose.clear(),
                    None => out.push(list),
                }
            }
            if out.len() == before && all.iter().all(|l| l.len() == 0) {
                break;
            }
        }
        out.truncate(MAX_LISTS);
        if self.people.len() < 2 {
            out.iter_mut().for_each(|l| l.whose.clear());
        }
        Ok(out)
    }

    async fn lists_of(&self, person: &mut Person) -> Result<Vec<List>, Failed> {
        let tokens = self.tokens(&format!("grant_type=refresh_token&refresh_token={}", escape(&person.keeps))).await?;
        if let Some(keeps) = tokens.keeps {
            person.keeps = keeps;
        }
        let answer = self.get(&tokens.works, &format!("/me/playlists?limit={MAX_LISTS}")).await.map_err(|_| Failed::Later)?;
        Ok(parse(answer.text(), &person.name))
    }
}

const WAIT: Duration = Duration::from_secs(15);

/// From what Spotify says of someone's playlists.
pub fn parse(answer: &str, whose: &str) -> Vec<List> {
    let Some(all) = json::own(answer, "items") else { return Vec::new() };
    json::items(all)
        .filter_map(|item| {
            let own = |name| json::own(item, name).and_then(json::plain);
            // The smallest that isn't smaller than it's drawn. They come from
            // large to small, and not all of them say how large.
            let covers = json::own(item, "images").map(|i| json::items(i).collect::<Vec<_>>()).unwrap_or_default();
            let large = |i: &&&str| json::number(i, "width").is_none_or(|w| w >= crate::art::SIZE as f64);
            let cover = covers.iter().rev().find(large).and_then(|i| json::text(i, "url")).unwrap_or_default();
            let uri = own("uri").filter(|u| u.starts_with("spotify:playlist:"))?;
            Some(List { title: own("name")?, uri, whose: whose.into(), cover })
        })
        .collect()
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
            Either::First(Came::App(id)) => spotify.memory.set(APP, &id),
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
    tell(News::Playlists(lists.iter().map(|l| (l.title.clone(), l.whose.clone())).collect())).await;
    if !spotify.people.is_empty() {
        tell(News::Account(Account::Someone)).await;
    }
    for (i, l) in lists.iter().enumerate().filter(|(_, l)| !l.cover.is_empty()) {
        if !shelf.has(i, &l.cover) {
            let ask = Ask { limit: 1024 * 1024, wait: WAIT, ..Ask::get(&l.cover) };
            let Ok(answer) = spotify.net.fetch(&ask).await else { continue };
            shelf.put(i, &l.cover, &answer.body);
        }
        if let Some(image) = shelf.get(i, &l.cover) {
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
