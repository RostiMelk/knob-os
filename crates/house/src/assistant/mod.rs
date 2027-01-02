//! Someone holds the knob and talks. What they say goes to OpenAI as it's said,
//! and what comes back is either something to do or an answer, which a speaker
//! says. The microphone is only on from when they hold it to when they're done
//! talking.

mod errands;
mod hearing;
mod names;
mod speech;
mod talk;

pub use errands::{Brief, Errand, Outcome, brief, run as carry_out};
pub use hearing::{Ears, Tuning, loudness};
pub use names::pick;
pub use speech::{ANSWER, Speech, answer};

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::future::pending;

use embassy_futures::join::join;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use embedded_io_async::{Read, Write};
use shell::Event;

use crate::boxed::boxed;
use crate::departures::Board;
use crate::link::{Asked, asked_aloud, tell};
use crate::net::{Conversation, Net, Trouble, hurry};
use crate::place::Town;
use crate::socket::Socket;
use crate::spotify::Desk;
use crate::{Key, Memory};
use hearing::Heard;
use talk::{Before, Talk};

const HOST: &str = "api.openai.com";
const PATH: &str = "/v1/realtime?model=gpt-realtime-2.1-mini";
/// Samples per second, both ways. It takes no other.
pub const RATE: usize = 24_000;
/// 16 bits each.
const SECOND: usize = RATE * 2;
/// How often it says something over a connection nobody uses, which has to get
/// an answer by the next time.
const PULSE: Duration = Duration::from_secs(10);
/// OpenAI ends each after an hour.
const FRESH: Duration = Duration::from_secs(55 * 60);
/// From one connection to the next, so that a speaker gets its answer first.
const REST: Duration = Duration::from_secs(2);
/// How long it waits after the first time that didn't work, and at most.
const RETRY: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(10 * 60));

/// Why it has no answer, for them to read.
type Why = &'static str;

/// Who to ask about what isn't on the knob itself.
#[derive(Clone, Copy)]
pub struct Others<'a> {
    pub desk: &'a Desk,
    pub board: &'a Board,
    pub town: &'a Town,
}

/// Someone has asked something, or is about to.
struct Turn {
    brief: Brief,
    heard: Heard,
    /// They let go, or tapped: that was all.
    enough: Signal<NoopRawMutex, ()>,
    /// They've left.
    gone: Signal<NoopRawMutex, ()>,
    done: Signal<NoopRawMutex, Result<(), Why>>,
}

/// Whose turn it is.
#[derive(Default)]
struct Floor {
    turn: RefCell<Option<Rc<Turn>>>,
    bell: Signal<NoopRawMutex, ()>,
}

impl Floor {
    fn take(&self, turn: &Rc<Turn>) {
        *self.turn.borrow_mut() = Some(turn.clone());
        self.bell.signal(());
    }

    fn leave(&self) {
        *self.turn.borrow_mut() = None;
        self.bell.reset();
    }

    fn turn(&self) -> Option<Rc<Turn>> {
        self.turn.borrow().clone()
    }

    /// Until someone takes it, or for so long.
    async fn taken(&self, within: Duration) {
        if self.turn().is_none() {
            select(self.bell.wait(), Timer::after(within)).await;
        }
    }

    fn done(&self, result: Result<(), Why>) {
        if let Some(turn) = self.turn() {
            self.leave();
            turn.done.signal(result);
        }
    }
}

fn key(memory: &impl Memory) -> Option<String> {
    memory.get(Key::Openai).filter(|key| !key.is_empty())
}

/// A connection to OpenAI. It takes seconds to get one, so it's there before
/// anyone asks anything. Nothing anyone says goes over it until then.
struct Line<'a, N, M, R> {
    net: &'a N,
    memory: &'a M,
    others: Others<'a>,
    random: &'a R,
    floor: &'a Floor,
    key: &'a str,
    /// It was there for a while.
    old: bool,
    refused: bool,
}

impl<N: Net, M: Memory, R: Fn() -> u32> Conversation for Line<'_, N, M, R> {
    async fn over<T: Read + Write>(&mut self, io: &mut T) -> Result<(), Trouble> {
        let bearer = format!("Bearer {}", self.key);
        let mut line = match Socket::open(io, HOST, PATH, &[("Authorization", &bearer)], self.random).await? {
            Ok(line) => line,
            Err(status) => {
                log::info!("assistant: OpenAI says {status}");
                self.refused = true;
                self.floor.done(Err(match status {
                    401 | 403 => "OpenAI doesn’t take the key",
                    429 => "OpenAI is out of credit",
                    _ => "OpenAI can’t help right now",
                }));
                return Ok(());
            }
        };
        let since = Instant::now();
        let before = Before::default();
        loop {
            let Some(turn) = self.idle(&mut line, &before, since).await? else { return Ok(()) };
            if key(self.memory).as_deref() != Some(self.key) {
                return Ok(());
            }
            let talk = Talk { net: self.net, others: self.others, before: &before, turn: &turn };
            match select(turn.gone.wait(), talk.over(&mut line, self.old)).await {
                // It may still be busy with that.
                Either::First(()) => return Ok(()),
                Either::Second(result) => self.floor.done(result?),
            }
            before.rest();
        }
    }
}

