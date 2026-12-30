//! knob-os on a real knob. One core draws, the other talks to the world.

#![no_std]
#![no_main]
#![cfg_attr(feature = "measure", allow(dead_code))]

extern crate alloc;

mod cable;
mod hand;
#[cfg(feature = "measure")]
mod measure;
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

esp_hal::assign_resources! {
    /// How the board is wired.
    pub Parts<'d> {
        light: Light<'d> {
            pwm: LEDC,
            pin: GPIO47,
        },
        screen: Screen<'d> {
            spi: SPI2,
            dma: DMA_CH0,
            clock: GPIO13,
            select: GPIO14,
            data0: GPIO15,
            data1: GPIO16,
            data2: GPIO17,
            data3: GPIO18,
            reset: GPIO21,
        },
        ring: Ring<'d> {
            right: GPIO8,
            left: GPIO7,
        },
        skin: Skin<'d> {
            i2c: I2C0,
            data: GPIO11,
            clock: GPIO12,
            signal: GPIO9,
            reset: GPIO10,
        },
        cable: Cable<'d> {
            usb: USB_DEVICE,
            plus: GPIO20,
            minus: GPIO19,
            uart: UART0,
            receive: GPIO44,
        },
        timers: Timers<'d> {
            group: TIMG0,
        },
    }
}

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

    let parts = split_resources!(p);
    let mut second = CpuControl::new(p.CPU_CTRL);
    // SAFETY: nothing else refers to it.
    let stack = unsafe { &mut *&raw mut UI_STACK };
    let running = second.start_app_core(stack, move || ui::run(parts, modules));
    // Dropping it would stop the core.
    core::mem::forget(running);

    // It would be too much for the flash, with the pretend home in it.
    if cfg!(feature = "measure") {
        loop {
            core::hint::spin_loop();
        }
    }
    esp_rtos::start(SystemTimer::new(p.SYSTIMER).alarm0);
    net::run(p.WIFI, store, power::Gauge::new(p.ADC1, p.GPIO1))
}
