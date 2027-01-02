//! Lamps behind an IKEA TRÅDFRI gateway, beside whatever else controls them.
//!
//! The gateway wants to know the code that's printed on it once. A phone types
//! that at `/lights`, where a code on the knob leads it. For that the gateway
//! makes a key, which is what's remembered. After that the same page says which
//! room each lamp is in.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use shell::{Dim, MAX_LAMPS, Module};

use crate::form::field;
use crate::link::{Bulbs, News, Wish, WISHES, tell};
use crate::memory::{pack, unpack};
use crate::net::{Net, Trouble, Whereabouts, Wire};
use crate::pages::{Reply, Request, icon, part};
use crate::{Key, Memory, json};
use coap::{Client, Method};

pub mod coap;
pub mod dtls;
pub mod find;

pub const PAGE: &str = "/lights";
const PORT: u16 = 5684;
const DEVICES: &str = "15001";
const GROUPS: &str = "15004";
/// What it goes by until it has a key of its own.
const NEW: &str = "Client_identity";

/// After something was switched, lamps take a moment to say so.
const SETTLED: Duration = Duration::from_secs(3);
/// The gateway forgets about a connection nobody uses. It wouldn't say so.
const IDLE: Duration = Duration::from_secs(60);
/// It also forgets keys nobody uses, after six weeks.
const DAILY: Duration = Duration::from_secs(24 * 3600);

/// One of the gateway's.
#[derive(Clone, PartialEq, Debug)]
pub struct Bulb {
    pub id: u32,
    pub name: String,
    pub on: bool,
    /// 1 to 254, unless it's a plug: that's on or off.
    pub level: Option<u8>,
    pub color: u32,
    pub there: bool,
}

const WARM: u32 = 0xf1e0b5;

/// Nothing if it's something that doesn't shine, like a remote.
pub fn bulb(answer: &str) -> Option<Bulb> {
    let own = |name| json::own(answer, name);
    let whole = |json: &str, name| json::number(json, name).map(|n| n as u32);
    let (light, plug) = (own("3311"), own("3312"));
    let about = light.or(plug)?;
    let color = json::text(about, "5706").and_then(|c| u32::from_str_radix(&c, 16).ok()).filter(|c| *c > 0);
    let mixed = || {
        let hue = whole(about, "5707")? as f32 / 65280.0;
        let gray = 1.0 - whole(about, "5708")? as f32 / 65280.0;
        let part = |turn: f32| {
            let away = ((hue + turn) % 1.0 * 6.0 - 3.0).abs() - 1.0;
            (255.0 * (gray + (1.0 - gray) * away.clamp(0.0, 1.0))) as u32
        };
        Some(part(0.0) << 16 | part(2.0 / 3.0) << 8 | part(1.0 / 3.0))
    };
    Some(Bulb {
        id: own("9003")?.trim().parse().ok()?,
        name: own("9001").and_then(json::plain).unwrap_or_default(),
        on: whole(about, "5850") == Some(1),
        level: light.map(|l| whole(l, "5851").unwrap_or(254).clamp(1, 254) as u8),
        color: color.or_else(mixed).unwrap_or(WARM),
        there: own("9019").is_none_or(|v| !v.starts_with('0')),
    })
}

/// Those that go together, by their places among the bulbs.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub name: String,
    pub of: Vec<usize>,
    pub all: bool,
    /// It's in the room that comes before it.
    pub inside: bool,
}

/// What a lamp's name starts with often says where it is.
const ROOMS: [&str; 32] = [
    "living room", "dining room", "guest room", "laundry room", "kitchen", "bedroom", "bathroom", "hallway", "hall", "office", "entrance",
    "garage", "garden", "balcony", "terrace", "basement", "attic", "nursery", "kjøkken", "stue", "spisestue", "soverom", "barnerom", "gjesterom",
    "bad", "gang", "kontor", "entré", "garasje", "hage", "balkong", "kjeller",
];

/// The room in front of a name, and the rest of it.
fn room_in(name: &str) -> Option<(&str, &str)> {
    let name = name.trim();
    let at = ROOMS.iter().find_map(|room| {
        let end = name.char_indices().map(|(i, _)| i).chain([name.len()]).nth(room.chars().count())?;
        (name[..end].to_lowercase() == **room && (end == name.len() || name[end..].starts_with(' '))).then_some(end)
    })?;
    Some((&name[..at], name[at..].trim()))
}

