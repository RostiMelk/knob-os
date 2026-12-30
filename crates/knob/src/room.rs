//! How much memory there's left, for whoever wonders.

use esp_hal::xtensa_lx::get_stack_pointer;
use esp_println::println;

const FRESH: u32 = 0x5EED_CAFE;
/// esp-hal guards the end of the stack with a word it doesn't want touched.
const GUARDED: usize = 4096 + 64;

fn bottom() -> *mut u32 {
    unsafe extern "C" {
        static mut _stack_end_cpu0: u32;
    }
    (&raw mut _stack_end_cpu0).wrapping_byte_add(GUARDED)
}

/// Marks the network core's stack, to see later how deep it went. Call first
/// thing.
pub fn mark() {
    let mut at = bottom();
    while (at as usize) < get_stack_pointer() as usize - 1024 {
        // SAFETY: below the stack pointer nothing lives.
        unsafe { at.write_volatile(FRESH) };
        at = at.wrapping_add(1);
    }
}

pub fn tell() {
    let mut at = bottom();
    // SAFETY: it's memory, whatever is in it.
    while unsafe { at.read_volatile() } == FRESH {
        at = at.wrapping_add(1);
    }
    let free = |kind: esp_alloc::MemoryCapability| esp_alloc::HEAP.free_caps(kind.into()) / 1024;
    println!(
        "never used: {} KB of stack; free: {} KB on the chip, {} KB next to it",
        (at as usize - bottom() as usize) / 1024,
        free(esp_alloc::MemoryCapability::Internal),
        free(esp_alloc::MemoryCapability::External),
    );
}
