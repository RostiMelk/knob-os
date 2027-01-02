//! Between the interface and the network, which never wait for each other.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use shell::gfx::{Code, Image};
use shell::knob::Host;
use shell::services::{MAX_NOTES, Talk};
use shell::{
    Access, Action, Ask, Coffee, Colleague, Departure, Dim, Event, Haptic, Lamps, Listed, Module, MAX_COLLEAGUES, MAX_EPISODES, MAX_LAMPS, MAX_LEAVING, MAX_LISTS, MAX_NETWORKS, MAX_NEXT, MAX_PEOPLE,
    MAX_ROOMS, MAX_SHOWS, MAX_SONGS, MAX_STOPS, MAX_UNFINISHED, Network, Order, Own, Playlist, Power, Preferences, Seek, Shell, Source, State, Unfinished, Watch, Weather,
};

use crate::assistant::{Brief, Errand, Outcome, brief, carry_out};
use crate::coffee::Office;
use crate::departures::Leaves;
use crate::lights::Lamp;
use crate::sonos::Part;
use crate::spotify::{Episode, Show};

/// `shell::Lamps`
#[derive(Clone, PartialEq, Debug)]
pub enum Bulbs {
    Nobody,
    Locked,
    Lost,
    All(Vec<Lamp>),
}

/// What someone wants of the lamps.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    Look,
    Lamp(u8, Dim),
}

/// An `Event` that owns what it says.
#[derive(Clone)]
pub enum News {
    /// It has no texts.
    Plain(Event<'static>),
    Rooms(Vec<String>, u8),
    Track { source: Source, title: String, by: String, art: Option<Image>, state: State },
    Wifi { name: String, bars: u8 },
    Place(String),
    Networks(Vec<Around>),
    Welcome { code: &'static Code, name: String, key: String },
    Playlists { people: Vec<String>, lists: Vec<Album> },
    Songs { first: usize, of: usize, songs: Vec<Line> },
    Stops(Vec<String>),
    Leaving(u8, Option<Vec<Leaves>>),
    Shows(Vec<Show>),
    Episodes(u32, Option<Vec<Episode>>),
    Unfinished(Vec<Part>),
    Lamps(Bulbs),
    Colleagues(Office),
    /// What someone said so far.
    Heard(String),
    /// The assistant's answer, as far as it goes.
    Reply(String),
    /// It has started to say one out loud.
    Say,
    /// Something the assistant wants done.
    Errand(Errand),
    /// Something someone set on their phone.
    Change(Change),
    /// The latest version, and what it brings.
    Latest(Latest),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Latest {
    pub version: String,
    pub notes: Vec<String>,
    /// What the ones before it brought that this knob skipped, the newest first.
    pub skipped: Vec<(String, Vec<String>)>,
}

/// What someone can set on their phone, besides what an app has a page for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    Light(u8),
    Calm(bool),
    Updates(bool),
    Watch(Watch),
    Rest(u16),
    /// The knob's own room.
    Room(u8),
    /// To the latest version.
    Update,
}

/// How things are set, for that page.
#[derive(Clone)]
pub struct Set {
    pub preferences: Preferences,
    pub rooms: Vec<String>,
    pub home: Option<u8>,
    pub wifi: String,
    pub weather: Option<Weather>,
    pub power: Power,
    pub latest: Option<Latest>,
    /// How much of an update is done, while there's one.
    pub progress: Option<u8>,
}

/// `shell::Ask`
pub enum Asked {
    Listen(Brief),
    Answer,
    Forget,
}

/// What someone wants to do about newer versions.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    Look,
    Update,
    /// It may install itself, or not anymore.
    Unattended(bool),
}

impl From<Event<'static>> for News {
    fn from(event: Event<'static>) -> News {
        News::Plain(event)
    }
}

/// `shell::Listed`
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub title: String,
    pub about: String,
}

/// `shell::Playlist`
#[derive(Clone, PartialEq, Debug)]
pub struct Album {
    pub id: u32,
    pub line: Line,
    pub whose: u8,
}

/// `shell::Network`
#[derive(Clone, PartialEq, Debug)]
pub struct Around {
    pub name: String,
    pub bars: u8,
    pub access: Access,
}

static SET: Mutex<CriticalSectionRawMutex, RefCell<Set>> =
    Mutex::new(RefCell::new(Set { preferences: Preferences::DEFAULT, power: Power::Unknown, rooms: Vec::new(), home: None, wifi: String::new(), latest: None, weather: None, progress: None }));
