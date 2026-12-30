//! The interface, which has a core to itself: nothing the network does can take
//! its time.

use esp_hal::peripherals::*;
use esp_hal::gpio::{DriveMode, Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c, SoftwareTimeout};
use esp_hal::ledc::channel::{self, ChannelIFace};
use esp_hal::ledc::timer::{self, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::{Duration, Instant, Rate};
use esp_hal::timer::PeriodicTimer;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::uart::UartRx;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;
use esp_println::println;
use house::link::Front;
use demo::Home;
use image::{Host, Knob};
use image::scenarios::{SCENARIOS, Scenario};

use shell::{Haptic, Modules, Shell};

use crate::cable::{Cable, Command};
use crate::hand::{self, Skin};
use crate::panel::{self, Behind, FRAME_US, Panel, now_us};

/// How long into a refresh a frame starts, so that its first tile is ready
/// about when the panel has passed it.
const HEAD_START_US: u64 = 1_500;
/// How often it looks after things when nothing moves.
const IDLE_US: u64 = 100_000;

enum Place {
    Pretend(Home),
    Real(Front),
}

impl Host for Place {
    fn tick(&mut self, shell: &mut Shell, now: u32) -> bool {
        match self {
            Place::Pretend(home) => home.tick(shell, now),
            Place::Real(front) => front.tick(shell),
        }
    }

    fn haptic(&mut self) -> Option<Haptic> {
        match self {
            Place::Pretend(home) => home.haptic.take(),
            Place::Real(front) => front.haptic.take(),
        }
    }

    fn pretend(&mut self) -> &mut Home {
        if let Place::Real(_) = self {
            *self = Place::Pretend(Home::new());
        }
        let Place::Pretend(home) = self else { unreachable!() };
        home
    }
}

/// Too much for the stack, so it starts out where it stays.
static mut KNOB: Knob<Place> = Knob::with(Place::Real(Front::new()));
/// To start a scenario from.
static FRESH: Knob<Place> = Knob::with(Place::Pretend(Home::new()));

/// The renderer's tile buffer, by its place.
pub fn tile(which: usize) -> &'static [u16] {
    unsafe { (*&raw const KNOB).buffer(which) }
}

struct Frame {
    /// From starting on it until its last byte is on the panel, less what it
    /// had to wait for the refresh.
    us: u32,
    /// Of which the processor worked.
    cpu_us: u32,
    pixels: i32,
    torn: bool,
}

/// It's too far into this refresh to start on a frame for it: a long one would
/// still be drawing when the next one comes by.
fn too_late() -> bool {
    (now_us() - HEAD_START_US) % FRAME_US > 3_000
}

/// Which refresh a frame that starts now goes with.
fn turn() -> u64 {
    (now_us() - HEAD_START_US) / FRAME_US
}

fn draw(knob: &mut Knob<Place>, now: u32) -> Frame {
    let mut behind = Behind::new(turn() * FRAME_US);
    let start = Instant::now();
    let mut waited = 0;
    let mut pixels = 0;
    let tiles = knob.frame(now);
    for i in 0..tiles {
        let rect = knob.render(i);
        let before = Instant::now();
        behind.send(i & 1, rect);
        waited += before.elapsed().as_micros();
        pixels += rect.area();
    }
    let before = Instant::now();
    behind.finish();
    waited += before.elapsed().as_micros();
    let us = start.elapsed().as_micros();
    Frame { us: us as u32 - behind.held_us, cpu_us: (us - waited) as u32, pixels, torn: behind.torn }
}

