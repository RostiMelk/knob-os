//! The interface, which has a core to itself: nothing the network does can take
//! its time.

use esp_hal::gpio::DriveMode;
use esp_hal::ledc::channel::{self, Channel, ChannelIFace};
use esp_hal::ledc::timer::{self, Timer, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::time::{Instant, Rate};
use esp_hal::timer::PeriodicTimer;
use esp_hal::timer::timg::TimerGroup;
use esp_println::println;
use shell::knob::Knob;
use shell::{Input, Modules};
use static_cell::StaticCell;

use crate::Parts;
use crate::cable::{Cable, Command};
use crate::hand::{self, Skin};
use crate::panel::{Behind, FRAME_US, Panel, now_us};

#[cfg(feature = "measure")]
type Home = demo::Home;
#[cfg(not(feature = "measure"))]
type Home = house::link::Front;

/// How long into a refresh a frame starts, so that its first tile is ready
/// about when the panel has passed it.
const HEAD_START_US: u64 = 1_500;
/// How often it looks after things when nothing moves.
const IDLE_US: u64 = 100_000;

/// Too much for the stack, so it starts out where it stays.
static mut KNOB: Knob<Home> = Knob::new(Home::new());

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
fn too_late() -> bool {
    (now_us() - HEAD_START_US) % FRAME_US > 3_000
}

/// Which refresh a frame that starts now goes with.
pub fn turn() -> u64 {
    (now_us() - HEAD_START_US) / FRAME_US
}

pub fn draw(knob: &mut Knob<Home>, now: u32) -> Frame {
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

#[cfg(not(feature = "measure"))]
fn picture(knob: &mut Knob<Home>, cable: &mut Cable) {
    knob.engine.invalidate();
    for i in 0..knob.frame(now_us() as u32 / 1000) {
        let rect = knob.render(i);
        cable.send(rect, knob.buffer(i));
    }
    println!("whole picture");
    // The screen has it already, but the renderer can't know.
    knob.engine.invalidate();
}

fn lamp(p: crate::Light<'static>) -> Channel<'static, LowSpeed> {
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

pub fn run(p: Parts<'static>, modules: Modules) -> ! {
    // Dark until there's something to see.
    let light = lamp(p.light);
    let timers = TimerGroup::new(p.timers.group);
    // SAFETY: `draw` sends a tile after drawing it, and `Behind::send` waits for
    // the one before, so a buffer is never drawn into on its way out.
    unsafe {
        let tiles = [0, 1].map(|i| (*&raw const KNOB).buffer(i));
        Panel::start(p.screen, tiles, PeriodicTimer::new(timers.timer1));
    }
    hand::watch_ring(p.ring, PeriodicTimer::new(timers.timer0));
    let skin = Skin::new(p.skin);
    let cable = Cable::new(p.cable);
    // SAFETY: only this function has it, apart from the tile buffers above.
    let knob = unsafe { &mut *&raw mut KNOB };
    knob.shell.set_modules(modules);
    let first = draw(knob, 0);
    println!("first frame: {} us, {} of it drawing", first.us, first.cpu_us);
    light.set_duty(knob.shell.light()).unwrap();
    #[cfg(feature = "measure")]
    crate::measure::run(knob);
    #[cfg(not(feature = "measure"))]
    live(knob, light, skin, cable)
}

#[cfg(not(feature = "measure"))]
fn live(knob: &mut Knob<Home>, light: Channel<LowSpeed>, mut skin: Skin, mut cable: Cable) -> ! {
    let mut finger = None;
    let (mut drawn, mut late, mut torn, mut worst, mut said) = (0u32, 0u32, 0u32, 0u32, Instant::now());
    let (mut last, mut last_turn, mut asked) = (Instant::now(), turn(), false);
    let mut lit = knob.shell.light();
    loop {
        let touch = skin.touch();
        let turned = hand::turned();
        let news = touch != finger || turned != 0;
        let moving = asked || news || knob.busy() || finger.is_some();
        if turn() == last_turn || too_late() || !moving && last.elapsed().as_micros() < IDLE_US {
            // What was turned meanwhile still counts.
            hand::put_back(turned);
            match cable.command() {
                Some(Command::Input(input)) => {
                    // From a computer it's always a test, and a test shouldn't
                    // wake anyone or move their music.
                    knob.host.hands_off = true;
                    knob.shell.input(input);
                    asked = true;
                }
                Some(Command::Picture) => picture(knob, &mut cable),
                Some(Command::Memory) => crate::room::tell(),
                Some(Command::Restart) => esp_hal::system::software_reset(),
                None => {}
            }
            continue;
        }
        (last, last_turn, asked) = (Instant::now(), turn(), false);
        if turned != 0 {
            knob.shell.input(Input::Turn(turned));
        }
        match (finger, touch) {
            (None, Some((x, y))) => knob.shell.input(Input::Down { x, y }),
            (Some(_), Some((x, y))) => knob.shell.input(Input::Move { x, y }),
            (Some(_), None) => knob.shell.input(Input::Up),
            (None, None) => {}
        }
        finger = touch;
        let frame = draw(knob, last.duration_since_epoch().as_millis() as u32);
        if lit != knob.shell.light() {
            lit = knob.shell.light();
            _ = light.set_duty(lit);
        }
        if let Some(h) = knob.host.haptic.take() {
            skin.buzz(h);
        }
        if frame.pixels > 0 {
            drawn += 1;
            late += (frame.us as u64 > FRAME_US) as u32;
            torn += frame.torn as u32;
            worst = worst.max(frame.us);
        }
        if said.elapsed().as_millis() >= 5000 {
            if drawn > 0 {
                println!("{drawn} frames, {late} late, {torn} torn, slowest {}.{} ms", worst / 1000, worst % 1000 / 100);
            }
            (drawn, late, torn, worst, said) = (0, 0, 0, 0, Instant::now());
        }
    }
}