static NEWS: Channel<CriticalSectionRawMutex, News, 16> = Channel::new();
static ORDERS: Queue<Order> = Queue::new();
pub(crate) static WISHES: Queue<Wish> = Queue::new();
static WANTED: Queue<Want> = Queue::new();
static BREWED: Queue<Coffee> = Queue::new();
static SEEKS: Channel<CriticalSectionRawMutex, Seek, 4> = Channel::new();
static ASKED: Signal<CriticalSectionRawMutex, u8> = Signal::new();
static WONDERED: Signal<CriticalSectionRawMutex, u32> = Signal::new();
static SIGNED_OUT: Channel<CriticalSectionRawMutex, u8, MAX_PEOPLE> = Channel::new();
static TALKED: Channel<CriticalSectionRawMutex, Asked, 4> = Channel::new();
static LOUD: Signal<CriticalSectionRawMutex, u8> = Signal::new();
static CAME: Signal<CriticalSectionRawMutex, Outcome> = Signal::new();
static PREFERRED: Signal<CriticalSectionRawMutex, Preferences> = Signal::new();

/// What's to be done, in turn. Whoever does it can see what's still to come.
pub(crate) struct Queue<T> {
    all: Mutex<CriticalSectionRawMutex, RefCell<VecDeque<T>>>,
    more: Signal<CriticalSectionRawMutex, ()>,
}

impl<T: Copy> Queue<T> {
    const fn new() -> Queue<T> {
        Queue { all: Mutex::new(RefCell::new(VecDeque::new())), more: Signal::new() }
    }

    /// Takes the place of the last one if that has no use anymore.
    fn add(&self, it: T, replaces: impl Fn(&T) -> bool) {
        self.all.lock(|all| {
            let mut all = all.borrow_mut();
            match all.back_mut() {
                Some(last) if replaces(last) => *last = it,
                _ => all.push_back(it),
            }
        });
        self.more.signal(());
    }