/// The scenarios the simulator models, for real, and the same table as `sim
/// perf`. The knob starts over afterwards.
fn measure(knob: &mut Knob<Place>, scenarios: impl Iterator<Item = &'static Scenario>) -> ! {
    println!("ms per frame           n  median     p95   worst      cpu  screen  late  torn");
    for s in scenarios {
        // SAFETY: a `Knob` is plain data, and nothing else refers to this one.
        unsafe { core::ptr::copy_nonoverlapping(&raw const FRESH, knob, 1) };
        s.start(knob);
        let mut times = [0u32; 512];
        let (mut n, mut cpu, mut pixels, mut torn, mut next) = (0, 0u64, 0u64, 0, 0);
        for f in 0..s.ms / 16 {
            let turn_now = turn();
            let now = f * 16;
            s.play(now, &mut next, |(kind, a, b)| knob.input(kind, a, b));
            let frame = draw(knob, s.clock(now));
            if now >= s.from && frame.pixels > 0 && n < times.len() {
                times[n] = frame.us;
                n += 1;
                cpu += frame.cpu_us as u64;
                pixels += frame.pixels as u64;
                torn += frame.torn as u32;
            }
            while turn() == turn_now {}
        }
        let times = &mut times[..n];
        times.sort_unstable();
        let at = |percent: usize| times.get((n.max(1) - 1) * percent / 100).copied().unwrap_or(0) as f32 / 1000.0;
        let late = times.iter().filter(|t| **t as u64 > FRAME_US).count();
        let mean = |sum: u64| sum as f32 / n.max(1) as f32;
        println!(
            "{:<18} {:>5} {:>7.1} {:>7.1} {:>7.1} {:>8.1} {:>6.0}% {:>5} {:>5}",
            s.name, n, at(50), at(95), at(100), mean(cpu) / 1000.0, mean(pixels) / 1296.0, late, torn
        );
    }
    println!("done");
    esp_hal::system::software_reset();
}

/// Sends what's on the screen over the cable.
fn picture(knob: &mut Knob<Place>, cable: &mut Cable) {
    knob.engine.invalidate();
    for i in 0..knob.frame(now_us() as u32 / 1000) {
        let rect = knob.render(i);
        cable.send(rect, tile(i & 1));
    }
    println!("whole picture");
    // The screen has it already, but the renderer can't know.
    knob.engine.invalidate();
}

#[allow(non_snake_case)]
/// What the interface needs of the chip.
pub struct Parts {
    pub DMA_CH0: DMA_CH0<'static>,
    pub GPIO10: GPIO10<'static>,
    pub GPIO11: GPIO11<'static>,
    pub GPIO12: GPIO12<'static>,
    pub GPIO13: GPIO13<'static>,
    pub GPIO14: GPIO14<'static>,
    pub GPIO15: GPIO15<'static>,
    pub GPIO16: GPIO16<'static>,
    pub GPIO17: GPIO17<'static>,
    pub GPIO18: GPIO18<'static>,
    pub GPIO19: GPIO19<'static>,
    pub GPIO20: GPIO20<'static>,
    pub GPIO21: GPIO21<'static>,
    pub GPIO44: GPIO44<'static>,
    pub GPIO47: GPIO47<'static>,
    pub GPIO7: GPIO7<'static>,
    pub GPIO8: GPIO8<'static>,
    pub GPIO9: GPIO9<'static>,
    pub I2C0: I2C0<'static>,
    pub LEDC: LEDC<'static>,
    pub SPI2: SPI2<'static>,
    pub TIMG0: TIMG0<'static>,
    pub UART0: UART0<'static>,
    pub USB_DEVICE: USB_DEVICE<'static>,
}

