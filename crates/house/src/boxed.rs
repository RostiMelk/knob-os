use alloc::boxed::Box;
use core::pin::Pin;

use embassy_futures::join::join_array;

/// Not `Box::pin`: that makes the future where it's called and then moves it,
/// so whoever polls it needs stack for all of it, every time. This gives that
/// back.
#[inline(never)]
pub fn boxed<F: Future>(make: impl FnOnce() -> F) -> Pin<Box<F>> {
    Box::pin(make())
}

/// Does the first `N` of something at the same time.
pub async fn at_once<const N: usize, F: Future>(one: impl FnMut(usize) -> F) -> [F::Output; N] {
    boxed(|| join_array(core::array::from_fn(one))).await
}
