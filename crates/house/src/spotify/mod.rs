//! Everyone's playlists. People sign in on their phone, as Spotify wants it
//! for apps that can't keep a secret ("PKCE"). The music itself comes from the
//! speakers, which have an account of their own.
//!
//! 1. The knob shows a code that leads to `/spotify` on the knob.
//! 2. That sends the phone on to Spotify, where its owner agrees.
//! 3. Spotify sends the phone to a page on the web, `docs/callback`, as it only
//!    goes to safe addresses. That page has a button back to the knob.
//! 4. The knob trades what the button brought for a token that keeps working.

mod api;
mod desk;

pub use api::{Failed, challenge, load, parse};
pub use desk::{Desk, RETURN};

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embassy_futures::join::join_array;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use shell::assets::LIKED_SONGS;
use shell::{Account, Event, MAX_LISTS};

use crate::art::{Shelf, Size};
use crate::form::escape;
use crate::link::{Line, News, tell};
use crate::memory::{pack, unpack};
use crate::net::Net;
use crate::sonos::{Kind, LIKED, Playable};
use crate::{Key, Memory, json, qr};
use api::{ask, checked, letters, look_up, recent, trade};
use desk::{App, Guest, PAGE, Task};

/// Covers of playlists.
pub const COVERS_AT_ONCE: usize = 3;
const MOST_PEOPLE: usize = 5;

const LOOK_AGAIN: Duration = Duration::from_secs(55 * 60);
const TRY_AGAIN: Duration = Duration::from_secs(60);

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

    fn playable(&self) -> Playable {
        Playable { kind: self.kind, uri: self.uri.clone(), title: self.title.clone() }
    }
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

struct Tokens {
    works: String,
    keeps: Option<String>,
}

pub struct Spotify<'a, N, M> {
    net: &'a N,
    memory: M,
    desk: &'a Desk,
    random: fn() -> u32,
    people: Vec<Person>,
    /// The latest first.
    played: Vec<Played>,
}

impl<'a, N: Net, M: Memory> Spotify<'a, N, M> {
    pub fn new(net: &'a N, memory: M, desk: &'a Desk, random: fn() -> u32) -> Self {
        let people: Vec<_> = (unpack(&memory.get(Key::People).unwrap_or_default()).into_iter())
            .map(|[id, name, keeps]| Person { id, name, keeps })
            .collect();
        let played = (unpack(&memory.get(Key::Played).unwrap_or_default()).into_iter())
            .map(|[at, who, uri, title, cover]| {
                Played { at: at.parse().unwrap_or(0), who: who.split(',').map(String::from).collect(), uri, title, cover }
            })
            .collect();
        // Theirs is empty if they took it back.
        let ids = [memory.get(Key::SpotifyApp), option_env!("SPOTIFY_APP").map(String::from)];
        let app = ids.into_iter().flatten().find(|id| !id.is_empty());
        desk.with(|d| (d.app, d.signed_in) = (app.map_or(App::None, App::Known), !people.is_empty()));
        let mut spotify = Spotify { net, memory, desk, random, people, played };
        spotify.renew();
        spotify
    }

    fn renew(&mut self) {
        let bytes: Vec<u8> = (0..8).flat_map(|_| (self.random)().to_le_bytes()).collect();
        self.desk.with(|d| d.secret = letters(&bytes));
    }

    fn save(&self) {
        self.desk.with(|d| d.signed_in = !self.people.is_empty());
        let people = self.people.iter().cloned().map(|Person { id, name, keeps }| [id, name, keeps]);
        self.memory.set(Key::People, &pack(people));
        let played = (self.played.iter().cloned())
            .map(|Played { at, who, uri, title, cover }| [at.to_string(), who.join(","), uri, title, cover]);
        self.memory.set(Key::Played, &pack(played));
    }

    /// Finds out whether Spotify knows an app, by asking for something with it
    /// that nobody has. If there's no telling, it's believed.
    pub async fn check(&mut self, id: &str) {
        let body = format!("client_id={id}&grant_type=authorization_code&code=x&redirect_uri={}&code_verifier=x", escape(RETURN));
        let wrong = (trade(self.net, &body).await)
            .is_ok_and(|a| json::text(a.text(), "error").as_deref() == Some("invalid_client"));
        if !wrong {
            self.memory.set(Key::SpotifyApp, id);
        }
        self.desk.with(|d| d.app = if wrong { App::Wrong } else { App::Known(id.into()) });
    }

    async fn tokens(&self, with: &str) -> Result<Tokens, Failed> {
        let App::Known(app) = self.desk.with(|d| d.app.clone()) else { return Err(Failed::Later) };
        let answer = checked(trade(self.net, &format!("client_id={app}&{with}")).await)?;
        let works = json::text(answer.text(), "access_token").ok_or(Failed::Later)?;
        Ok(Tokens { works, keeps: json::text(answer.text(), "refresh_token") })
    }

    pub async fn welcome(&mut self, code: &str) -> Result<(), Failed> {
        let came = self.let_in(code).await;
        self.desk.with(|d| d.guest = match &came {
            Ok(name) => Guest::In(name.clone()),
            Err(failed) => Guest::Out(*failed),
        });
        came.map(|_| ())
    }