pub fn run(p: Parts, modules: Modules) -> ! {
    // Dark until there's something to see.
    let mut ledc = Ledc::new(p.LEDC);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut beat = ledc.timer::<LowSpeed>(timer::Number::Timer0);
    beat.configure(timer::config::Config {
        duty: timer::config::Duty::Duty10Bit,
        clock_source: timer::LSClockSource::APBClk,
        frequency: Rate::from_khz(25),
    })
    .unwrap();
    let mut light = ledc.channel(channel::Number::Channel0, p.GPIO47);
    light
        .configure(channel::config::Config { timer: &beat, duty_pct: 0, drive_mode: DriveMode::PushPull })
        .unwrap();

    println!("light ok");

    let bus = Spi::new(p.SPI2, SpiConfig::default().with_frequency(Rate::from_mhz(50)))
        .unwrap()
        .with_sck(p.GPIO13)
        .with_cs(p.GPIO14)
        .with_sio0(p.GPIO15)
        .with_sio1(p.GPIO16)
        .with_sio2(p.GPIO17)
        .with_sio3(p.GPIO18)
        .with_dma(p.DMA_CH0)
        // Commands are copied here; tiles go straight from the renderer.
        .with_buffers(esp_hal::dma_rx_buffer!(64).unwrap(), esp_hal::dma_tx_buffer!(64).unwrap());
    let out = |pin| Output::new(pin, Level::High, OutputConfig::default());
    // SAFETY: `draw` sends a tile after drawing it, and `Behind::send` waits for
    // the one before, so a buffer is never drawn into on its way out.
    let buffers = unsafe { [panel::wrap(0), panel::wrap(1)] };
    let timers = TimerGroup::new(p.TIMG0);
    Panel::start(bus, out(esp_hal::gpio::Pin::degrade(p.GPIO21)), buffers, PeriodicTimer::new(timers.timer1));

    println!("screen set up");

    let pulled = InputConfig::default().with_pull(Pull::Up);
    hand::watch_ring(PeriodicTimer::new(timers.timer0), Input::new(p.GPIO8, pulled), Input::new(p.GPIO7, pulled));
    println!("ring ok");
    // The longest takes a third of this. Without a limit, a stuck wire would
    // stop everything.
    let limit = SoftwareTimeout::Transaction(Duration::from_millis(1));
    let wires = I2c::new(p.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(400)).with_software_timeout(limit))
        .unwrap()
        .with_sda(p.GPIO11)
        .with_scl(p.GPIO12);
    let mut skin = Skin::new(wires, Input::new(p.GPIO9, pulled), out(esp_hal::gpio::Pin::degrade(p.GPIO10)));
    let mut cable = Cable::new(
        UsbSerialJtag::new(p.USB_DEVICE, p.GPIO20, p.GPIO19, Default::default()).unwrap(),
        UartRx::new(p.UART0, Default::default()).unwrap().with_rx(p.GPIO44),
    );

    // SAFETY: only this function has it, apart from the tile buffers above.
    let knob = unsafe { &mut *&raw mut KNOB };
    knob.shell.set_modules(modules);
    let mut finger = None;
    let (mut drawn, mut late, mut torn, mut worst, mut said) = (0u32, 0u32, 0u32, 0u32, Instant::now());
    let (mut last, mut last_turn, mut asked) = (Instant::now(), turn(), false);
    let first = draw(knob, 0);
    let mut lit = knob.shell.light();
    light.set_duty(lit).unwrap();
    println!("first frame: {} us, {} of it drawing", first.us, first.cpu_us);

    loop {
        let touch = skin.touch();
        let turned = hand::turned();
        let news = touch != finger || turned != 0;
        let moving = asked || news || knob.busy() || finger.is_some();
        if turn() == last_turn || too_late() || !moving && last.elapsed().as_micros() < IDLE_US {
            // What was turned meanwhile still counts.
            hand::put_back(turned);
            match cable.command() {
                Some(Command::Measure { from, every }) => measure(knob, SCENARIOS.iter().skip(from).step_by(every)),
                Some(Command::Input(kind, a, b)) => {
                    // From a computer it's always a test, and a test shouldn't
                    // wake anyone or move their music.
                    if let Place::Real(front) = &mut knob.home {
                        front.hands_off = true;
                    }
                    knob.input(kind, a, b);
                    asked = true;
                }
                Some(Command::Picture) => picture(knob, &mut cable),
                Some(Command::Free) => crate::room::tell(),
                Some(Command::Restart) => esp_hal::system::software_reset(),
                None => {}
            }
            continue;
        }
        (last, last_turn, asked) = (Instant::now(), turn(), false);
        if turned != 0 {
            knob.input(0, turned, 0);
        }
        match (finger, touch) {
            (None, Some((x, y))) => knob.input(1, x, y),
            (Some(_), Some((x, y))) => knob.input(2, x, y),
            (Some(_), None) => knob.input(3, 0, 0),
            (None, None) => {}
        }
        finger = touch;
        let frame = draw(knob, last.duration_since_epoch().as_millis() as u32);
        if lit != knob.shell.light() {
            lit = knob.shell.light();
            _ = light.set_duty(lit);
        }
        if let Some(h) = knob.home.haptic() {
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
