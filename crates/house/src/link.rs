//! Between the interface and the network, which never wait for each other.

use alloc::string::String;
use alloc::vec::Vec;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use shell::gfx::{Code, Image};
use shell::{
    Access, Action, Event, Haptic, Listed, MAX_LISTS, MAX_NETWORKS, MAX_ROOMS, MAX_SONGS, Network, Order, Own, Preferences, Seek, Shell,
    Source, State,
};

/// An `Event` that owns what it says.
#[derive(Clone)]
pub enum News {
    /// It has no texts.
    Plain(Event<'static>),
    Rooms(Vec<String>, u8),
    Track { source: Source, title: String, by: String, art: Option<Image>, length: u32, state: State },
    Wifi { name: String, bars: u8 },
    Networks(Vec<Around>),
    Welcome { code: &'static Code, name: String, key: String },
    Playlists { who: String, lists: Vec<(u32, Line)> },
    Songs { first: usize, of: usize, songs: Vec<Line> },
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

/// `shell::Network`
#[derive(Clone, PartialEq, Debug)]
pub struct Around {
    pub name: String,
    pub bars: u8,
    pub access: Access,
}

static NEWS: Channel<CriticalSectionRawMutex, News, 16> = Channel::new();
static ORDERS: Channel<CriticalSectionRawMutex, Order, 16> = Channel::new();
static SEEKS: Channel<CriticalSectionRawMutex, Seek, 4> = Channel::new();
static PREFERRED: Signal<CriticalSectionRawMutex, Preferences> = Signal::new();

/// Tells the interface. Waits only while it's far behind.
pub async fn tell(news: impl Into<News>) {
    NEWS.send(news.into()).await
}

/// What the interface wants of the speakers next.
pub async fn ordered() -> Order {
    // Only where a turn ends matters, not every step on the way.
    let mut last = ORDERS.receive().await;
    while let (Order::Volume(_), Ok(Order::Volume(_))) = (last, ORDERS.try_peek()) {
        last = ORDERS.receive().await;
    }
    last
}

/// What the interface wants of the network next.
pub async fn sought() -> Seek {
    SEEKS.receive().await
}

/// How they like it now.
pub async fn preferred() -> Preferences {
    PREFERRED.wait().await
}

/// The interface's end.
#[derive(Default)]
pub struct Front {
    pub haptic: Option<Haptic>,
    /// Someone is only trying the screens: nothing they do reaches the house.
    pub hands_off: bool,
}

impl Front {
    pub const fn new() -> Front {
        Front { haptic: None, hands_off: false }
    }

    /// Call before every `Shell::tick`. Says whether there was news.
    pub fn tick(&mut self, shell: &mut Shell) -> bool {
        let mut any = false;
        while let Ok(news) = NEWS.try_receive() {
            any = true;
            deliver(shell, news);
        }
        while let Some(action) = shell.services.take_action() {
            // The network isn't keeping up if there's no room for more, and
            // there's nothing better to do with it than drop it.
            match action {
                Action::Haptic(h) => self.haptic = Some(h),
                Action::Network(seek) => _ = SEEKS.try_send(seek),
                Action::Speakers(order) if !self.hands_off => _ = ORDERS.try_send(order),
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

fn deliver(shell: &mut Shell, news: News) {
    match &news {
        News::Plain(event) => shell.event(*event),
        News::Track { source, title, by, art, length, state } => {
            shell.event(Event::Track { source: *source, title, by, art: *art, length: *length, state: *state })
        }
        News::Wifi { name, bars } => shell.event(Event::Wifi { name, bars: *bars }),
        News::Welcome { code, name, key } => shell.event(Event::Welcome(Own { code, name, key })),
        News::Rooms(names, group) => {
            let (some, n) = borrow::<_, _, MAX_ROOMS>(names, "", |name| name.as_str());
            shell.event(Event::Rooms(&some[..n], *group))
        }
        News::Networks(all) => {
            let none = Network { name: "", bars: 0, access: Access::Locked };
            let (some, n) = borrow::<_, _, MAX_NETWORKS>(all, none, |a| Network { name: &a.name, bars: a.bars, access: a.access });
            shell.event(Event::Networks(&some[..n]))
        }
        News::Playlists { who, lists } => {
            let (some, n) = borrow::<_, _, MAX_LISTS>(lists, (0, NOTHING), |(id, line)| (*id, listed(line)));
            shell.event(Event::Playlists { who, lists: &some[..n] })
        }
        News::Songs { first, of, songs } => {
            let (some, n) = borrow::<_, _, MAX_SONGS>(songs, NOTHING, listed);
            shell.event(Event::Songs { first: *first, of: *of, songs: &some[..n] })
        }
    }
}
