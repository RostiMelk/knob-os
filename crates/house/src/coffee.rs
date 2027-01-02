//! Who made coffee at the office and who drank it, which is in Sanity: the
//! people in one project, and every pot and cup in another.
//!
//! A year of those is a lot to ask for, so after the first time it's only what
//! has changed since, and how many there are. If that isn't how many the knob
//! knows, some are gone or not from here anymore, and it starts over.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_futures::join::join;
use embassy_futures::select::select;
use embassy_futures::yield_now;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use shell::assets::{TEXT_18, paint_cups};
use shell::{Coffee, Event, MAX_COLLEAGUES, OFFICES, TILE, Tally, Token};

use crate::art::Shelf;
use crate::boxed::at_once;
use crate::link::{News, brewed, tell};
use crate::memory::{pack, unpack};
use crate::net::{Ask, Net, patience};
use crate::outside::utc;
use crate::spotify::number;
use crate::zone::{self, Date, Zone, days, moment};
use crate::{Key, Memory, json};

const PEOPLE: &str = "https://r3dzy7he.api.sanity.io/v2026-02-01/data/query/production";
const LOGS: &str = "https://j7764jbe.api.sanity.io/v2026-02-01/data/query/production";
const WRITES: &str = "https://j7764jbe.api.sanity.io/v2026-02-01/data/mutate/production";

const DAY: i64 = 86_400;
pub const PAGE: usize = 400;
/// How long someone can still take back what they said.
pub const TAKE_BACK: Duration = Duration::from_secs(7);
/// Someone who looks gets what's new this often, and new people less so.
const FRESH: Duration = Duration::from_secs(25);
const PEOPLE_FRESH: Duration = Duration::from_secs(3600);
const TRY_AGAIN: Duration = Duration::from_secs(10);
/// Without a network, more than an office drinks in a day is forgotten.
const MOST_WAITING: usize = 48;
pub const FACES_AT_ONCE: usize = 2;

/// `shell::Office`
#[derive(Clone, PartialEq, Debug)]
pub struct Office {
    pub which: Option<u8>,
    pub token: Token,
    pub waiting: u8,
    pub people: Option<Vec<Drinker>>,
}

/// `shell::Colleague`
#[derive(Clone, PartialEq, Debug)]
pub struct Drinker {
    pub id: u32,
    pub name: String,
    pub tally: Option<Tally>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    id: String,
    pub name: String,
    /// Where their picture is, if they have one.
    picture: String,
}

impl Person {
    /// What the interface knows them by.
    pub fn number(&self) -> u32 {
        number(&self.id)
    }
}

/// By name, which is how someone learns how far away they are.
pub fn people(answer: &str) -> Option<Vec<Person>> {
    let mut all: Vec<_> = json::items(json::inside(answer, "result")?)
        .filter_map(|p| {
            let name = spelled(&json::text(p, "name")?);
            Some(Person { id: json::text(p, "_id")?, name, picture: json::text(p, "picture").unwrap_or_default() })
        })
        .filter(|p| !p.name.is_empty())
        .collect();
    all.sort_by_cached_key(|p| p.name.to_lowercase());
    all.truncate(MAX_COLLEAGUES);
    Some(all)
}

/// Without letters the knob's font doesn't have: a name has to stay whole.
fn spelled(name: &str) -> String {
    const OTHERS: &[(&str, char)] = &[
        ("ãāăą", 'a'), ("ÀÁÂÃĀĂĄ", 'A'), ("ćčċ", 'c'), ("ĆČĊÇ", 'C'), ("ďđð", 'd'), ("ĎĐÐ", 'D'), ("ēėęě", 'e'), ("ÈÊËĒĖĘĚ", 'E'), ("ğģ", 'g'), ("ĞĢ", 'G'),
        ("ìīįı", 'i'), ("ÌÍÎÏĪĮİ", 'I'), ("ķ", 'k'), ("Ķ", 'K'), ("łľļ", 'l'), ("ŁĽĻ", 'L'), ("ńňņ", 'n'), ("ŃŇŅÑ", 'N'), ("òõōő", 'o'), ("ÒÓÔÕŌŐ", 'O'),
        ("řŕ", 'r'), ("ŘŔ", 'R'), ("śšşș", 's'), ("ŚŠŞȘ", 'S'), ("ťţț", 't'), ("ŤŢȚ", 'T'), ("ùūůűų", 'u'), ("ÙÚÛŪŮŰŲ", 'U'), ("ÿ", 'y'), ("ÝŸ", 'Y'),
        ("źžż", 'z'), ("ŹŽŻ", 'Z'),
    ];
    let other = |c| OTHERS.iter().find(|(all, _)| all.contains(c)).map_or(c, |(_, plain)| *plain);
    name.trim().chars().map(|c| if TEXT_18.has(c) { c } else { other(c) }).collect()
}