/// Of the gateway's own groups, those that aren't just everything.
pub fn group(answer: &str) -> Option<(String, Vec<u32>)> {
    let own = |name| json::own(answer, name);
    if own("9108").is_some_and(|kind| kind.trim() == "2") {
        return None;
    }
    let ids = json::own(json::own(own("9018")?, "15002")?, "9003")?;
    Some((own("9001").and_then(json::plain)?, json::items(ids).filter_map(|id| id.trim().parse().ok()).collect()))
}

/// The room of each bulb: what someone chose, what its name says, or the group
/// that it's in.
pub fn rooms(bulbs: &[Bulb], chosen: &[(u32, String)], groups: &[(String, Vec<u32>)]) -> Vec<String> {
    let of = |b: &Bulb| {
        let said = chosen.iter().find(|c| c.0 == b.id).map(|c| c.1.clone());
        let named = || room_in(&b.name).map(|(room, _)| capital(room));
        let grouped = || groups.iter().find(|g| g.1.contains(&b.id)).map(|g| g.0.trim().to_string());
        said.or_else(named).or_else(grouped).filter(|r| !r.is_empty()).unwrap_or_else(|| ELSEWHERE.into())
    };
    bulbs.iter().map(of).collect()
}

const ELSEWHERE: &str = "Elsewhere";

fn capital(text: &str) -> String {
    let mut all = text.chars();
    all.next().map_or(String::new(), |c| c.to_uppercase().chain(all).collect())
}

/// Each room and then what's in it, and everything together at the end.
pub fn places(bulbs: &[Bulb], rooms: &[String]) -> Vec<Place> {
    let mut names: Vec<&String> = rooms.iter().collect();
    names.sort_by_key(|r| (*r == ELSEWHERE, r.to_lowercase()));
    names.dedup();
    let mut all = Vec::new();
    for name in &names {
        let of: Vec<_> = (0..bulbs.len()).filter(|i| rooms[*i] == **name).collect();
        let inside = numbered(bulbs, &of, name);
        if names.len() == 1 {
            all = inside;
            break;
        }
        all.push(Place { name: name.to_string(), of, all: false, inside: false });
        if inside.len() > 1 {
            all.extend(inside.into_iter().map(|p| Place { inside: true, ..p }));
        }
    }
    all.truncate(MAX_LAMPS - 1);
    if all.len() > 1 {
        all.push(Place { name: "All lights".into(), of: (0..bulbs.len()).collect(), all: true, inside: false });
    }
    all
}

