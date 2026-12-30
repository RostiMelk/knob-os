//! Plays the scenarios the simulator models for real, over and over, and prints
//! the same table as `sim perf`. Then nothing else runs.

use demo::Home;
use esp_println::println;
use image::scenarios::{SCENARIOS, STEP_MS, Scenario};
use image::timing::{HEAD, Times};
use shell::knob::Knob;

use crate::ui::{draw, turn};

static FRESH: Knob<Home> = image::knob();
/// As many as the longest scenario has frames.
static mut TIMES: Times<1100> = Times::new();

pub fn run(knob: &mut Knob<Home>) -> ! {
    loop {
        println!("{HEAD}  torn");
        SCENARIOS.iter().for_each(|s| time(knob, s));
        println!("done");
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
