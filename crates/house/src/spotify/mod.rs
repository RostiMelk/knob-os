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
mod find;
mod podcasts;

pub use api::{Failed, challenge, load, parse, shared};
pub use desk::{PAGE, Desk, RETURN};
pub use find::Found;
pub use podcasts::{Episode, Show, episodes, followed, fresh};

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embassy_futures::join::join;
use embassy_futures::select::{Either3, select3};
use embassy_time::{Duration, Instant, Timer};
use shell::assets::liked_songs;
use shell::gfx::Image;
use shell::{Account, Cover, Event, MAX_LISTS, MAX_PEOPLE};

use crate::art::{Shelf, Size, Sleeves};
use crate::base64::for_address;
use crate::boxed::{at_once, boxed};
use crate::form::escape;
use crate::link::{Album, Line, News, signed_out, tell};
use crate::memory::{pack, unpack};
use crate::net::{Net, Whereabouts, patience};
use crate::sonos::{Kind, LIKED, Playable};
use crate::{Key, Memory, json};
use api::{MAY, Me, ask, checked, get, look_up, me, recent, trade};
use desk::{App, Guest, Task};

/// Covers of playlists.
pub const COVERS_AT_ONCE: usize = 3;

const LOOK_AGAIN: Duration = Duration::from_secs(55 * 60);
const TRY_AGAIN: Duration = Duration::from_secs(60);
/// If all that's missing is a cover or two.
const LOOK_SOON: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, PartialEq, Debug)]
pub struct List {
    pub kind: Kind,
    pub title: String,
    pub uri: String,
    /// A line about it.
    pub about: String,
    pub cover: String,
    /// A bit for each of the people who play it, as in `Spotify::people`.
    pub whose: u8,
}

impl List {
    /// Short for where it is.
    pub fn id(&self) -> u32 {
        number(&self.uri)
    }

    fn playable(&self, first: usize) -> Playable {
        Playable { kind: self.kind, uri: self.uri.clone(), title: self.title.clone(), by: String::new(), first }
    }
}

/// Short for what's there.
pub(crate) fn number(uri: &str) -> u32 {
    uri.bytes().fold(0x811c_9dc5, |hash, b| (hash ^ b as u32).wrapping_mul(0x0100_0193))
}

#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    id: String,
    pub name: String,
    /// Where their picture is. It's asked for again after a restart.
    pub picture: String,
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
    /// The podcasts anyone follows.
    shows: Vec<Show>,
}

impl<'a, N: Net, M: Memory> Spotify<'a, N, M> {
    pub fn new(net: &'a N, memory: M, desk: &'a Desk, random: fn() -> u32) -> Self {
        let people: Vec<_> = (unpack(&memory.get(Key::People).unwrap_or_default()).into_iter())
            .map(|[id, name, keeps]| Person { id, name, picture: String::new(), keeps })
            .collect();
        let played = (unpack(&memory.get(Key::Played).unwrap_or_default()).into_iter())
            .map(|[at, who, uri, title, cover]| {
                Played { at: at.parse().unwrap_or(0), who: who.split(',').map(String::from).collect(), uri, title, cover }
            })
            .collect();
        let app = memory.get(Key::SpotifyApp);
        desk.with(|d| (d.app, d.people) = (app.map_or(App::None, App::Known), people.iter().map(|p| p.name.clone()).collect()));
        let mut spotify = Spotify { net, memory, desk, random, people, played, shows: Vec::new() };
        spotify.renew();
        spotify
    }

    fn renew(&mut self) {
        let bytes: Vec<u8> = (0..8).flat_map(|_| (self.random)().to_le_bytes()).collect();
        self.desk.with(|d| d.secret = for_address(&bytes));
    }

