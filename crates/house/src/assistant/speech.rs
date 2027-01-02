//! What the assistant says out loud. A speaker can start on it while the rest
//! is still being made.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Timer};

use super::{RATE, SECOND};
use crate::chime::wav;

/// For the speaker to fetch.
pub const ANSWER: &str = "/answer.wav";
/// A longer answer is cut off.
const LONGEST: usize = SECOND * 20;
/// Longer than any answer. Speakers play a WAV until there's no more of it.
const ENDLESS: usize = 0x7fff_ff00;
const LOOK: Duration = Duration::from_millis(10);

struct Said {
    /// How many there were before this one.
    turn: u32,
    /// In the pieces it came in, so that nobody ever has to wait for all of it
    /// to be copied.
    pieces: Vec<Arc<Vec<u8>>>,
    length: usize,
    /// A speaker is to say it.
    aloud: bool,
    /// There's no more to come.
    over: bool,
}

static SAID: Mutex<CriticalSectionRawMutex, RefCell<Said>> =
    Mutex::new(RefCell::new(Said { turn: 0, pieces: Vec::new(), length: 0, aloud: false, over: true }));

fn with<R>(f: impl FnOnce(&mut Said) -> R) -> R {
    SAID.lock(|s| f(&mut s.borrow_mut()))
}

/// Forgets the last one.
pub(super) fn start() {
    let before = with(|s| {
        let turn = s.turn.wrapping_add(1);
        core::mem::replace(s, Said { turn, pieces: Vec::new(), length: 0, aloud: false, over: false })
    });
    drop(before);
}

/// There will be something to hear. Says whether that's new.
pub(super) fn announce() -> bool {
    with(|s| !core::mem::replace(&mut s.aloud, true))
}

pub(super) fn add(sound: Vec<u8>) {
    let sound = Arc::new(sound);
    with(|s| {
        if !sound.is_empty() && s.length < LONGEST {
            s.length += sound.len();
            s.pieces.push(sound);
        }
    });
}

pub(super) fn end() {
    with(|s| s.over = true);
}

/// The last answer, if it's one to hear.
pub fn answer() -> Option<Speech> {
    with(|s| s.aloud.then_some(Speech { turn: s.turn }))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Speech {
    turn: u32,
}

impl Speech {
    fn with<R>(self, f: impl FnOnce(&Said) -> R) -> Option<R> {
        with(|s| (s.turn == self.turn).then(|| f(s)))
    }

    /// Of the WAV, once all of it is there.
    pub fn length(self) -> Option<usize> {
        self.with(|s| s.over.then_some(44 + s.length))?
    }

    pub fn head(self) -> [u8; 44] {
        wav(RATE, self.length().unwrap_or(44 + ENDLESS))
    }

    /// Waits for it if it has to. There's none after the last one, or once
    /// something else is being said.
    pub async fn piece(self, i: usize) -> Option<Arc<Vec<u8>>> {
        loop {
            let (piece, over) = self.with(|s| (s.pieces.get(i).cloned(), s.over))?;
            if piece.is_some() || over {
                return piece;
            }
            Timer::after(LOOK).await;
        }
    }
}
