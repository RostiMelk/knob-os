//! What a hand can do to it: turn the ring and touch the glass. And the motor
//! that answers.

use core::cell::RefCell;
use core::sync::atomic::{AtomicI32, Ordering};

use critical_section::Mutex;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::i2c::master::{Config, I2c, SoftwareTimeout};
use esp_hal::time::{Duration, Rate};
use esp_hal::timer::PeriodicTimer;
use esp_hal::{handler, ram};
use shell::Haptic;

const TOUCH: u8 = 0x15;
const MOTOR: u8 = 0x5a;

static TURNED: AtomicI32 = AtomicI32::new(0);
static RING: Mutex<RefCell<Option<Ring>>> = Mutex::new(RefCell::new(None));

struct Ring {
    timer: PeriodicTimer<'static, Blocking>,
    ways: [Way; 2],
}

/// This isn't a common rotary encoder: one pin pulses for every click to the
/// right, the other for every click to the left.
struct Way {
    pin: Input<'static>,
    last: bool,
    same: u8,
    rested: bool,
}

impl Way {
    /// One click is a firm low, then a firm high; "firm" is twice in a row.
    fn clicked(&mut self) -> bool {
        let high = self.pin.is_high();
        self.same = if high == self.last { self.same.saturating_add(1) } else { 1 };
        self.last = high;
        if self.same < 2 {
            return false;
        }
        if !high {
            self.rested = true;
        }
        high && core::mem::take(&mut self.rested)
    }
}

#[handler]
#[ram]
fn look() {
    critical_section::with(|cs| {
        let mut ring = RING.borrow_ref_mut(cs);
        let Some(ring) = ring.as_mut() else { return };
        ring.timer.clear_interrupt();
        let [right, left] = &mut ring.ways;
        TURNED.fetch_add(right.clicked() as i32 - left.clicked() as i32, Ordering::Relaxed);
    });
}

pub fn watch_ring(p: crate::Ring<'static>, mut timer: PeriodicTimer<'static, Blocking>) {
    timer.set_interrupt_handler(look);
    timer.start(Duration::from_millis(3)).unwrap();
    timer.listen();
    let way = |pin: Input<'static>| Way { last: pin.is_high(), pin, same: 0, rested: false };
    let ring = Ring { timer, ways: [way(Input::new(p.right, pulled())), way(Input::new(p.left, pulled()))] };
    critical_section::with(|cs| RING.borrow_ref_mut(cs).replace(ring));
}

fn pulled() -> InputConfig {
    InputConfig::default().with_pull(Pull::Up)
}

/// Clicks since last time, clockwise positive.
pub fn turned() -> i32 {
    TURNED.swap(0, Ordering::Relaxed)
}

pub fn put_back(clicks: i32) {
    TURNED.fetch_add(clicks, Ordering::Relaxed);
}

/// Both on the same two wires.
pub struct Skin {
    bus: I2c<'static, Blocking>,
    signal: Input<'static>,
    down: bool,
    motor: bool,
}

impl Skin {
    pub fn new(p: crate::Skin<'static>) -> Skin {
        // The longest takes a third of this. Without a limit, a stuck wire
        // would stop everything.
        let limit = SoftwareTimeout::Transaction(Duration::from_millis(1));
        let bus = I2c::new(p.i2c, Config::default().with_frequency(Rate::from_khz(400)).with_software_timeout(limit));
        let bus = bus.unwrap().with_sda(p.data).with_scl(p.clock);
        let signal = Input::new(p.signal, pulled());
        let mut reset = Output::new(p.reset, Level::Low, OutputConfig::default());
        let delay = Delay::new();
        delay.delay_millis(10);
        reset.set_high();
        delay.delay_millis(60);
        core::mem::forget(reset);
        let mut s = Skin { bus, signal, down: false, motor: false };
        s.motor = s.start_motor().is_ok();
        // Stay awake: asleep it misses the start of a touch.
        let awake = s.bus.write(TOUCH, &[0xfe, 1]);
        esp_println::println!("touch {}, motor {}", if awake.is_ok() { "ok" } else { "silent" }, s.motor);
        s
    }

    pub fn touch(&mut self) -> Option<(i32, i32)> {
        // It pulls the line low when it has news, and is polled while touched.
        if !self.down && self.signal.is_high() {
            return None;
        }
        let mut d = [0u8; 5];
        // It doesn't answer when it has nothing to say.
        let read = self.bus.write_read(TOUCH, &[0x02], &mut d);
        self.down = read.is_ok() && d[0] & 0x0f != 0;
        // The glass is the other way up than the screen: see `panel`.
        let at = |high: u8, low: u8| 359 - ((high as i32 & 0x0f) << 8 | low as i32).min(359);
        self.down.then(|| (at(d[1], d[2]), at(d[3], d[4])))
    }

    fn start_motor(&mut self) -> Result<(), esp_hal::i2c::master::Error> {
        self.bus.write(MOTOR, &[0x01, 0x80])?;
        Delay::new().delay_millis(10);
        self.bus.write(MOTOR, &[0x01, 0x00])?;
        let mut feedback = [0];
        self.bus.write_read(MOTOR, &[0x1a], &mut feedback)?;
        // A plain motor, the first library of effects, its voltages, and
        // nothing added to the effects' own timing.
        for set in [
            [0x1a, feedback[0] & 0x7f], [0x03, 1], [0x16, 0x53], [0x17, 0x89],
            [0x0d, 0], [0x0e, 0], [0x0f, 0], [0x10, 0],
        ] {
            self.bus.write(MOTOR, &set)?;
        }
        Ok(())
    }

    pub fn buzz(&mut self, h: Haptic) {
        if !self.motor {
            return;
        }
        let effect = match h {
            // The ring clicks by itself.
            Haptic::Tick => return,
            Haptic::Click => 1,
            Haptic::Bump => 10,
            Haptic::Alarm => 12,
        };
        for set in [[0x04, effect], [0x05, 0], [0x0c, 1]] {
            _ = self.bus.write(MOTOR, &set);
        }
    }
}