    fn save(&self) {
        self.desk.with(|d| d.people = self.people.iter().map(|p| p.name.clone()).collect());
        let people = self.people.iter().cloned().map(|Person { id, name, keeps, .. }| [id, name, keeps]);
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
        // Asking them once more is the only way to more.
        let may = json::text(answer.text(), "scope").unwrap_or_default();
        if !may.is_empty() && MAY.iter().any(|m| !may.split(' ').any(|may| may == *m)) {
            return Err(Failed::Gone);
        }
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
        let Me { id, name, picture } = me(self.net, &tokens.works).await?;
        self.people.retain(|p| p.id != id);
        self.people.push(Person { id, name: name.clone(), picture, keeps });
        if self.people.len() > MAX_PEOPLE {
            self.people.remove(0);
        }
        self.save();
        self.renew();
        Ok(name)
    }

    /// Forgets the one in that place, and what only they played.
    pub fn sign_out(&mut self, i: usize) {
        if i < self.people.len() {
            self.people.remove(i);
            self.forget();
            self.save();
            self.desk.left(self.people.is_empty());
        }
    }

    /// Who's signed in.
    pub fn people(&self) -> &[Person] {
        &self.people
    }

    pub fn shows(&self) -> &[Show] {
        &self.shows
    }

    /// What everyone played lately, the latest first. Until that's a few for
    /// each of them, also what else they have.
    pub async fn lists(&mut self) -> Result<Vec<List>, Failed> {
        let lists = self.gather().await?;
        self.desk.offer(lists.clone());
        Ok(lists)
    }