    pub async fn next(&self) -> T {
        loop {
            if let Some(it) = self.all.lock(|all| all.borrow_mut().pop_front()) {
                return it;
            }
            self.more.wait().await;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.lock(|all| all.borrow().is_empty())
    }

    pub fn any(&self, f: impl FnMut(&T) -> bool) -> bool {
        self.all.lock(|all| all.borrow().iter().any(f))
    }
}

/// Tells the interface. Waits only while it's far behind.
pub async fn tell(news: impl Into<News>) {
    let news = news.into();
    note(&news);
    NEWS.send(news).await
}

/// What pages for phones say, too.
fn note(news: &News) {
    let set = |f: &dyn Fn(&mut Set)| SET.lock(|s| f(&mut s.borrow_mut()));
    match news {
        News::Plain(Event::Preferences(preferences)) => set(&|s| s.preferences = *preferences),
        News::Plain(Event::Home(home)) => set(&|s| s.home = *home),
        News::Plain(Event::Weather(weather)) => set(&|s| s.weather = *weather),
        News::Plain(Event::Power(power)) => set(&|s| s.power = *power),
        News::Plain(Event::Updating(percent)) => set(&|s| s.progress = Some(*percent)),
        News::Plain(Event::NotUpdated(_)) => set(&|s| s.progress = None),
        News::Rooms(names, _) => set(&|s| s.rooms = names.clone()),
        News::Wifi { name, .. } => set(&|s| s.wifi = name.clone()),
        News::Latest(latest) => set(&|s| s.latest = Some(latest.clone())),
        _ => {}
    }
}

pub fn how_it_is_set() -> Set {
    SET.lock(|s| s.borrow().clone())
}

/// Has the interface set something, as if someone had done it there. Says
/// whether it's listening.
pub fn change(change: Change) -> bool {
    mention(News::Change(change))
}

/// Tells the interface, unless it's far behind.
pub fn mention(news: impl Into<News>) -> bool {
    let news = news.into();
    note(&news);
    NEWS.try_send(news).is_ok()
}

/// Waits until it has heard everything.
pub async fn heard() {
    while !NEWS.is_empty() {
        Timer::after(Duration::from_millis(50)).await;
    }
}

fn order(order: Order) {
    // Only where a turn ends matters, not every step on the way.
    ORDERS.add(order, |last| matches!((last, order), (Order::Volume(_), Order::Volume(_))));
}

/// What the interface wants of the speakers next.
pub async fn ordered() -> Order {
    ORDERS.next().await
}

/// Whether someone has asked for something else meanwhile. The interface shows
/// that already, and hears how things are once it's done.
pub fn outdated(news: &News) -> bool {
    match news {
        News::Track { .. } | News::Plain(Event::State(_) | Event::Volume(_)) => !ORDERS.is_empty(),
        News::Rooms(..) => ORDERS.any(|o| matches!(o, Order::Group(_))),
        _ => false,
    }
}

/// What the interface wants of the network next.
pub async fn sought() -> Seek {
    SEEKS.receive().await
}

/// The stop someone looks at.
pub async fn asked() -> u8 {
    ASKED.wait().await
}

/// The podcast someone wants to see all of.
pub async fn wondered() -> u32 {
    WONDERED.wait().await
}

/// Someone wants no more to do with Spotify here, by their place among the
/// people.
pub async fn signed_out() -> u8 {
    SIGNED_OUT.receive().await
}

pub fn sign_out(who: u8) {
    _ = SIGNED_OUT.try_send(who);
}

/// How they like it now.
pub async fn preferred() -> Preferences {
    PREFERRED.wait().await
}

/// Someone reads about the knob, so it should know what there is to install.
pub fn look_for_newer() {
    WANTED.add(Want::Look, |last| *last == Want::Look);
}

/// What someone wants to do about newer versions next.
pub async fn wanted() -> Want {
    WANTED.next().await
}

/// Somebody is there again, and what they want. Reading about it on a phone
/// doesn't count.
pub async fn back() -> Want {
    loop {
        match wanted().await {
            Want::Look | Want::Unattended(true) => {}
            want => return want,
        }
    }
}

/// What someone at the office wants to know or says next.
pub async fn brewed() -> Coffee {
    BREWED.next().await
}

/// What someone wants of the assistant next.
pub async fn asked_aloud() -> Asked {
    TALKED.receive().await
}

/// How loud it is at the microphone. Only the last one of these counts.
pub fn louder(level: u8) {
    LOUD.signal(level);
}

/// Has the interface do something, and gives back what came of it.
pub async fn run_errand(errand: Errand) -> Outcome {
    CAME.reset();
    tell(News::Errand(errand)).await;
    CAME.wait().await
}

#[derive(Default)]
pub struct Front {
    pub haptic: Option<Haptic>,
    /// Someone is only trying the screens: nothing they do reaches the speakers
    /// or is remembered.
    pub hands_off: bool,
    /// How they were last time, for the assistant.
    lamps: Vec<Lamp>,
    /// It's saying something, or has.
    spoke: bool,
}

impl Front {
    pub const fn new() -> Front {
        Front { haptic: None, hands_off: false, lamps: Vec::new(), spoke: false }
    }
}

impl Host for Front {
    fn tick(&mut self, shell: &mut Shell, _: u32) -> bool {
        let mut any = false;
        while let Ok(news) = NEWS.try_receive() {
            any = true;
            self.deliver(shell, news);
        }
        if let Some(level) = LOUD.try_take() {
            any = true;
            shell.event(Event::Level(level));
        }
        while let Some(action) = shell.services.take_action() {
            match action {
                Action::Haptic(h) => self.haptic = Some(h),
                // The network isn't keeping up if there's no room for more, and
                // there's nothing better to do with it than drop it.
                Action::Network(seek) => _ = SEEKS.try_send(seek),
                Action::Leaving(stop) => ASKED.signal(stop),
                Action::Episodes(show) => WONDERED.signal(show),
                Action::Speakers(wish) if !self.hands_off => order(wish),
                Action::Prefer(preferences) if !self.hands_off => {
                    SET.lock(|s| s.borrow_mut().preferences = preferences);
                    PREFERRED.signal(preferences);
                }
                Action::SignOut(who) if !self.hands_off => sign_out(who),
                Action::Lamps => WISHES.add(Wish::Look, |last| *last == Wish::Look),
                Action::Lamp(which, dim) if !self.hands_off => {
                    // Only where a turn ends matters, as with the volume.
                    let turns = |d: &Dim| matches!(d, Dim::To(_));
                    WISHES.add(Wish::Lamp(which, dim), |last| matches!(last, Wish::Lamp(w, d) if *w == which && turns(d) && turns(&dim)));
                }
                Action::Coffee(what) if !self.hands_off || matches!(what, Coffee::Look(_)) => {
                    BREWED.add(what, |last| matches!((last, what), (Coffee::Look(_), Coffee::Look(_))));
                }
                Action::Assistant(ask) if !self.hands_off => {
                    _ = TALKED.try_send(match ask {
                        Ask::Listen => {
                            let brief = brief(shell, &self.lamps);
                            if core::mem::take(&mut self.spoke) {
                                order(Order::Hush);
                            }
                            if brief.aloud {
                                order(Order::Ready);
                            }
                            Asked::Listen(brief)
                        }
                        Ask::Answer => Asked::Answer,
                        Ask::Forget => Asked::Forget,
                    });
                }
                Action::Speakers(_) | Action::Lamp(..) | Action::Coffee(_) | Action::Prefer(_) | Action::Assistant(_) | Action::SignOut(_) => {}
                Action::Newest => look_for_newer(),
                Action::Unattended(may) => WANTED.add(Want::Unattended(may), |last| matches!(last, Want::Unattended(_))),
                Action::Update => WANTED.add(Want::Update, |last| *last == Want::Update),
            }
        }
        any
    }
}

impl Front {
    fn deliver(&mut self, shell: &mut Shell, news: News) {
        match news {
            // They've left it since.
            News::Say if shell.services.assistant.talk == Talk::Idle => {}
            News::Errand(_) if shell.services.assistant.talk == Talk::Idle => CAME.signal(Outcome::Told("Never mind.".into())),
            News::Errand(errand) => CAME.signal(carry_out(shell, &self.lamps, &errand)),
            News::Say => {
                self.spoke = true;
                shell.services.act(Order::Say);
            }
            News::Change(change) => apply(shell, change),
            news => {
                if let News::Lamps(lamps) = &news {
                    self.lamps = if let Bulbs::All(all) = lamps { all.clone() } else { Vec::new() };
                }
                deliver(shell, news);
            }
        }
    }
}

fn apply(shell: &mut Shell, change: Change) {
    let s = &mut shell.services;
    let now = s.preferences;
    let shows = matches!(change, Change::Light(_) | Change::Watch(_));
    match change {
        Change::Light(light) => s.prefer(Preferences { light, ..now }),
        Change::Calm(calm) => s.prefer(Preferences { calm, ..now }),
        Change::Updates(updates) => s.prefer(Preferences { updates, ..now }),
        Change::Watch(watch) => s.prefer(Preferences { watch, ..now }),
        Change::Rest(rest) => s.prefer(Preferences { rest, ..now }),
        Change::Room(room) if (room as usize) < s.playback.room_count => {
            s.playback.home = Some(room);
            s.act(Order::Room(room));
        }
        Change::Update if !s.system.update.is_empty() && s.system.progress.is_none() => {
            (s.system.progress, s.system.setback) = (Some(0), None);
            s.act(Action::Update);
            // Where they can see it happen.
            shell.open(Module::Settings);
        }
        Change::Room(_) | Change::Update => {}
    }
    if shows {
        shell.look();
    }
}

/// As many as the shell takes.
fn borrow<'a, T, U: Copy, const N: usize>(all: &'a [T], empty: U, as_is: impl Fn(&'a T) -> U) -> ([U; N], usize) {
    let mut some = [empty; N];
    some.iter_mut().zip(all).for_each(|(to, one)| *to = as_is(one));
    (some, all.len().min(N))
}

const NOTHING: Listed = Listed { title: "", about: "" };

fn listed(line: &Line) -> Listed<'_> {
    Listed { title: &line.title, about: &line.about }
}