impl<N, M, R: Fn() -> u32> Line<'_, N, M, R> {
    /// Keeps it alive until someone wants it, or it's time for another one.
    async fn idle<T: Read + Write>(&mut self, line: &mut Socket<'_, T, &R>, before: &Before, since: Instant) -> Result<Option<Rc<Turn>>, Trouble> {
        let (mut asked, mut pulse) = (None, Instant::now() + PULSE);
        loop {
            if let Some(turn) = self.floor.turn() {
                return Ok(Some(turn));
            }
            self.old = true;
            match select3(line.hear(), self.floor.bell.wait(), Timer::at(pulse)).await {
                Either3::First(event) => before.note(&event?),
                Either3::Second(()) => {}
                Either3::Third(()) if since.elapsed() > FRESH => return Ok(None),
                Either3::Third(()) if asked.is_some_and(|at| line.heard_at() < at) => return Err(Trouble::Slow),
                Either3::Third(()) => {
                    asked = Some(Instant::now());
                    pulse = Instant::now() + PULSE;
                    line.ping().await?;
                }
            }
        }
    }
}

/// Keeps a connection ready, and has whoever asks something talk over it.
async fn answers<N: Net, R: Fn() -> u32>(net: &N, memory: &impl Memory, others: Others<'_>, random: &R, floor: &Floor) -> ! {
    let mut retry = RETRY.0;
    loop {
        let Some(key) = key(memory).filter(|_| net.address().is_some()) else {
            floor.done(Err(NO_WAY));
            floor.taken(RETRY.0).await;
            continue;
        };
        let mut line = Line { net, memory, others, random, floor, key: &key, old: false, refused: false };
        let went = net.stay(HOST, &mut line).await;
        let (old, refused) = (line.old, line.refused);
        if let Err(trouble) = went {
            log::info!("assistant: {trouble:?}");
            match floor.turn() {
                // It broke off without anyone noticing. OpenAI hasn't heard any
                // of it, so they won't either.
                Some(turn) if old && !turn.heard.has_arrived() => turn.heard.again(),
                _ => floor.done(Err(NO_WAY)),
            }
        }
        if old || went.is_ok() && !refused {
            retry = RETRY.0;
            floor.taken(REST).await;
        } else {
            floor.taken(retry).await;
            retry = (retry * 2).min(RETRY.1);
        }
    }
}

const NO_WAY: Why = "Can’t reach OpenAI";

/// What becomes of it when they do something meanwhile: perhaps they ask again.
async fn heed(enough: &Signal<NoopRawMutex, ()>) -> Option<Brief> {
    loop {
        match asked_aloud().await {
            Asked::Answer => enough.signal(()),
            Asked::Forget => return None,
            Asked::Listen(brief) => return Some(brief),
        }
    }
}

/// Gives everyone their turn.
async fn asks(memory: &impl Memory, ears: &impl Ears, floor: &Floor) -> ! {
    let mut next = None;
    loop {
        let brief = match next.take() {
            Some(brief) => brief,
            None => match asked_aloud().await {
                Asked::Listen(brief) => brief,
                _ => continue,
            },
        };
        speech::start();
        if key(memory).is_none() {
            tell(Event::Failed("Add an OpenAI key on the web")).await;
            continue;
        }
        let turn = Rc::new(Turn { brief, heard: Heard::default(), enough: Signal::new(), gone: Signal::new(), done: Signal::new() });
        hurry(true);
        floor.take(&turn);
        let microphone = async {
            if let Either::First(()) = select(ears.listen(|samples| turn.heard.take(samples)), turn.heard.ended()).await {
                return;
            }
            pending().await
        };
        let result = select3(turn.done.wait(), microphone, heed(&turn.enough)).await;
        floor.leave();
        turn.gone.signal(());
        hurry(false);
        // Whoever still waits for more of it would wait forever.
        speech::end();
        let result = match result {
            Either3::First(result) => result,
            Either3::Second(()) => Err("The microphone doesn’t work"),
            Either3::Third(again) => {
                next = again;
                continue;
            }
        };
        if let Err(why) = result {
            tell(Event::Failed(why)).await;
        }
    }
}

pub async fn run<N: Net>(net: &N, memory: impl Memory, ears: &impl Ears, others: Others<'_>, random: impl Fn() -> u32) -> ! {
    let floor = Floor::default();
    join(boxed(|| answers(net, &memory, others, &random, &floor)), asks(&memory, ears, &floor)).await.0
}
