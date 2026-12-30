//! knob-os on a real knob. One core draws, the other talks to the world.

#![no_std]
#![no_main]

extern crate alloc;

mod cable;
mod hand;
mod net;
mod panel;
mod panel_init;
mod power;
mod room;
mod serve;
mod setup;
mod store;
mod ui;
mod web;
mod wifi;

use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::ram;
use esp_hal::system::{CpuControl, Stack};
use esp_hal::timer::systimer::SystemTimer;
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

static mut UI_STACK: Stack<{ 24 * 1024 }> = Stack::new();

#[esp_hal::main]
fn main() -> ! {
    room::mark();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    println!("knob-os {}", env!("CARGO_PKG_VERSION"));
    // What asks for just any memory gets it from the first, outside the chip.
    // The rest is for Wi-Fi, whose buffers can't be there. What this doesn't
    // take is this core's stack, and decoding a cover needs most of that:
    // `build-knob.sh` checks that it has enough.
    esp_alloc::psram_allocator!(p.PSRAM, esp_hal::psram);
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 8 * 1024);

    let (store, modules) = store::Store::open(p.FLASH);

    let parts = ui::Parts {
        DMA_CH0: p.DMA_CH0,
        GPIO10: p.GPIO10,
        GPIO11: p.GPIO11,
        GPIO12: p.GPIO12,
        GPIO13: p.GPIO13,
        GPIO14: p.GPIO14,
        GPIO15: p.GPIO15,
        GPIO16: p.GPIO16,
        GPIO17: p.GPIO17,
        GPIO18: p.GPIO18,
        GPIO19: p.GPIO19,
        GPIO20: p.GPIO20,
        GPIO21: p.GPIO21,
        GPIO44: p.GPIO44,
        GPIO47: p.GPIO47,
        GPIO7: p.GPIO7,
        GPIO8: p.GPIO8,
        GPIO9: p.GPIO9,
        I2C0: p.I2C0,
        LEDC: p.LEDC,
        SPI2: p.SPI2,
        TIMG0: p.TIMG0,
        UART0: p.UART0,
        USB_DEVICE: p.USB_DEVICE,
    };
    let mut second = CpuControl::new(p.CPU_CTRL);
    // SAFETY: nothing else refers to it.
    let stack = unsafe { &mut *&raw mut UI_STACK };
    let running = second.start_app_core(stack, move || ui::run(parts, modules));
    // Dropping it would stop the core.
    core::mem::forget(running);

    esp_rtos::start(SystemTimer::new(p.SYSTIMER).alarm0);
    net::run(p.WIFI, store, power::Gauge::new(p.ADC1, p.GPIO1))
}
