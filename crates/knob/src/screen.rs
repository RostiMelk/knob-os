//! Frames, drawn and sent in step with the panel.

use esp_hal::gpio::DriveMode;
use esp_hal::ledc::channel::{self, Channel, ChannelIFace};
use esp_hal::ledc::timer::{self, Timer, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::time::{Instant, Rate};
use shell::knob::{Host, Knob};
use static_cell::StaticCell;

use crate::panel::{Behind, FRAME_US, now_us};

/// How long into a refresh a frame starts, so that its first tile is ready
/// about when the panel has passed it.
const HEAD_START_US: u64 = 1_500;

pub struct Frame {
    /// From starting on it until its last byte is on the panel, less what it
    /// had to wait for the refresh.
    pub us: u32,
    pub cpu_us: u32,
    pub pixels: i32,
    pub torn: bool,
}

/// It's too far into this refresh to start on a frame for it: a long one would
/// still be drawing when the next one comes by.
pub fn too_late() -> bool {
    (now_us() - HEAD_START_US) % FRAME_US > 3_000
}

/// Which refresh a frame that starts now goes with.
pub fn turn() -> u64 {
    (now_us() - HEAD_START_US) / FRAME_US
}

pub fn draw<H: Host>(knob: &mut Knob<H>, now: u32) -> Frame {
    let mut behind = Behind::new(turn() * FRAME_US);
    let start = Instant::now();
    let mut waited = 0;
    let mut pixels = 0;
    let tiles = knob.frame(now);
    for i in 0..tiles {
        let rect = knob.render(i);
        let before = Instant::now();
        behind.send(knob.buffer(i), rect);
        waited += before.elapsed().as_micros();
        pixels += rect.area();
    }
    let before = Instant::now();
    behind.finish();
    waited += before.elapsed().as_micros();
    let us = start.elapsed().as_micros();
    Frame { us: us as u32 - behind.held_us, cpu_us: (us - waited) as u32, pixels, torn: behind.torn }
}

pub fn lamp(p: crate::Light<'static>) -> Channel<'static, LowSpeed> {
    static BEAT: StaticCell<Timer<LowSpeed>> = StaticCell::new();
    let mut ledc = Ledc::new(p.pwm);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let beat = BEAT.init(ledc.timer(timer::Number::Timer0));
    beat.configure(timer::config::Config {
        duty: timer::config::Duty::Duty10Bit,
        clock_source: timer::LSClockSource::APBClk,
        frequency: Rate::from_khz(25),
    })
    .unwrap();
    let mut light = ledc.channel(channel::Number::Channel0, p.pin);
    light.configure(channel::config::Config { timer: beat, duty_pct: 0, drive_mode: DriveMode::PushPull }).unwrap();
    light
}