/// What counts of some pots someone made at once, or of a cup.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Entry {
    id: u64,
    who: u32,
    /// Since 1970, where the office is.
    day: u32,
    pots: u8,
    cups: u8,
}

fn short(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Everything of this year in one office.
struct Book {
    zone: Zone,
    /// When the year began, as Sanity has it.
    since: String,
    all: Vec<Entry>,
    /// When the last of them changed.
    latest: String,
}

/// Some of them.
struct Page {
    entries: Vec<Entry>,
    /// The id of the last one.
    last: String,
    latest: String,
    /// How many there are in all.
    of: usize,
}

impl Page {
    fn read(answer: &str, zone: &Zone) -> Option<Page> {
        let of = json::number(answer, "of")? as usize;
        let mut page = Page { entries: Vec::new(), last: String::new(), latest: String::new(), of };
        for e in json::items(json::inside(answer, "logs")?) {
            let text = |name| json::text(e, name).unwrap_or_default();
            page.last = text("_id");
            page.latest = page.latest.max(text("_updatedAt"));
            let many = json::number(e, "quantity").unwrap_or(1.0).clamp(0.0, 99.0) as u8;
            let of = |kind| if text("kind") == kind { many } else { 0 };
            let at = moment(&text("occurredAt")).unwrap_or(0);
            page.entries.push(Entry { id: short(&page.last), who: number(&text("personId")), day: day(at, zone), pots: of("brew"), cups: of("cup") });
        }
        Some(page)
    }
}

impl Book {
    fn put(&mut self, entry: Entry) {
        match self.all.iter_mut().find(|e| e.id == entry.id) {
            Some(old) => *old = entry,
            None => self.all.push(entry),
        }
    }
}

fn day(utc: i64, zone: &Zone) -> u32 {
    (utc + zone.ahead(utc) as i64).div_euclid(DAY) as u32
}

fn weekend(day: u32) -> bool {
    Date::of(day as i64).weekday >= 5
}

/// Of one person.
fn tally<'a>(entries: impl Iterator<Item = &'a Entry>, today: u32) -> Tally {
    const DAYS: usize = 384;
    let mut made = [false; DAYS];
    let mut t = Tally::default();
    for e in entries {
        t.pots += e.pots as u16;
        t.cups += e.cups as u16;
        t.balance -= e.cups as i16;
        if e.pots > 0 {
            t.balance += Tally::worth(e.pots);
            if let Some(day) = made.get_mut(today.wrapping_sub(e.day) as usize) {
                *day = true;
            }
        }
    }
    // Nobody is there on weekends, and today isn't over.
    for (ago, made) in made.iter().enumerate() {
        if *made {
            t.streak += 1;
        } else if ago > 0 && !weekend(today - ago as u32) {
            break;
        }
    }
    t.at_risk = t.streak > 0 && !made[0] && !weekend(today);
    t
}

/// `2026-12-30T18:04:59Z`
fn iso(utc: i64) -> String {
    let (date, second) = (Date::of(utc.div_euclid(DAY)), utc.rem_euclid(DAY));
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", date.year, date.month, date.day, second / 3600, second / 60 % 60, second % 60)
}

/// When the year of `utc` began there.
fn new_year(utc: i64, zone: &Zone) -> i64 {
    let first = days(Date::of(day(utc, zone) as i64).year, 1, 1) * DAY;
    first - zone.ahead(first) as i64
}

/// Something someone logged that isn't in Sanity yet.
#[derive(Clone)]
struct Log {
    id: String,
    who: String,
    name: String,
    pots: u8,
    office: usize,
    /// In seconds since 1970, if the knob knew.
    at: Option<i64>,
    since: Instant,
    /// It didn't get there, the last time.
    tried: bool,
}

impl Log {
    fn read([id, who, name, pots, office, at]: [String; 6]) -> Option<Log> {
        let office = office.parse().ok().filter(|i| *i < OFFICES.len())?;
        Some(Log { id, who, name, pots: pots.parse().ok()?, office, at: at.parse().ok(), since: Instant::now(), tried: true })
    }

    fn write(&self) -> [String; 6] {
        let at = self.at.map_or(String::new(), |at| at.to_string());
        [self.id.clone(), self.who.clone(), self.name.clone(), self.pots.to_string(), self.office.to_string(), at]
    }

    fn at(&self, now: i64) -> i64 {
        self.at.unwrap_or(now - self.since.elapsed().as_secs() as i64)
    }