/// People number what's in one place: `Ceiling`, `Ceiling 2`, `Ceiling 3`.
/// Those are one here.
fn numbered(bulbs: &[Bulb], of: &[usize], room: &str) -> Vec<Place> {
    // In the kitchen, `Kitchen shelf` is the shelf.
    let own = |b: &Bulb| match room_in(&b.name) {
        Some((there, rest)) if !rest.is_empty() && there.to_lowercase() == room.to_lowercase() => capital(rest),
        _ => b.name.trim().into(),
    };
    let base = |b: &Bulb| {
        let name = own(b);
        let short = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        String::from(if short.is_empty() { &name } else { short })
    };
    let mut all = Vec::<Place>::new();
    for (i, b) in of.iter().map(|i| (*i, &bulbs[*i])) {
        let name = base(b);
        let same = |p: &&mut Place| p.name.to_lowercase() == name.to_lowercase() && bulbs[p.of[0]].level.is_some() == b.level.is_some();
        match all.iter_mut().find(same) {
            Some(place) => place.of.push(i),
            None => all.push(Place { name, of: Vec::from([i]), all: false, inside: false }),
        }
    }
    // The number of the only one there is means something.
    for place in all.iter_mut().filter(|p| p.of.len() == 1) {
        place.name = own(&bulbs[place.of[0]]);
    }
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

/// `shell::Lamp`
#[derive(Clone, PartialEq, Debug)]
pub struct Lamp {
    pub name: String,
    pub on: bool,
    pub level: Option<u8>,
    pub color: u32,
    pub there: bool,
    pub all: bool,
    pub inside: bool,
}

/// How a place is doing, from the bulbs in it that answer.
pub fn lamp(place: &Place, bulbs: &[Bulb]) -> Lamp {
    let of = || place.of.iter().filter_map(|i| bulbs.get(*i));
    let there = of().any(|b| b.there);
    let some = || of().filter(|b| b.there || !there);
    let on = some().any(|b| b.on);
    // Those that are off don't count while others are on.
    let lit = || some().filter(|b| b.on || !on);
    let average = |levels: &mut dyn Iterator<Item = u8>| {
        let (sum, count) = levels.fold((0, 0), |(sum, n), level| (sum + level as u32, n + 1));
        (count > 0).then(|| (((sum / count.max(1)) * 100 + 127) / 254).max(1) as u8)
    };
    Lamp {
        name: place.name.clone(),
        on,
        // With only a plug on, the lamps can still be dimmed.
        level: average(&mut lit().filter_map(|b| b.level)).or_else(|| average(&mut some().filter_map(|b| b.level))),
        color: lit().next().map_or(WARM, |b| b.color),
        there,
        all: place.all,
        inside: place.inside,
    }
}

/// Which of a place's bulbs that's for. Dimming leaves off what is, and on brings
/// back those that were, if they went off together.
pub fn meant(place: &Place, bulbs: &[Bulb], rested: &[u32], dim: Dim) -> Vec<usize> {
    let those = |f: &dyn Fn(&Bulb) -> bool| place.of.iter().copied().filter(|i| f(&bulbs[*i])).collect::<Vec<_>>();
    let some = match dim {
        Dim::To(0) => Vec::new(),
        Dim::To(_) => those(&|b| b.on),
        Dim::On => those(&|b| rested.contains(&b.id)),
    };
    if some.is_empty() { place.of.clone() } else { some }
}

/// What to say to a bulb, and how it'll be then.
pub fn dimmed(bulb: &Bulb, dim: Dim) -> (Bulb, String) {
    let kind = if bulb.level.is_some() { 3311 } else { 3312 };
    let (on, level) = match dim {
        Dim::On => (true, None),
        Dim::To(0) => (false, None),
        Dim::To(percent) => (true, bulb.level.map(|_| (percent as u32 * 254 / 100).clamp(1, 254) as u8)),
    };
    let how = level.map(|l| format!(",\"5851\":{l}")).unwrap_or_default();
    let body = format!("{{\"{kind}\":[{{\"5850\":{}{how}}}]}}", on as u8);
    (Bulb { on, level: level.or(bulb.level), ..bulb.clone() }, body)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Asks,
    Tries,
    Wrong,
    Nobody,
    Knows,
}

/// What someone does on the page.
enum Typed {
    Code(String),
    /// The room of each lamp.
    Rooms(Vec<(u32, String)>),
    /// Has it show which one it is.
    Blink(u32),
}

/// Where the phone's page and the gateway meet.
pub struct Door {
    how: Mutex<CriticalSectionRawMutex, Cell<How>>,
    typed: Signal<CriticalSectionRawMutex, Typed>,
    /// Every lamp and its room, for the page.
    lamps: Mutex<CriticalSectionRawMutex, RefCell<String>>,
}

impl Default for Door {
    fn default() -> Door {
        Door::new()
    }
}

impl Door {
    pub const fn new() -> Door {
        Door { how: Mutex::new(Cell::new(How::Asks)), typed: Signal::new(), lamps: Mutex::new(RefCell::new(String::new())) }
    }

    fn set(&self, how: How) {
        self.how.lock(|h| h.set(how));
    }

    /// How many there are, or nothing before anyone typed the code.
    pub fn about(&self) -> String {
        let count = self.lamps.lock(|l| json::items(&format!("[{}]", l.borrow())).count());
        match count {
            _ if self.how.lock(|h| h.get()) != How::Knows => String::new(),
            0 => "Connected".into(),
            1 => "1 lamp".into(),
            many => format!("{many} lamps"),
        }
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match (ask.method, ask.path) {
            ("GET", PAGE) => {
                let how = self.how.lock(|h| h.get());
                let hidden = |yes| if yes { "" } else { "hidden" };
                let wrong = match how {
                    How::Wrong => "The code didn’t work. Check it again, including capital letters.",
                    How::Nobody => "Couldn’t find the gateway. Check that it’s on the same network as the knob.",
                    _ => "",
                };
                Reply::Page(part(
                    &include_str!("../../pages/lights.html")
                        .replace("{icon}", icon(Module::Lights))
                        .replace("{tries}", if how == How::Tries { "<meta http-equiv=\"refresh\" content=\"1\">" } else { "" })
                        .replace("{busy}", hidden(how == How::Tries))
                        .replace("{done}", hidden(how == How::Knows))
                        .replace("{asks}", hidden(!matches!(how, How::Tries | How::Knows)))
                        .replace("{hidden}", hidden(!wrong.is_empty()))
                        .replace("{wrong}", wrong)
                        .replace("{lamps}", &self.lamps.lock(|l| format!("[{}]", l.borrow()))),
                ))
            }
            ("POST", PAGE) if ask.query == "rooms" => {
                // A longer name wouldn't fit on the knob.
                let rooms = ask.body.split('&').filter_map(|pair| {
                    let id = pair.split('=').next()?;
                    let room = field(pair, id)?.trim().chars().filter(|c| !c.is_control()).take(24).collect::<String>();
                    Some((id.parse().ok()?, room)).filter(|r| !r.1.is_empty())
                });
                self.typed.signal(Typed::Rooms(rooms.collect()));
                Reply::Json("{}".into())
            }
            ("POST", PAGE) if ask.query == "blink" => match ask.body.parse() {
                Ok(id) => {
                    self.typed.signal(Typed::Blink(id));
                    Reply::Json("{}".into())
                }
                Err(_) => Reply::Bad("Couldn’t find that lamp.".into()),
            },
            ("POST", PAGE) => {
                let code = field(ask.body, "code").map(|c| c.trim().to_string());
                if let Some(code) = code.filter(|c| (8..=32).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric())) {
                    self.set(How::Tries);
                    self.typed.signal(Typed::Code(code));
                } else {
                    self.set(How::Wrong);
                }
                Reply::See(PAGE.into())
            }
            _ => Reply::Unknown,
        }
    }
}

