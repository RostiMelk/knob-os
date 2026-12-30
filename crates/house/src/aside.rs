//! Work that takes more stack than there is where it's asked for, as unpacking
//! a picture does on the knob.

use core::cell::Cell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;

/// Does the work somewhere with enough room, and returns once it's done.
pub type Place = fn(&mut (dyn FnMut() + Send));

/// Right there, unless there's a better one.
static PLACE: Mutex<CriticalSectionRawMutex, Cell<Place>> = Mutex::new(Cell::new(|work| work()));

pub fn at(place: Place) {
    PLACE.lock(|p| p.set(place));
}

pub fn aside<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    let (mut work, mut done) = (Some(work), None);
    PLACE.lock(|p| p.get())(&mut || done = work.take().map(|work| work()));
    done.expect("it was done")
}