    /// How long until it's sent.
    fn left(&self) -> Duration {
        if self.tried { Duration::MIN } else { TAKE_BACK.checked_sub(self.since.elapsed()).unwrap_or(Duration::MIN) }
    }

    fn entry(&self, now: i64, zone: &Zone) -> Entry {
        Entry { id: short(&self.id), who: number(&self.who), day: day(self.at(now), zone), pots: self.pots, cups: (self.pots == 0) as u8 }
    }

    /// Sent twice, it's still there once.
    fn mutation(&self, now: i64) -> String {
        let (kind, many) = if self.pots > 0 { ("brew", self.pots) } else { ("cup", 1) };
        let [id, who, name, office] = [&self.id, &self.who, &self.name, OFFICES[self.office].name].map(json::quoted);
        format!(
            "{{\"mutations\":[{{\"createIfNotExists\":{{\"_type\":\"coffeeEvent\",\"_id\":{id},\"kind\":\"{kind}\",\"quantity\":{many},\
             \"occurredAt\":\"{}\",\"personId\":{who},\"personName\":{name},\"office\":{office}}}}}]}}",
            iso(self.at(now))
        )
    }
}

enum Trouble {
    /// It won't work the next time either.
    Wrong,
    Later,
}

struct Desk {
    refused: bool,
    office: Option<usize>,
    people: Option<Vec<Person>>,
    book: Option<Book>,
    waiting: Vec<Log>,
    /// Who someone looks at.
    at: usize,
}

struct Machine<'a, N, M> {
    net: &'a N,
    memory: M,
    token: String,
    desk: RefCell<Desk>,
    /// Someone looks, or said something.
    wake: Signal<NoopRawMutex, ()>,
}

/// Looks things up whenever someone looks at the knob, and not otherwise.
pub async fn run(net: &impl Net, memory: impl Memory, random: impl Fn() -> u32) -> ! {
    let office = memory.get(Key::Office).and_then(|name| OFFICES.iter().position(|o| o.name == name));
    let waiting = unpack(&memory.get(Key::Coffee).unwrap_or_default()).into_iter().filter_map(Log::read).collect();
    let token = memory.get(Key::Sanity).unwrap_or_default();
    let desk = RefCell::new(Desk { refused: false, office, people: None, book: None, waiting, at: 0 });
    let machine = Machine { net, memory, token, desk, wake: Signal::new() };
    machine.tell().await;
    if machine.token.is_empty() {
        core::future::pending::<()>().await;
    }
    for () in paint_cups() {
        yield_now().await;
    }
    join(machine.listen(random), machine.work()).await.0
}