/// Where the gateway is, and what it knows the knob by.
#[derive(Clone)]
struct Pass {
    at: Ipv4Addr,
    who: String,
    key: String,
}

struct Lights<'a, N, W, M, R> {
    net: &'a N,
    wire: &'a W,
    memory: M,
    random: R,
    pass: Option<Pass>,
    line: Option<Client<&'a W>>,
    used: Instant,
    bulbs: Vec<Bulb>,
    places: Vec<Place>,
    door: &'a Door,
    chosen: Vec<(u32, String)>,
    groups: Vec<(String, Vec<u32>)>,
    /// What went off with a whole place.
    rested: Vec<u32>,
}

impl<'a, N: Net, W: Wire, M: Memory, R: Fn() -> u32> Lights<'a, N, W, M, R> {
    async fn call(&self, at: Ipv4Addr, who: &str, key: &str) -> Result<Client<&'a W>, Trouble> {
        self.wire.aim(SocketAddrV4::new(at, PORT))?;
        let session = dtls::connect(self.wire, who, key.as_bytes(), &self.random).await?;
        Ok(Client::new(session, (self.random)() as u16))
    }

    fn keep(&mut self, pass: Pass) {
        self.memory.set(Key::Ikea, &pack([[pass.at.to_string(), pass.who.clone(), pass.key.clone()]]));
        self.pass = Some(pass);
    }

    /// Trades the code on the gateway for a key.
    async fn meet(&mut self, code: &str) -> How {
        let Some(at) = find::gateway(self.net).await else { return How::Nobody };
        self.line = None;
        let mut line = match self.call(at, NEW, code).await {
            Ok(line) => line,
            Err(Trouble::Unreachable) => return How::Nobody,
            Err(_) => return How::Wrong,
        };
        // It gives every name a key only once.
        let who = format!("knob-{:08x}", (self.random)());
        let made = line.ask(Method::Post, "15011/9063", &format!("{{\"9090\":\"{who}\"}}")).await;
        let Some(key) = made.ok().and_then(|answer| json::text(&answer, "9091")) else { return How::Wrong };
        self.keep(Pass { at, who, key });
        How::Knows
    }

    /// Says something to the gateway, once more over a new connection if the one
    /// there was turns out to be gone, and then wherever the gateway is now.
    async fn ask(&mut self, method: Method, path: &str, body: &str) -> Result<String, Trouble> {
        if self.used.elapsed() > IDLE {
            self.line = None;
        }
        self.used = Instant::now();
        if let Some(line) = &mut self.line {
            match line.ask(method, path, body).await {
                Err(Trouble::Slow | Trouble::Unreachable) => self.line = None,
                answer => return answer,
            }
        }
        let Some(mut pass) = self.pass.clone() else { return Err(Trouble::Refused) };
        let mut line = self.call(pass.at, &pass.who, &pass.key).await;
        if matches!(line, Err(Trouble::Slow | Trouble::Unreachable))
            && let Some(at) = find::gateway(self.net).await.filter(|at| *at != pass.at)
        {
            pass.at = at;
            line = self.call(at, &pass.who, &pass.key).await;
            if line.is_ok() {
                self.keep(pass);
            }
        }
        self.line.insert(line?).ask(method, path, body).await
    }

    /// Asks every lamp how it is. Gives up as soon as someone wants to switch
    /// one: that can't wait, and changes the answer.
    async fn look(&mut self) -> Result<bool, Trouble> {
        let ids = self.ask(Method::Get, DEVICES, "").await?;
        let ids: Vec<u32> = json::items(&ids).filter_map(|id| id.trim().parse().ok()).collect();
        let mut bulbs = Vec::new();
        for id in ids {
            if !WISHES.is_empty() {
                return Ok(false);
            }
            match self.ask(Method::Get, &format!("{DEVICES}/{id}"), "").await {
                Ok(answer) => bulbs.extend(bulb(&answer)),
                // It was removed just now, or is one it can't tell about.
                Err(Trouble::Refused) if self.line.is_some() => {}
                Err(trouble) => return Err(trouble),
            }
        }
        // Groups only change when someone rearranges their lamps.
        if !bulbs.iter().map(|b| b.id).eq(self.bulbs.iter().map(|b| b.id)) {
            self.groups = self.grouped().await.unwrap_or_default();
        }
        self.rested.retain(|id| bulbs.iter().any(|b| b.id == *id && !b.on));
        self.bulbs = bulbs;
        self.arrange();
        Ok(true)
    }

    async fn grouped(&mut self) -> Result<Vec<(String, Vec<u32>)>, Trouble> {
        let ids = self.ask(Method::Get, GROUPS, "").await?;
        let mut groups = Vec::new();
        for id in json::items(&ids) {
            groups.extend(group(&self.ask(Method::Get, &format!("{GROUPS}/{}", id.trim()), "").await?));
        }
        Ok(groups)
    }

    fn arrange(&mut self) {
        let rooms = rooms(&self.bulbs, &self.chosen, &self.groups);
        self.places = places(&self.bulbs, &rooms);
        let each = self.bulbs.iter().zip(&rooms).map(|(b, room)| format!("[{},{},{}]", b.id, json::quoted(b.name.trim()), json::quoted(room)));
        let all = each.collect::<Vec<_>>().join(",");
        self.door.lamps.lock(|l| *l.borrow_mut() = all);
    }

    async fn settle(&mut self, chosen: Vec<(u32, String)>) {
        self.memory.set(Key::Rooms, &pack(chosen.iter().map(|(id, room)| [id.to_string(), room.clone()])));
        self.chosen = chosen;
        self.arrange();
        self.show().await;
    }

    /// Off and on, twice, and then as it was.
    async fn blink(&mut self, id: u32) {
        let Some(bulb) = self.bulbs.iter().find(|b| b.id == id).cloned() else { return };
        for on in [!bulb.on, bulb.on, !bulb.on, bulb.on] {
            let (_, body) = dimmed(&bulb, if on { Dim::On } else { Dim::To(0) });
            if self.ask(Method::Put, &format!("{DEVICES}/{id}"), &body).await.is_err() {
                return;
            }
            Timer::after(Duration::from_millis(700)).await;
        }
    }

    async fn show(&self) {
        let all = self.places.iter().map(|p| lamp(p, &self.bulbs)).collect();
        tell(News::Lamps(Bulbs::All(all))).await;
    }

    async fn look_and_show(&mut self) {
        if self.pass.is_none() {
            let there = find::gateway(self.net).await.is_some();
            return tell(News::Lamps(if there { Bulbs::Locked } else { Bulbs::Nobody })).await;
        }
        let mut looked = self.look().await;
        if looked == Err(Trouble::Refused) {
            self.line = None;
            looked = self.look().await;
        }
        match looked {
            Ok(true) => self.show().await,
            Ok(false) => {}
            // It has no such key, or not anymore.
            Err(Trouble::Refused) => {
                self.pass = None;
                tell(News::Lamps(Bulbs::Locked)).await;
            }
            Err(_) => tell(News::Lamps(Bulbs::Lost)).await,
        }
    }

    async fn switch(&mut self, which: u8, dim: Dim) {
        let Some(place) = self.places.get(which as usize).cloned() else { return };
        let of = meant(&place, &self.bulbs, &self.rested, dim);
        if dim == Dim::To(0) {
            let on = of.iter().map(|i| &self.bulbs[*i]).filter(|b| b.on).map(|b| b.id).collect::<Vec<_>>();
            self.rested.retain(|id| !of.iter().any(|i| self.bulbs[*i].id == *id));
            self.rested.extend(on);
        }
        for i in of {
            // A newer wish for the same ones covers this one.
            if WISHES.any(|w| matches!(w, Wish::Lamp(again, Dim::To(_)) if *again == which)) {
                return;
            }
            let (after, body) = dimmed(&self.bulbs[i], dim);
            match self.ask(Method::Put, &format!("{DEVICES}/{}", after.id), &body).await {
                Ok(_) => self.bulbs[i] = after,
                Err(Trouble::Refused) if self.line.is_some() => {}
                Err(_) => return tell(News::Lamps(Bulbs::Lost)).await,
            }
        }
        if WISHES.is_empty() {
            self.show().await;
        }
    }
}

