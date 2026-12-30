//! Plays the scenarios the simulator models for real, over and over, and prints
//! the same table as `sim perf`.

#![no_std]
#![no_main]

use demo::Home;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::ledc::channel::ChannelIFace;
use esp_hal::timer::PeriodicTimer;
use esp_hal::timer::timg::TimerGroup;
use esp_println::println;
use image::scenarios::{SCENARIOS, STEP_MS, Scenario};
use image::timing::{HEAD, Times};
use knob::panel::Panel;
use knob::screen::{draw, lamp, turn};
use shell::knob::Knob;

esp_bootloader_esp_idf::esp_app_desc!();

static FRESH: Knob<Home> = image::knob();
static mut KNOB: Knob<Home> = image::knob();
/// As many as the longest scenario has frames.
static mut TIMES: Times<1100> = Times::new();

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    let knob::Parts { light, screen, timers, chip, .. } = knob::parts(p);
    knob::on_second_core(chip.cores, move || {
        let light = lamp(light);
        // SAFETY: `draw` sends a tile after drawing it, and `Behind::send` waits
        // for the one before, so a buffer is never drawn into on its way out.
        unsafe {
            let tiles = [0, 1].map(|i| (*&raw const KNOB).buffer(i));
            Panel::start(screen, tiles, PeriodicTimer::new(TimerGroup::new(timers.group).timer1));
        }
        // SAFETY: only this closure has it, apart from the tile buffers above.
        let knob = unsafe { &mut *&raw mut KNOB };
        light.set_duty(knob.shell.light()).unwrap();
        loop {
            println!("{HEAD}  torn");
            SCENARIOS.iter().for_each(|s| time(knob, s));
            println!("done");
        }
    });
    loop {
        core::hint::spin_loop();
    }
}

fn time(knob: &mut Knob<Home>, s: &Scenario) {
    // SAFETY: a `Knob` is plain data, and nothing else refers to this one.
    unsafe { core::ptr::copy_nonoverlapping(&raw const FRESH, knob, 1) };
    // SAFETY: nothing else refers to it.
    let times = unsafe { &mut *&raw mut TIMES };
    *times = Times::new();
    s.start(knob);
    let (mut next, mut torn) = (0, 0);
    for f in 0..s.ms / STEP_MS {
        let turn_now = turn();
        let now = f * STEP_MS;
        s.play(now, &mut next, |input| knob.shell.input(input));
        let frame = draw(knob, s.clock(now));
        if now >= s.from {
            times.add(frame.us as f32, frame.cpu_us as f32, frame.pixels);
            torn += frame.torn as u32;
        }
        while turn() == turn_now {}
    }
    _ = times.row(s.name, esp_println::Printer);
    println!("  {torn:>4}");
}
