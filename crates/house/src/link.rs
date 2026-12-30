//! Between the interface and the network, which never wait for each other.

use alloc::string::String;
use alloc::vec::Vec;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use shell::gfx::Image;
use shell::services::{Account, Clock, Cover, Listed, MAX_LISTS, MAX_SONGS, Power, Preferences, Source, State, Weather};
use shell::{Access, Action, Event, Haptic, MAX_NETWORKS, Network, Own, Progress, Shell};
use shell::gfx::Code;

#[derive(Clone)]
/// An `Event` that owns what it says.
pub enum News {
    Rooms(Vec<String>, u8),
    Volume(u8),
    State(State),
    Track { source: Source, title: String, by: String, art: Option<Image>, length: u32, state: State },
    Around([Option<Image>; 2]),
    Level(u8),
    Heard(String),
    Reply(String),
    Failed(String),
    SetTimer(u32),
    Unheard,
    Wifi { name: String, bars: u8 },
    Power(Power),
    Preferences(Preferences),
    UpdateReady(String),
    Updating(u8),
    Networks(Vec<Around>),
    Welcome { code: &'static Code, name: String, key: String },
    Setup(Progress),
    Time(Clock),
    Weather(Option<Weather>),
    SignIn(&'static Code),
    Account(Account),
    /// Who's signed in, and of each a title and a line about it.
    Playlists { who: String, lists: Vec<(u32, String, String)> },
    Cover(u8, Image),
    Refused,
    Queue { at: usize, of: usize },
    /// Of each its title and who it's by.
    Songs { first: usize, of: usize, songs: Vec<(String, String)> },
    SongCover(usize, Cover),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Around {
    pub name: String,
    pub bars: u8,
    pub access: Access,
}

/// About networks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wanted {
    Look,
    Leave,
    /// By its place in `News::Networks`.
    Join(usize),
}

static NEWS: Channel<CriticalSectionRawMutex, News, 16> = Channel::new();
static WANTED: Channel<CriticalSectionRawMutex, Wanted, 4> = Channel::new();
static ASKED: Channel<CriticalSectionRawMutex, Action, 16> = Channel::new();
static PREFERRED: Signal<CriticalSectionRawMutex, Preferences> = Signal::new();

/// Tells the interface. Waits only while it's far behind.
pub async fn tell(news: News) {
    NEWS.send(news).await
}

/// What the interface wants of the speakers next.
pub async fn asked() -> Action {
    let first = ASKED.receive().await;
    // Only where a turn ends matters, not every step on the way.
    let mut last = first;
    while let (Action::Volume(_), Ok(Action::Volume(_))) = (last, ASKED.try_peek()) {
        last = ASKED.receive().await;
    }
    last
}

/// What the interface wants of the network next.
pub async fn wanted() -> Wanted {
    WANTED.receive().await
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
            match action {
                Action::Haptic(h) => self.haptic = Some(h),
                Action::Look(true) => _ = WANTED.try_send(Wanted::Look),
                Action::Look(false) => _ = WANTED.try_send(Wanted::Leave),
                Action::Join(i) => _ = WANTED.try_send(Wanted::Join(i as usize)),
                _ if self.hands_off => {}
                Action::Prefer(preferences) => PREFERRED.signal(preferences),
                // The network isn't keeping up, and there's nothing better to
                // do with it than drop it.
                other => _ = ASKED.try_send(other),
            }
        }
        any
    }
}

fn listed<const N: usize>(all: &[(String, String)]) -> ([Listed<'_>; N], usize) {
    let mut some = [Listed { title: "", about: "" }; N];
    for (to, (title, about)) in some.iter_mut().zip(all) {
        *to = Listed { title, about };
    }
    (some, all.len().min(N))
}

fn deliver(shell: &mut Shell, news: News) {
    shell.event(match &news {
        News::Rooms(names, group) => {
            let mut all = [""; shell::services::MAX_ROOMS];
            let n = names.len().min(all.len());
            all.iter_mut().zip(names).for_each(|(to, name)| *to = name);
            return shell.event(Event::Rooms(&all[..n], *group));
        }
        News::Volume(v) => Event::Volume(*v),
        News::State(s) => Event::State(*s),
        News::Track { source, title, by, art, length, state } => {
            Event::Track { source: *source, title, by, art: *art, length: *length, state: *state }
        }
        News::Around(covers) => Event::Around(*covers),
        News::Level(v) => Event::Level(*v),
        News::Heard(text) => Event::Heard(text),
        News::Reply(text) => Event::Reply(text),
        News::Failed(text) => Event::Failed(text),
        News::SetTimer(seconds) => Event::SetTimer(*seconds),
        News::Unheard => Event::Unheard,
        News::Wifi { name, bars } => Event::Wifi { name, bars: *bars },
        News::Power(power) => Event::Power(*power),
        News::Preferences(preferences) => Event::Preferences(*preferences),
        News::UpdateReady(version) => Event::UpdateReady(version),
        News::Updating(percent) => Event::Updating(*percent),
        News::Welcome { code, name, key } => Event::Welcome(Own { code, name, key }),
        News::Networks(all) => {
            let mut some = [Network { name: "", bars: 0, access: Access::Locked }; MAX_NETWORKS];
            let n = all.len().min(some.len());
            for (to, a) in some.iter_mut().zip(all) {
                *to = Network { name: &a.name, bars: a.bars, access: a.access };
            }
            return shell.event(Event::Networks(&some[..n]));
        }
        News::Playlists { who, lists } => {
            let mut some = [(0, Listed { title: "", about: "" }); MAX_LISTS];
            for (to, (id, title, about)) in some.iter_mut().zip(lists) {
                *to = (*id, Listed { title, about });
            }
            return shell.event(Event::Playlists { who, lists: &some[..lists.len().min(MAX_LISTS)] });
        }
        News::SongCover(i, cover) => Event::SongCover(*i, *cover),
        News::Queue { at, of } => Event::Queue { at: *at, of: *of },
        News::Songs { first, of, songs } => {
            let (some, n) = listed::<MAX_SONGS>(songs);
            return shell.event(Event::Songs { first: *first, of: *of, songs: &some[..n] });
        }
        News::SignIn(code) => Event::SignIn(code),
        News::Account(a) => Event::Account(*a),
        News::Cover(i, art) => Event::Cover(*i, *art),
        News::Refused => Event::Refused,
        News::Setup(p) => Event::Setup(*p),
        News::Time(clock) => Event::Time(*clock),
        News::Weather(w) => Event::Weather(*w),
    });
}