    async fn gather(&mut self) -> Result<Vec<List>, Failed> {
        // By whose they are.
        let mut own = Vec::<(String, List)>::new();
        self.shows.clear();
        let mut later = false;
        let mut i = 0;
        while let Some(person) = self.people.get(i).cloned() {
            let id = person.id.clone();
            match self.look(person).await {
                Ok(lists) => own.extend(lists.into_iter().map(|l| (id.clone(), l))),
                Err(Failed::Gone) => {
                    log::info!("Spotify: person {} has to sign in again", i + 1);
                    self.people.remove(i);
                    continue;
                }
                Err(failed) => {
                    log::info!("Spotify: person {}: {failed:?}", i + 1);
                    later = true;
                }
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
            whose: 0,
        };
        let mut out = Vec::from([liked]);
        for p in &self.played {
            // Theirs could have a new name.
            let (title, cover) = own.iter().find(|(_, l)| l.uri == p.uri).map_or((&p.title, &p.cover), |(_, l)| (&l.title, &l.cover));
            out.push(self.list(&p.uri, title.clone(), cover.clone(), &p.who));
        }
        let few = FEW.min(self.share());
        let mut have: Vec<_> = self.people.iter().map(|person| self.played.iter().filter(|p| p.who.contains(&person.id)).count()).collect();
        // One of each in turn.
        for round in 0..few {
            for (person, have) in self.people.iter().zip(&mut have).filter(|(_, have)| **have <= round) {
                let next = own.iter().find(|(who, l)| *who == person.id && !out.iter().any(|o| o.uri == l.uri));
                let Some((_, l)) = next else { continue };
                let who: Vec<_> = own.iter().filter(|(_, o)| o.uri == l.uri).map(|(who, _)| who.clone()).collect();
                out.push(self.list(&l.uri, l.title.clone(), l.cover.clone(), &who));
                *have += 1;
            }
        }
        out.truncate(MAX_LISTS);
        Ok(out)
    }

    fn list(&self, uri: &str, title: String, cover: String, who: &[String]) -> List {
        let kind = kind(uri);
        let mut theirs = (self.people.iter().enumerate()).filter(|(_, p)| who.contains(&p.id));
        let whose = theirs.clone().fold(0, |all, (i, _)| all | 1 << i);
        let name = theirs.next().map(|(_, p)| p.name.as_str()).filter(|_| theirs.next().is_none());
        List { kind, title, uri: uri.into(), about: about(kind, uri, name), cover, whose }
    }

    /// How many each of them can have.
    fn share(&self) -> usize {
        // The songs they liked are there, too.
        (MAX_LISTS - 1) / self.people.len().max(1)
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
        if let Ok(Me { name, picture, .. }) = me(self.net, &tokens.works).await
            && let Some(p) = self.people.iter_mut().find(|p| p.id == person.id)
        {
            (p.name, p.picture) = (name, picture);
        }
        for show in podcasts::follows(self.net, &tokens.works).await.unwrap_or_default() {
            if !self.shows.iter().any(|s| s.uri == show.uri) {
                self.shows.push(show);
            }
        }
        let answer = ask(self.net, &tokens.works, &format!("/me/playlists?limit={MAX_LISTS}")).await.map_err(|_| Failed::Later)?;
        let own = parse(answer.text());
        let lately = ask(self.net, &tokens.works, "/me/player/recently-played?limit=50").await.map(|a| recent(a.text()));
        let i = self.people.iter().position(|p| p.id == person.id).unwrap_or(0) + 1;
        log::info!("Spotify: person {i} of {} has {} playlists, and lately {:?}", self.people.len(), own.len(), lately.as_ref().map(Vec::len));
        for (at, mut list) in lately.unwrap_or_default() {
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

    /// Whoever signed in last wants this one here, too. Says what it's called.
    pub async fn add(&mut self, uri: &str) -> Option<String> {
        let who = self.people.last()?.id.clone();
        let (title, cover) = look_up(self.net, uri).await?;
        let next = self.next();
        self.remember(next, &who, List { kind: kind(uri), title: title.clone(), uri: uri.into(), about: String::new(), cover, whose: 0 });
        self.save();
        Some(title)
    }

    /// Later than anything that was played so far.
    fn next(&self) -> i64 {
        self.played.iter().map(|p| p.at).max().unwrap_or(0) + 1
    }

    /// It was started here. Spotify doesn't count what speakers play by
    /// themselves.
    pub fn started(&mut self, list: List) {
        let next = self.next();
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
        let share = self.share();
        let Spotify { played, people, .. } = self;
        let latest = played.iter().map(|p| p.at).max().unwrap_or(0);
        played.iter_mut().for_each(|p| p.who.retain(|w| people.iter().any(|p| p.id == *w)));
        played.retain(|p| !p.who.is_empty() && latest - p.at < LATELY);
        played.sort_by_key(|p| core::cmp::Reverse(p.at));
        let mut room: Vec<_> = people.iter().map(|p| (&p.id, share)).collect();
        played.retain(|p| {
            let mut some = false;
            for (_, room) in room.iter_mut().filter(|(id, _)| p.who.contains(id)) {
                some |= *room > 0;
                *room = room.saturating_sub(1);
            }
            some
        });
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
        Some(name) => format!("{what} by {name}"),
    }
}

/// Signs people in and keeps what they have up to date, for as long as the
/// knob is on.
pub async fn run<N: Net, M: Memory>(net: &N, memory: M, desk: &Desk, random: fn() -> u32) -> ! {
    join(keep(net, memory, desk, random), podcasts::answer(net, desk)).await.0
}

async fn keep<N: Net, M: Memory>(net: &N, memory: M, desk: &Desk, random: fn() -> u32) -> ! {
    let mut spotify = Spotify::new(net, memory, desk, random);
    let (mut shelf, mut faces, mut shows) = (Shelf::default(), Sleeves::default(), Shelf::default());
    let mut look_at = Instant::now();
    let mut told = Account::Unknown;
    let mut at = Whereabouts::default();
    loop {
        if net.address().is_none() {
            Timer::after(Duration::from_secs(2)).await;
            continue;
        }
        if at.changed(net).is_some() {
            look_at = Instant::now();
        }
        if !spotify.people.is_empty() && Instant::now() >= look_at {
            let lists = boxed(|| look(&mut spotify, &mut shelf, &mut faces)).await;
            look_at = Instant::now() + lists.min(boxed(|| podcasts::look(net, desk, &mut shows, &spotify.shows)).await);
        }
        let account = desk.account();
        if told != account {
            told = account;
            tell(Event::Account(account)).await;
        }
        // The address can change meanwhile.
        let next = Instant::now() + Duration::from_secs(10);
        match select3(desk.next(), signed_out(), Timer::at(next)).await {
            Either3::First(Task::Check(id)) => boxed(|| spotify.check(&id)).await,
            Either3::First(Task::Started(list)) => spotify.started(list),
            Either3::First(Task::Add(uri)) => {
                let title = boxed(|| spotify.add(&uri)).await;
                if title.is_some() {
                    look_at = Instant::now();
                }
                desk.added(title);
            }
            Either3::First(Task::Welcome(code)) => {
                told = Account::Busy;
                tell(Event::Account(told)).await;
                if boxed(|| spotify.welcome(&code)).await.is_ok() {
                    look_at = Instant::now();
                }
            }
            Either3::Second(i) => {
                spotify.sign_out(i as usize);
                look_at = Instant::now();
            }
            Either3::Third(()) => {}
        }
    }
}

/// Tells the playlists and then what everything looks like. Returns when to do
/// it again.
async fn look<N: Net, M: Memory>(spotify: &mut Spotify<'_, N, M>, shelf: &mut Shelf, faces: &mut Sleeves) -> Duration {
    let Ok(lists) = spotify.lists().await else { return TRY_AGAIN };
    let album = |l: &List| Album { id: l.id(), line: Line { title: l.title.clone(), about: l.about.clone() }, whose: l.whose };
    let people = spotify.people.iter().map(|p| p.name.clone()).collect();
    tell(News::Playlists { people, lists: lists.iter().map(album).collect() }).await;
    let account = spotify.desk.account();
    tell(Event::Account(account)).await;
    for (i, person) in spotify.people.iter().enumerate().filter(|(_, p)| !p.picture.is_empty()) {
        if faces.find(&person.picture, Size::Small).is_none()
            && let Some(jpeg) = get(spotify.net, &person.picture).await
        {
            faces.put(&person.picture, &jpeg);
        }
        if let Some(small) = faces.find(&person.picture, Size::Small) {
            tell(Event::Face(i as u8, Cover { small, large: faces.find(&person.picture, Size::Large) })).await;
        }
    }
    let wanted: Vec<_> = lists.iter().map(|l| l.cover.as_str()).collect();
    let mut missing = Vec::new();
    for (i, l) in lists.iter().enumerate() {
        let here = if l.kind == Kind::Liked { Some(liked_songs()) } else { shelf.find(&l.cover) };
        match here {
            Some(image) => tell(Event::Cover(i as u8, image)).await,
            None if l.cover.is_empty() => {}
            None => missing.push((i, l.cover.as_str())),
        }
    }
    fetch(spotify.net, shelf, &missing, &wanted, |i, image| Event::Cover(i as u8, image)).await
}

/// Gets the covers that are missing. Returns when to look again.
async fn fetch<T: Copy>(net: &impl Net, shelf: &mut Shelf, missing: &[(T, &str)], wanted: &[&str], event: impl Fn(T, Image) -> Event<'static>) -> Duration {
    let mut next = LOOK_AGAIN;
    for some in missing.chunks(COVERS_AT_ONCE) {
        let load = async |i: usize| load(net, some.get(i)?.1, Size::Large).await;
        let jpegs = at_once::<COVERS_AT_ONCE, _>(load).await;
        for ((of, name), jpeg) in some.iter().zip(jpegs) {
            patience().await;
            match jpeg.and_then(|j| shelf.put(name, &j, wanted)) {
                Some(image) => tell(event(*of, image)).await,
                None => {
                    log::warn!("no cover from {}", name.split('/').nth(2).unwrap_or_default());
                    next = LOOK_SOON;
                }
            }
        }
    }
    next
}
