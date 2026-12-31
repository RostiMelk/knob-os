//! knob-os on a real knob. One core draws, the other talks to the world.

#![no_std]
#![no_main]

extern crate alloc;

mod aside;
mod cable;
mod ears;
mod hand;
mod net;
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
use esp_hal::timer::systimer::SystemTimer;
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal::main]
fn main() -> ! {
    room::mark();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_println::logger::init_logger(log::LevelFilter::Info);
    println!("knob-os {}", shell::VERSION);
    let knob::Parts { light, screen, ring, skin, cable, timers, system, battery, ears, chip } = knob::parts(p);
    // What asks for just any memory gets it from the first, outside the chip.
    // The rest is for Wi-Fi, whose buffers can't be there. What this doesn't
    // take is this core's stack: `build-knob.sh` checks that it has enough.
    esp_alloc::psram_allocator!(chip.memory, esp_hal::psram);
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 6 * 1024);

    knob::pictures::unpack();

    let (store, modules, stations) = store::Store::open(chip.flash);
    let parts = ui::Parts { light, screen, ring, skin, cable, timers };
    knob::on_second_core(chip.cores, move || ui::run(parts, modules));
    esp_rtos::start(SystemTimer::new(system.timer).alarm0);
    house::aside::at(aside::aside);
    net::run(chip.wifi, store, modules, stations, power::Gauge::new(battery), ears::Ears::new(ears))
}