    async fn let_in(&mut self, code: &str) -> Result<String, Failed> {
        let secret = self.desk.with(|d| d.secret.clone());
        let with =
            format!("grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={secret}", escape(code), escape(RETURN));
        let tokens = self.tokens(&with).await?;
        let keeps = tokens.keeps.ok_or(Failed::Later)?;
        let me = ask(self.net, &tokens.works, "/me").await?;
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
        self.desk.offer(lists.clone());
        Ok(lists)
    }

    async fn gather(&mut self) -> Result<Vec<List>, Failed> {
        let mut own = Vec::<List>::new();
        let mut later = false;
        let mut i = 0;
        while let Some(person) = self.people.get(i).cloned() {
            match self.look(person).await {
                Ok(lists) => lists.into_iter().for_each(|l| {
                    if !own.iter().any(|o| o.uri == l.uri) {
                        own.push(l);
                    }
                }),
                Err(Failed::Gone) => {
                    self.people.remove(i);
                    continue;
                }
                Err(_) => later = true,
            }
            i += 1;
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
    async fn look(&mut self, person: Person) -> Result<Vec<List>, Failed> {
        let tokens = self.tokens(&format!("grant_type=refresh_token&refresh_token={}", escape(&person.keeps))).await?;
        if let Some(keeps) = tokens.keeps
            && let Some(p) = self.people.iter_mut().find(|p| p.id == person.id)
        {
            // Right away: the old one is of no use anymore, should the knob be
            // unplugged now.
            p.keeps = keeps;
            self.save();
        }
        self.desk.lend(tokens.works.clone());
        let answer = ask(self.net, &tokens.works, &format!("/me/playlists?limit={MAX_LISTS}")).await.map_err(|_| Failed::Later)?;
        let own = parse(answer.text(), &person.name);
        // Those who signed in before the knob asked for this have to again.
        let lately = ask(self.net, &tokens.works, "/me/player/recently-played?limit=50").await;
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

/// Spotify makes these for one person, and their addresses all start alike.
const MADE_FOR: [&str; 2] = ["spotify:playlist:37i9dQZEVX", "spotify:playlist:37i9dQZF1E"];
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

/// Signs people in and keeps their playlists up to date, for as long as the
/// knob is on.
pub async fn run<N: Net, M: Memory>(net: &N, memory: M, desk: &Desk, random: fn() -> u32) -> ! {
    let mut spotify = Spotify::new(net, memory, desk, random);
    let mut shelf = Shelf::default();
    let mut look_at = Instant::now();
    let mut told = Account::Unknown;
    let mut at = None;
    loop {
        let Some(us) = net.address() else {
            Timer::after(Duration::from_secs(2)).await;
            continue;
        };
        if at != Some(us) {
            at = Some(us);
            // Leaked, as the interface may keep it. It's rarely a new address.
            tell(Event::SignIn(Box::leak(Box::new(qr::draw(&format!("http://{us}{PAGE}")))))).await;
            look_at = Instant::now();
        }
        if !spotify.people.is_empty() && Instant::now() >= look_at {
            look_at = Instant::now() + look(&mut spotify, &mut shelf).await;
        }
        let account = desk.account();
        if told != account {
            told = account;
            tell(Event::Account(account)).await;
        }
        // The address can change meanwhile.
        let next = Instant::now() + Duration::from_secs(10);
        match select(desk.next(), Timer::at(next)).await {
            Either::First(Task::Check(id)) => spotify.check(&id).await,
            Either::First(Task::Started(list)) => spotify.started(list),
            Either::First(Task::Welcome(code)) => {
                told = Account::Busy;
                tell(Event::Account(told)).await;
                if spotify.welcome(&code).await.is_ok() {
                    look_at = Instant::now();
                }
            }
            Either::Second(()) => {}
        }
    }
}

/// Tells the playlists and then their covers. Returns when to do it again.
async fn look<N: Net, M: Memory>(spotify: &mut Spotify<'_, N, M>, shelf: &mut Shelf) -> Duration {
    let Ok(lists) = spotify.lists().await else { return TRY_AGAIN };
    let lines = lists.iter().map(|l| (l.id(), Line { title: l.title.clone(), about: l.about.clone() })).collect();
    tell(News::Playlists { who: spotify.names(), lists: lines }).await;
    let account = spotify.desk.account();
    tell(Event::Account(account)).await;
    let wanted: Vec<_> = lists.iter().map(|l| l.cover.as_str()).collect();
    let mut missing = Vec::new();
    for (i, l) in lists.iter().enumerate() {
        let here = if l.kind == Kind::Liked { Some(LIKED_SONGS) } else { shelf.find(&l.cover) };
        match here {
            Some(image) => tell(Event::Cover(i as u8, image)).await,
            None if l.cover.is_empty() => {}
            None => missing.push((i, l.cover.as_str())),
        }
    }
    for some in missing.chunks(COVERS_AT_ONCE) {
        let load = async |i: usize| load(spotify.net, some.get(i)?.1, Size::Large).await;
        let jpegs = join_array(core::array::from_fn::<_, COVERS_AT_ONCE, _>(load)).await;
        for ((i, name), jpeg) in some.iter().zip(jpegs) {
            if let Some(image) = jpeg.and_then(|j| shelf.put(name, &j, &wanted)) {
                tell(Event::Cover(*i as u8, image)).await;
            }
        }
    }
    LOOK_AGAIN
}