pub async fn run(net: &impl Net, wire: &impl Wire, memory: impl Memory, door: &Door, random: impl Fn() -> u32) -> ! {
    let pass = unpack(&memory.get(Key::Ikea).unwrap_or_default()).into_iter().next();
    let pass = pass.and_then(|[at, who, key]| Some(Pass { at: at.parse().ok()?, who, key }));
    let chosen = unpack(&memory.get(Key::Rooms).unwrap_or_default());
    let chosen = chosen.into_iter().filter_map(|[id, room]| Some((id.parse().ok()?, room))).collect();
    let mut lights = Lights {
        net,
        wire,
        memory,
        random,
        pass,
        line: None,
        used: Instant::now(),
        bulbs: Vec::new(),
        places: Vec::new(),
        door,
        chosen,
        groups: Vec::new(),
        rested: Vec::new(),
    };
    let mut at = Whereabouts::default();
    // When to look again, whether or not anyone asks.
    let mut next = None;
    loop {
        if at.changed(net).is_some() {
            next = lights.pass.is_some().then(Instant::now);
        }
        match (lights.pass.is_some(), door.how.lock(|h| h.get())) {
            (true, _) => door.set(How::Knows),
            (false, How::Knows) => door.set(How::Asks),
            _ => {}
        }
        let soon = Instant::now() + Duration::from_secs(5);
        match select3(WISHES.next(), door.typed.wait(), Timer::at(next.map_or(soon, |at: Instant| at.min(soon)))).await {
            Either3::First(Wish::Look) => {
                lights.look_and_show().await;
                next = Some(Instant::now() + DAILY);
            }
            Either3::First(Wish::Lamp(which, dim)) => {
                lights.switch(which, dim).await;
                next = Some(Instant::now() + SETTLED);
            }
            Either3::Second(Typed::Rooms(chosen)) => lights.settle(chosen).await,
            Either3::Second(Typed::Blink(id)) => lights.blink(id).await,
            Either3::Second(Typed::Code(code)) => {
                let how = lights.meet(&code).await;
                door.set(how);
                if how == How::Knows {
                    next = Some(Instant::now());
                }
            }
            Either3::Third(()) => {
                if next.is_some_and(|at| at <= Instant::now()) {
                    lights.look_and_show().await;
                    next = Some(Instant::now() + DAILY);
                }
            }
        }
    }
}