fn episode(e: &Episode) -> shell::Episode<'_> {
    shell::Episode { id: e.id(), title: &e.title, date: e.date, minutes: e.minutes }
}

const NO_EPISODE: shell::Episode = shell::Episode { id: 0, title: "", date: 0, minutes: 0 };

fn deliver(shell: &mut Shell, news: News) {
    match &news {
        News::Plain(event) => shell.event(*event),
        News::Track { source, title, by, art, state } => {
            shell.event(Event::Track { source: *source, title, by, art: *art, state: *state })
        }
        News::Wifi { name, bars } => shell.event(Event::Wifi { name, bars: *bars }),
        News::Place(name) => shell.event(Event::Place(name)),
        News::Latest(Latest { version, notes, skipped }) => {
            let all: Vec<_> = notes.iter().chain(skipped.iter().flat_map(|(_, notes)| notes)).collect();
            let (notes, n) = borrow::<_, _, MAX_NOTES>(&all, "", |note| note.as_str());
            shell.event(Event::Latest { version, notes: &notes[..n] })
        }
        News::Heard(text) => shell.event(Event::Heard(text)),
        News::Reply(text) => shell.event(Event::Reply(text)),
        // `Front` has seen to these.
        News::Say | News::Errand(_) | News::Change(_) => {}
        News::Welcome { code, name, key } => shell.event(Event::Welcome(Own { code, name, key })),
        News::Rooms(names, group) => {
            let (some, n) = borrow::<_, _, MAX_ROOMS>(names, "", |name| name.as_str());
            shell.event(Event::Rooms(&some[..n], *group))
        }
        News::Stops(names) => {
            let (some, n) = borrow::<_, _, MAX_STOPS>(names, "", |name| name.as_str());
            shell.event(Event::Stops(&some[..n]))
        }
        News::Shows(all) => {
            let none = shell::Show { id: 0, title: "", latest: NO_EPISODE };
            let (some, n) = borrow::<_, _, MAX_SHOWS>(all, none, |s| shell::Show { id: s.id(), title: &s.title, latest: episode(&s.latest) });
            shell.event(Event::Shows(&some[..n]))
        }
        News::Episodes(show, None) => shell.event(Event::Episodes(*show, None)),
        News::Episodes(show, Some(all)) => {
            let (some, n) = borrow::<_, _, MAX_EPISODES>(all, NO_EPISODE, episode);
            shell.event(Event::Episodes(*show, Some(&some[..n])))
        }
        News::Unfinished(all) => {
            let none = Unfinished { id: 0, title: "", show: "", left: 0 };
            let (some, n) = borrow::<_, _, MAX_UNFINISHED>(all, none, |p| Unfinished { id: p.id(), title: &p.title, show: &p.show, left: p.left() });
            shell.event(Event::Unfinished(&some[..n]))
        }
        News::Leaving(stop, None) => shell.event(Event::Leaving(*stop, None)),
        News::Leaving(stop, Some(all)) => {
            let none = Departure { line: "", to: "", color: 0, ink: 0, at: [None; MAX_NEXT] };
            let (some, n) =
                borrow::<_, _, MAX_LEAVING>(all, none, |l| Departure { line: &l.line, to: &l.to, color: l.color, ink: l.ink, at: l.at });
            shell.event(Event::Leaving(*stop, Some(&some[..n])))
        }
        News::Lamps(Bulbs::Nobody) => shell.event(Event::Lamps(Lamps::Nobody)),
        News::Lamps(Bulbs::Locked) => shell.event(Event::Lamps(Lamps::Locked)),
        News::Lamps(Bulbs::Lost) => shell.event(Event::Lamps(Lamps::Lost)),
        News::Lamps(Bulbs::All(all)) => {
            let none = shell::Lamp { name: "", on: false, level: None, color: 0, there: false, all: false, inside: false };
            let (some, n) = borrow::<_, _, MAX_LAMPS>(all, none, |l| shell::Lamp {
                name: &l.name,
                on: l.on,
                level: l.level,
                color: l.color,
                there: l.there,
                all: l.all,
                inside: l.inside,
            });
            shell.event(Event::Lamps(Lamps::All(&some[..n])))
        }
        News::Colleagues(Office { which, token, waiting, people }) => {
            let none = Colleague { id: 0, name: "", tally: None };
            let (some, n) = borrow::<_, _, MAX_COLLEAGUES>(people.as_deref().unwrap_or_default(), none, |p| Colleague { id: p.id, name: &p.name, tally: p.tally });
            shell.event(Event::Colleagues(shell::Office { which: *which, token: *token, waiting: *waiting, people: people.is_some().then_some(&some[..n]) }))
        }
        News::Networks(all) => {
            let none = Network { name: "", bars: 0, access: Access::Locked };
            let (some, n) = borrow::<_, _, MAX_NETWORKS>(all, none, |a| Network { name: &a.name, bars: a.bars, access: a.access });
            shell.event(Event::Networks(&some[..n]))
        }
        News::Playlists { people, lists } => {
            let (people, of) = borrow::<_, _, MAX_PEOPLE>(people, "", |name| name.as_str());
            let none = Playlist { id: 0, title: "", about: "", whose: 0 };
            let (some, n) = borrow::<_, _, MAX_LISTS>(lists, none, |a| {
                Playlist { id: a.id, title: &a.line.title, about: &a.line.about, whose: a.whose }
            });
            shell.event(Event::Playlists { people: &people[..of], lists: &some[..n] })
        }
        News::Songs { first, of, songs } => {
            let (some, n) = borrow::<_, _, MAX_SONGS>(songs, NOTHING, listed);
            shell.event(Event::Songs { first: *first, of: *of, songs: &some[..n] })
        }
    }
}
