//! Where phones, the speakers and whoever keeps the playlists meet: what each
//! of them wants, and what the others have to know. There's one per knob.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::Ipv4Addr;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant};
use shell::Account;

use super::List;
use super::podcasts::{Episode, Show};
use super::api::{Failed, authorize, shared};
use crate::form::field;
use crate::pages::{Reply, Request, html, page};
use crate::sonos::Playable;

/// The page a code on the knob leads to.
pub const PAGE: &str = "/spotify";
/// Where the button on the page on the web leads.
const BACK: &str = "/callback";
/// Where someone who just signed in sees how it went.
const GUEST: &str = "/signed-in";

/// Where Spotify sends people. The app has to list the same.
pub const RETURN: &str = "https://rostimelk.github.io/knob-os/callback/";

/// What Spotify gives someone to ask with works for an hour.
const WORKS: Duration = Duration::from_secs(3600);

/// The app a household has at Spotify, which everyone signs in with.
#[derive(Clone, PartialEq)]
pub(super) enum App {
    None,
    /// Spotify hasn't heard of the one that was typed.
    Wrong,
    /// Typed, and not checked yet.
    Asking(String),
    Known(String),
}

/// How it goes for whoever came last.
pub(super) enum Guest {
    None,
    /// With what Spotify gave them for us.
    Here(String),
    Busy,
    In(String),
    Out(Failed),
}

/// What there is to do.
pub(super) enum Task {
    /// See whether Spotify knows this app.
    Check(String),
    /// Let someone in.
    Welcome(String),
    /// This was started here.
    Started(List),
    /// Someone pasted a link to it.
    Add(String),
}

/// What came of a link someone pasted.
enum Link {
    None,
    Wrong,
    Here(String),
    Busy,
    In(String),
}

pub(super) struct State {
    pub app: App,
    /// Only who has this can use what Spotify gives the phone.
    pub secret: String,
    pub guest: Guest,
    /// Someone has, with this app. So it's the right one.
    pub signed_in: bool,
    /// To ask with, and until when.
    works: Option<(String, Instant)>,
    pub lists: Vec<List>,
    /// What they were until just now. Someone may still be looking at these.
    before: Vec<List>,
    started: Option<List>,
    /// What the assistant found last, and how many songs come before what it was
    /// looking for.
    pub found: Option<(List, usize)>,
    link: Link,
    pub shows: Vec<Show>,
    /// Of the show someone looked at last, and what that's called.
    pub episodes: (String, Vec<Episode>),
}

pub struct Desk {
    state: Mutex<CriticalSectionRawMutex, RefCell<State>>,
    bell: Signal<CriticalSectionRawMutex, ()>,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk::new()
    }
}

impl Desk {
    pub const fn new() -> Desk {
        let state = State {
            app: App::None,
            secret: String::new(),
            guest: Guest::None,
            signed_in: false,
            works: None,
            lists: Vec::new(),
            before: Vec::new(),
            started: None,
            found: None,
            link: Link::None,
            shows: Vec::new(),
            episodes: (String::new(), Vec::new()),
        };
        Desk { state: Mutex::new(RefCell::new(state)), bell: Signal::new() }
    }