impl<N: Net, M: Memory> Machine<'_, N, M> {
    async fn tell(&self) {
        let now = self.how_it_is();
        tell(News::Colleagues(now)).await;
    }

    /// With what's still waiting, so nobody has to.
    fn how_it_is(&self) -> Office {
        let desk = self.desk.borrow();
        let waiting = |now, book: &Book| -> Vec<Entry> {
            let here = desk.waiting.iter().filter(|log| Some(log.office) == desk.office);
            here.map(|log| log.entry(now, &book.zone)).filter(|e| e.day <= day(now, &book.zone)).collect()
        };
        let counted = desk.book.as_ref().zip(utc()).map(|(book, now)| (&book.all, waiting(now, book), day(now, &book.zone)));
        let drinker = |p: &Person| {
            let id = p.number();
            let tally = counted.as_ref().map(|(all, waiting, today)| tally(all.iter().chain(waiting).filter(|e| e.who == id), *today));
            Drinker { id, name: p.name.clone(), tally }
        };
        Office {
            which: desk.office.map(|i| i as u8),
            token: if self.token.is_empty() { Token::Missing } else if desk.refused { Token::Refused } else { Token::Fine },
            waiting: desk.waiting.iter().filter(|log| log.tried).count() as u8,
            people: desk.people.as_ref().map(|all| all.iter().map(drinker).collect()),
        }
    }

    async fn listen(&self, random: impl Fn() -> u32) -> ! {
        loop {
            let what = brewed().await;
            self.hear(what, &random);
            self.wake.signal(());
            if !matches!(what, Coffee::Look(_)) {
                self.tell().await;
            }
        }
    }

    fn hear(&self, what: Coffee, random: &impl Fn() -> u32) {
        let desk = &mut *self.desk.borrow_mut();
        match what {
            Coffee::Look(at) => desk.at = at as usize,
            Coffee::Office(i) => {
                let Some(office) = OFFICES.get(i as usize).filter(|_| desk.office != Some(i as usize)) else { return };
                self.memory.set(Key::Office, office.name);
                (desk.office, desk.people, desk.book, desk.at) = (Some(i as usize), None, None, 0);
            }
            Coffee::Log { who, pots } => {
                let person = desk.people.iter().flatten().find(|p| p.number() == who);
                let Some((person, office)) = person.zip(desk.office) else { return };
                let id = format!("coffee-{:08x}{:08x}{:08x}{:08x}", random(), random(), random(), random());
                let log = Log { id, who: person.id.clone(), name: person.name.clone(), pots, office, at: utc(), since: Instant::now(), tried: false };
                if desk.waiting.len() == MOST_WAITING {
                    desk.waiting.remove(0);
                }
                desk.waiting.push(log);
            }
            Coffee::Undo => _ = desk.waiting.pop_if(|log| log.left() > Duration::MIN),
        }
    }

    async fn work(&self) -> ! {
        let (mut shelf, mut shown) = (Shelf::of_faces(), Vec::new());
        // Which office it was of, and when.
        let (mut met, mut counted) = (None, None);
        loop {
            while self.net.address().is_none() || utc().is_none() {
                Timer::after(Duration::from_secs(1)).await;
            }
            let office = self.desk.borrow().office;
            let old = |last: Option<(usize, Instant)>, long| last.is_none_or(|(of, at)| Some(of) != office || at.elapsed() > long);
            let all = async {
                self.send().await?;
                let Some(office) = office else { return Ok(false) };
                if old(met, PEOPLE_FRESH) {
                    self.meet(office).await?;
                    met = Some((office, Instant::now()));
                    shown.clear();
                }
                if old(counted, FRESH) {
                    self.count(office).await?;
                    counted = Some((office, Instant::now()));
                }
                Ok::<_, Trouble>(self.show(&mut shelf, &mut shown).await)
            };
            match all.await {
                Ok(true) => {}
                Ok(false) => {
                    let due = self.desk.borrow().waiting.iter().map(Log::left).min();
                    select(self.wake.wait(), Timer::after(due.unwrap_or(PEOPLE_FRESH * 24))).await;
                }
                // What they say meanwhile is on the screen, only not yet there.
                Err(_) => {
                    self.tell().await;
                    Timer::after(TRY_AGAIN).await;
                }
            }
        }
    }

    async fn ask(&self, url: &str, body: &str) -> Result<String, Trouble> {
        let bearer = format!("Bearer {}", self.token);
        let ask = Ask {
            method: "POST",
            headers: &[("Authorization", &bearer), ("Content-Type", "application/json")],
            body: body.as_bytes(),
            limit: 256 * 1024,
            wait: Duration::from_secs(15),
            ..Ask::get(url)
        };
        let answer = self.net.fetch(&ask).await.map_err(|_| Trouble::Later)?;
        self.desk.borrow_mut().refused = matches!(answer.status, 401 | 403);
        match answer.status {
            200..300 => return String::from_utf8(answer.body).map_err(|_| Trouble::Later),
            status => log::warn!("Sanity: {status}"),
        }
        Err(if matches!(answer.status, 400 | 413 | 422) { Trouble::Wrong } else { Trouble::Later })
    }

    async fn query(&self, url: &str, query: &str, parameters: &[(&str, &str)]) -> Result<String, Trouble> {
        let parameters: Vec<_> = parameters.iter().map(|(name, value)| format!("\"{name}\":{}", json::quoted(value))).collect();
        self.ask(url, &format!("{{\"query\":{},\"params\":{{{}}}}}", json::quoted(query), parameters.join(","))).await
    }

    /// What can't be taken back anymore, the oldest first.
    async fn send(&self) -> Result<(), Trouble> {
        loop {
            let Some((log, now)) = self.desk.borrow().waiting.first().filter(|log| log.left() == Duration::MIN).cloned().zip(utc()) else { return Ok(()) };
            let sent = self.ask(WRITES, &log.mutation(now)).await;
            {
                let desk = &mut *self.desk.borrow_mut();
                match &sent {
                    Err(Trouble::Later) => desk.waiting.iter_mut().for_each(|l| l.tried |= l.id == log.id),
                    // Nothing else would get there if it stayed.
                    _ => desk.waiting.retain(|l| l.id != log.id),
                }
                if let Some(book) = desk.book.as_mut().filter(|_| sent.is_ok() && desk.office == Some(log.office)) {
                    book.put(log.entry(now, &book.zone.clone()));
                }
                self.memory.set(Key::Coffee, &pack(desk.waiting.iter().filter(|l| l.tried).map(Log::write)));
            }
            self.tell().await;
            if let Err(Trouble::Later) = sent {
                return Err(Trouble::Later);
            }
        }
    }

    async fn meet(&self, office: usize) -> Result<(), Trouble> {
        const ALL: &str = "*[_type==\"person\"&&active==true&&location match $office]{_id,name,\"picture\":photo.asset->url}";
        let answer = self.query(PEOPLE, ALL, &[("office", OFFICES[office].name)]).await?;
        let all = people(&answer).ok_or(Trouble::Later)?;
        self.desk.borrow_mut().people = Some(all);
        self.tell().await;
        Ok(())
    }

    async fn page(&self, office: usize, since: &str, zone: &Zone, by: &str, from: &str) -> Result<Page, Trouble> {
        // From before there were more offices, it says none.
        const OF: &str = "_type==\"coffeeEvent\"&&occurredAt>=$since&&coalesce(office,\"Oslo\")==$office";
        let query = format!(
            "{{\"of\":count(*[{OF}]),\"logs\":*[{OF}&&{by}$from]|order({})[0...{PAGE}]{{_id,personId,kind,quantity,occurredAt,_updatedAt}}}}",
            by.trim_end_matches(['>', '='])
        );
        let answer = self.query(LOGS, &query, &[("since", since), ("office", OFFICES[office].name), ("from", from)]).await?;
        Page::read(&answer, zone).ok_or(Trouble::Later)
    }

    async fn count(&self, office: usize) -> Result<(), Trouble> {
        let (now, zone) = utc().zip(zone::find(OFFICES[office].zone)).ok_or(Trouble::Later)?;
        let since = iso(new_year(now, &zone));
        let latest = self.desk.borrow().book.as_ref().filter(|book| book.since == since).map(|book| book.latest.clone());
        if let Some(latest) = latest {
            let new = self.page(office, &since, &zone, "_updatedAt>=", &latest).await?;
            if let Some(book) = &mut self.desk.borrow_mut().book {
                book.latest = book.latest.as_str().max(&new.latest).into();
                new.entries.iter().for_each(|e| book.put(*e));
                if book.all.len() != new.of {
                    log::info!("coffee: {} logs, and not {}", new.of, book.all.len());
                }
            }
            if self.desk.borrow().book.as_ref().is_some_and(|book| book.all.len() == new.of) {
                self.tell().await;
                return Ok(());
            }
        }
        let mut book = Book { zone, since, all: Vec::new(), latest: String::new() };
        let mut from = String::new();
        loop {
            let page = self.page(office, &book.since, &zone, "_id>", &from).await?;
            let more = page.entries.len() == PAGE;
            (from, book.latest) = (page.last, book.latest.max(page.latest));
            book.all.extend(page.entries);
            if !more {
                break;
            }
        }
        // They may have said meanwhile that it's another one.
        if self.desk.borrow().office == Some(office) {
            self.desk.borrow_mut().book = Some(book);
            self.tell().await;
        }
        Ok(())
    }

    /// Some of the faces that aren't on the screen yet, the nearest to who
    /// someone looks at first. Says whether there were any.
    async fn show(&self, shelf: &mut Shelf, shown: &mut Vec<u32>) -> bool {
        let (all, at) = (self.desk.borrow().people.clone().unwrap_or_default(), self.desk.borrow().at);
        let far = |i: usize| i.abs_diff(at).min(all.len() - i.abs_diff(at).min(all.len()));
        let mut left: Vec<_> = all.iter().enumerate().filter(|(_, p)| !p.picture.is_empty() && !shown.contains(&p.number())).collect();
        left.sort_by_key(|(i, _)| far(*i));
        left.truncate(FACES_AT_ONCE);
        let load = async |i: usize| {
            let (_, person) = left.get(i).filter(|(_, p)| shelf.find(&p.picture).is_none())?;
            let url = format!("{}?w={TILE}&h={TILE}&fit=crop&fm=jpg", person.picture);
            self.net.fetch(&Ask { limit: 128 * 1024, ..Ask::get(&url) }).await.ok().filter(|a| a.ok())
        };
        let pictures = at_once::<FACES_AT_ONCE, _>(load).await;
        let wanted: Vec<_> = all.iter().map(|p| p.picture.as_str()).collect();
        for ((_, person), jpeg) in left.iter().zip(pictures) {
            if let Some(jpeg) = jpeg {
                patience().await;
                shelf.put(&person.picture, &jpeg.body, &wanted);
            }
            shown.push(person.number());
            if let Some(face) = shelf.face(&person.picture) {
                tell(Event::Portrait(person.number(), face)).await;
            }
        }
        !left.is_empty()
    }
}
