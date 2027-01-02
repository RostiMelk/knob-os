//! What the microphone hears, on its way to OpenAI.

use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::future::pending;

use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;

use super::SECOND;
use crate::link::louder;

/// How much of what's heard goes out at once, at least and at most: a tenth of
/// a second, or more to catch up.
const PIECE: (usize, usize) = (SECOND / 10, SECOND / 2);

/// The microphone.
#[allow(async_fn_in_trait)]
pub trait Ears {
    /// Hands over what it hears, `RATE` samples a second, for as long as this
    /// runs. Returns only if it can't.
    async fn listen(&self, hear: impl FnMut(&[i16]));
}

/// What the microphone has heard. It doesn't wait for a connection, so nothing
/// they say is lost to that.
#[derive(Default)]
pub(super) struct Heard {
    samples: RefCell<Vec<u8>>,
    more: Signal<NoopRawMutex, ()>,
    /// How much of that has gone out.
    sent: Cell<usize>,
    /// That has arrived, so nobody needs it again.
    arrives: Cell<bool>,
    /// They're done.
    over: Cell<bool>,
    off: Signal<NoopRawMutex, ()>,
}

impl Heard {
    pub fn take(&self, samples: &[i16]) {
        self.samples.borrow_mut().extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        self.more.signal(());
        louder(loudness(samples));
    }

    /// The next of it, if there's that much.
    pub fn next(&self, least: usize) -> Option<Vec<u8>> {
        let mut all = self.samples.borrow_mut();
        if self.arrives.get() {
            all.drain(..self.sent.take());
        }
        let left = &all[self.sent.get()..];
        if left.len() < least {
            return None;
        }
        let some = &left[..left.len().min(PIECE.1)];
        self.sent.set(self.sent.get() + some.len());
        Some(some.to_vec())
    }

    /// Enough of it to be worth sending.
    pub async fn piece(&self) -> Vec<u8> {
        loop {
            if self.over.get() {
                pending::<()>().await;
            }
            if let Some(piece) = self.next(PIECE.0) {
                return piece;
            }
            self.more.wait().await;
        }
    }

    pub fn arrives(&self) {
        self.arrives.set(true);
    }

    pub fn has_arrived(&self) -> bool {
        self.arrives.get()
    }

    /// None of it did: all of it has to go out again.
    pub fn again(&self) {
        self.sent.set(0);
    }

    pub fn end(&self) {
        self.over.set(true);
        self.off.signal(());
    }

    pub fn is_over(&self) -> bool {
        self.over.get()
    }

    pub async fn ended(&self) {
        self.off.wait().await;
    }
}

/// The knob's microphone is a quiet one, and its silence isn't zero.
#[derive(Default)]
pub struct Tuning {
    /// What it is instead, in 4096ths.
    zero: Option<i32>,
}

impl Tuning {
    const LOUDER: i32 = 8;

    pub fn tune(&mut self, sample: i16) -> i16 {
        let sample = (sample as i32) << 12;
        let zero = self.zero.get_or_insert(sample);
        // Slower than the deepest voice.
        *zero += (sample - *zero) >> 8;
        ((((sample - *zero) >> 4) * Tuning::LOUDER) >> 8).clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

/// 0 for a quiet room, 255 for someone who speaks up right next to it.
pub fn loudness(samples: &[i16]) -> u8 {
    let sum: u64 = samples.iter().map(|s| (*s as i64 * *s as i64) as u64).sum();
    let mean = (sum / samples.len().max(1) as u64).max(1);
    // Sixteenths of a doubling, which is close to how loud it seems.
    let whole = mean.ilog2();
    let log = whole * 16 + ((mean << 4 >> whole) as u32 & 15);
    ((log.saturating_sub(12 * 16) * 255) / (13 * 16)).min(255) as u8
}
