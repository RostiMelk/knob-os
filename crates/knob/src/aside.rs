//! Where work goes that takes a lot of stack. Unpacking a cover takes 34 KB,
//! more than the chip has to spare.

use alloc::boxed::Box;
use core::cell::RefCell;
use core::mem::transmute;

use critical_section::Mutex;
use esp_hal::system::Cpu;
use esp_rtos::thread::{Stack, ThreadSpawner};

pub fn aside(work: &mut (dyn FnMut() + Send)) {
    static IDLE: Mutex<RefCell<Option<ThreadSpawner>>> = Mutex::new(RefCell::new(None));
    let idle = critical_section::with(|cs| IDLE.borrow_ref_mut(cs).take());
    // Next to the chip, as everything that's just boxed.
    let thread = idle.unwrap_or_else(|| ThreadSpawner::from_static(Box::leak(Box::new(Stack::<{ 64 * 1024 }>::new()))));
    // SAFETY: the thread is done with it before this returns.
    let work: &'static mut (dyn FnMut() + Send) = unsafe { transmute(work) };
    // The other core is the interface's alone.
    let ((), thread) = thread.with_pinned_to(Cpu::ProCpu).spawn(move || work()).join();
    critical_section::with(|cs| IDLE.borrow_ref_mut(cs).replace(thread));
}