    pub(super) fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        self.state.lock(|s| f(&mut s.borrow_mut()))
    }

    pub(super) async fn next(&self) -> Task {
        loop {
            if let Some(task) = self.with(State::next) {
                return task;
            }
            self.bell.wait().await;
        }
    }

    pub(super) fn account(&self) -> Account {
        self.with(|s| match s.guest {
            Guest::Here(_) | Guest::Busy => Account::Busy,
            Guest::Out(Failed::Uninvited) => Account::Uninvited,
            Guest::Out(_) => Account::Failed,
            Guest::None | Guest::In(_) if s.signed_in => Account::Someone,
            Guest::None | Guest::In(_) => Account::Nobody,
        })
    }

    /// By the name it has, if Spotify knows it.
    pub(super) fn added(&self, title: Option<String>) {
        self.with(|s| s.link = title.map_or(Link::Wrong, Link::In));
    }

    pub(super) fn offer(&self, lists: Vec<List>) {
        self.with(|s| s.before = core::mem::replace(&mut s.lists, lists));
    }

    /// Someone has signed out. What they left to ask with goes too, and with the
    /// last one everything they had.
    pub(super) fn left(&self, nobody: bool) {
        self.with(|s| {
            s.works = None;
            if nobody {
                (s.lists, s.before, s.shows, s.episodes, s.found) = Default::default();
            }
        });
    }

    pub(super) fn lend(&self, works: String) {
        self.with(|s| s.works = Some((works, Instant::now() + WORKS)));
    }

    /// What to ask Spotify with, if anyone is signed in.
    pub(super) fn works(&self) -> Option<String> {
        self.with(|s| s.works.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(works, _)| works.clone()))
    }

    /// The playlist or episode with that number, for the speakers to play.
    pub fn start(&self, id: u32) -> Option<Playable> {
        let episode = self.with(|s| {
            let older = s.episodes.1.iter().map(|e| (&s.episodes.0, e));
            let (show, e) = s.shows.iter().map(|s| (&s.title, &s.latest)).chain(older).find(|(_, e)| e.id() == id)?;
            Some(e.playable(show))
        });
        if episode.is_some() {
            return episode;
        }
        let (list, first) = self.with(|s| {
            let found = s.found.take().filter(|(list, _)| list.id() == id);
            let started = found.or_else(|| Some((s.lists.iter().chain(&s.before).find(|l| l.id() == id)?.clone(), 0)));
            s.started = started.as_ref().map(|(list, _)| list.clone());
            started
        })?;
        self.bell.signal(());
        Some(list.playable(first))
    }

    /// Answers a phone at this address of ours.
    pub fn answer(&self, ask: &Request, us: Ipv4Addr) -> Reply {
        match (ask.method, ask.path) {
            ("GET", PAGE) => self.with(|s| match &s.app {
                App::None => form("hidden"),
                App::Wrong => form(""),
                App::Asking(_) => wait("Checking with Spotify", "This takes a moment."),
                App::Known(app) => said(
                    "spotify",
                    "Sign in to Spotify",
                    "Your knob gets to see your playlists, your podcasts and what you played lately. It can\u{2019}t change anything.",
                    &format!("<a class=\"main\" href=\"{}\">Continue to Spotify</a>", authorize(app, &s.secret, us).replace('&', "&amp;")),
                ),
            }),
            // Once it works, no page someone happens to open can break it.
            ("POST", PAGE) if !self.with(|s| s.signed_in) => {
                // 32 letters and digits, and nothing that could go anywhere else.
                let id = field(ask.body, "id").map(|id| String::from(id.trim()));
                let id = id.filter(|id| (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()));
                self.with(|s| s.app = id.map_or(App::Wrong, App::Asking));
                self.bell.signal(());
                Reply::See(PAGE.into())
            }
            ("GET", BACK) => match field(ask.query, "code").filter(|c| !c.is_empty()) {
                Some(code) => {
                    self.with(|s| (s.guest, s.link) = (Guest::Here(code), Link::None));
                    self.bell.signal(());
                    Reply::See(GUEST.into())
                }
                None => Reply::Bad(again("Scan the code on the knob once more.")),
            },
            ("GET", GUEST) => self.with(|s| match &s.guest {
                Guest::None => Reply::See(PAGE.into()),
                Guest::Here(_) | Guest::Busy => wait("Signing you in", "Your playlists are on their way to the knob."),
                Guest::In(_) if matches!(s.link, Link::Here(_) | Link::Busy) => wait("Adding it", "This takes a moment."),
                Guest::In(name) => {
                    let title = match &s.link {
                        Link::In(title) => format!("{} is on the knob", html(title)),
                        _ => format!("Hi, {}", html(name)),
                    };
                    let hidden = if matches!(s.link, Link::Wrong) { "" } else { "hidden" };
                    said(
                        "done",
                        &title,
                        "What you play shows up on the knob, the latest first. Someone else at home can sign in too: turn past the last playlist.",
                        &LINK_FORM.replace("{hidden}", hidden),
                    )
                }
                Guest::Out(Failed::Uninvited) => said(
                    "sorry",
                    "You\u{2019}re not invited yet",
                    "Whoever set up the knob has to add you under User Management in Spotify\u{2019}s dashboard, with the email you use for Spotify.",
                    AGAIN,
                ),
                Guest::Out(_) => Reply::Page(again("Spotify didn\u{2019}t let the knob in.")),
            }),
            ("POST", GUEST) if self.with(|s| matches!(s.guest, Guest::In(_))) => {
                let uri = field(ask.body, "link").and_then(|l| shared(&l));
                self.with(|s| s.link = uri.map_or(Link::Wrong, Link::Here));
                self.bell.signal(());
                Reply::See(GUEST.into())
            }
            _ => Reply::Unknown,
        }
    }
}

impl State {
    fn next(&mut self) -> Option<Task> {
        if let App::Asking(id) = &self.app {
            return Some(Task::Check(id.clone()));
        }
        if let Guest::Here(code) = &mut self.guest {
            let code = core::mem::take(code);
            self.guest = Guest::Busy;
            return Some(Task::Welcome(code));
        }
        if let Link::Here(uri) = &mut self.link {
            let uri = core::mem::take(uri);
            self.link = Link::Busy;
            return Some(Task::Add(uri));
        }
        self.started.take().map(Task::Started)
    }
}

const APP_PAGE: &str = include_str!("../../pages/app.html");
const LINK_FORM: &str = include_str!("../../pages/link.html");
const AGAIN: &str = "<a class=\"main\" href=\"/spotify\">Try again</a>";

fn form(hidden: &str) -> Reply {
    Reply::Page(page(&APP_PAGE.replace("{return}", RETURN).replace("{hidden}", hidden)))
}

/// `shows` is what's on the knob on top, from `pages/page.css`.
fn laid_out(shows: &str, title: &str, about: &str, more: &str) -> Cow<'static, str> {
    page(&format!(
        "<title>{title}</title><div class=\"stage\"><div class=\"knob {shows}\"></div></div>\
         <main><h1>{title}</h1><p>{about}</p>{more}</main>"
    ))
}

fn said(shows: &str, title: &str, about: &str, more: &str) -> Reply {
    Reply::Page(laid_out(shows, title, about, more))
}

/// Comes back by itself once there's more to say.
fn wait(title: &str, about: &str) -> Reply {
    said("spotify busy", title, about, "<script>setInterval(async()=>{try{if(!(await(await fetch(location.href)).text()).includes(document.title))location.reload()}catch{}},800)</script>")
}

fn again(about: &str) -> Cow<'static, str> {
    laid_out("sorry", "That didn\u{2019}t work", about, AGAIN)
}
