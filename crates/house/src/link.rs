//! Between the interface and the network, which never wait for each other.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use shell::gfx::{Code, Image};
use shell::knob::Host;
use shell::{
    Access, Action, Departure, Event, Haptic, Listed, MAX_EPISODES, MAX_LEAVING, MAX_LISTS, MAX_NETWORKS, MAX_NEXT, MAX_PEOPLE,
    MAX_ROOMS, MAX_SHOWS, MAX_SONGS, MAX_STOPS, Network, Order, Own, Playlist, Preferences, Seek, Shell, Source, State,
};

use crate::departures::Leaves;
use crate::spotify::{Episode, Show};

/// An `Event` that owns what it says.
#[derive(Clone)]
pub enum News {
    /// It has no texts.
    Plain(Event<'static>),
    Rooms(Vec<String>, u8),
    Track { source: Source, title: String, by: String, art: Option<Image>, state: State },
    Wifi { name: String, bars: u8 },
    Networks(Vec<Around>),
    Welcome { code: &'static Code, name: String, key: String },
    Playlists { people: Vec<String>, lists: Vec<Album> },
    Songs { first: usize, of: usize, songs: Vec<Line> },
    Stops(Vec<String>),
    Leaving(u8, Option<Vec<Leaves>>),
    Shows(Vec<Show>),
    Episodes(u32, Option<Vec<Episode>>),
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

static NEWS: Channel<CriticalSectionRawMutex, News, 16> = Channel::new();
static ORDERS: Mutex<CriticalSectionRawMutex, RefCell<VecDeque<Order>>> = Mutex::new(RefCell::new(VecDeque::new()));
static ORDERED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SEEKS: Channel<CriticalSectionRawMutex, Seek, 4> = Channel::new();
static ASKED: Signal<CriticalSectionRawMutex, u8> = Signal::new();
static WONDERED: Signal<CriticalSectionRawMutex, u32> = Signal::new();
static PREFERRED: Signal<CriticalSectionRawMutex, Preferences> = Signal::new();

/// Tells the interface. Waits only while it's far behind.
pub async fn tell(news: impl Into<News>) {
    NEWS.send(news.into()).await
}

fn order(order: Order) {
    ORDERS.lock(|all| {
        let mut all = all.borrow_mut();
        match (order, all.back_mut()) {
            // Only where a turn ends matters, not every step on the way.
            (Order::Volume(_), Some(last @ Order::Volume(_))) => *last = order,
            _ => all.push_back(order),
        }
    });
    ORDERED.signal(());
}

/// What the interface wants of the speakers next.
pub async fn ordered() -> Order {
    loop {
        if let Some(order) = ORDERS.lock(|all| all.borrow_mut().pop_front()) {
            return order;
        }
        ORDERED.wait().await;
    }
}

/// Whether someone has asked for something else meanwhile. The interface shows
/// that already, and hears how things are once it's done.
pub fn outdated(news: &News) -> bool {
    ORDERS.lock(|all| {
        let all = all.borrow();
        match news {
            News::Track { .. } | News::Plain(Event::State(_) | Event::Volume(_)) => !all.is_empty(),
            News::Rooms(..) => all.iter().any(|o| matches!(o, Order::Group(_))),
            _ => false,
        }
    })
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

/// How they like it now.
pub async fn preferred() -> Preferences {
    PREFERRED.wait().await
}

#[derive(Default)]
pub struct Front {
    pub haptic: Option<Haptic>,
    /// Someone is only trying the screens: nothing they do reaches the speakers
    /// or is remembered.
    pub hands_off: bool,
}

impl Front {
    pub const fn new() -> Front {
        Front { haptic: None, hands_off: false }
    }
}

impl Host for Front {
    fn tick(&mut self, shell: &mut Shell, _: u32) -> bool {
        let mut any = false;
        while let Ok(news) = NEWS.try_receive() {
            any = true;
            deliver(shell, news);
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
                Action::Prefer(preferences) if !self.hands_off => PREFERRED.signal(preferences),
                Action::Speakers(_) | Action::Prefer(_) => {}
                // Nobody here can do these yet.
                Action::Assistant(_) | Action::Update => {}
            }
        }
        any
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
        News::Leaving(stop, None) => shell.event(Event::Leaving(*stop, None)),
        News::Leaving(stop, Some(all)) => {
            let none = Departure { line: "", to: "", color: 0, ink: 0, at: [None; MAX_NEXT] };
            let (some, n) =
                borrow::<_, _, MAX_LEAVING>(all, none, |l| Departure { line: &l.line, to: &l.to, color: l.color, ink: l.ink, at: l.at });
            shell.event(Event::Leaving(*stop, Some(&some[..n])))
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
