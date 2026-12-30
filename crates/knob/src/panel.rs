//! The screen: an ST77916, 360x360, on four data lines at 50 MHz.

use core::cell::RefCell;

use critical_section::Mutex;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::dma::DmaTxBuf;
use esp_hal::dma::aligned::DmaAlignedMut;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::spi::master::{Address, Command, Config, DataMode, Spi, SpiDma, SpiDmaTransfer};
use esp_hal::time::{Duration, Instant, Rate};
use esp_hal::timer::OneShotTimer;
use esp_hal::{handler, ram};
use gfx::engine::{self, TILE_PX};
use gfx::{H, Rect};

use crate::panel_init::SETUP;

const SOFT_RESET: u8 = 0x01;
const WAKE: u8 = 0x11;
const INVERT: u8 = 0x21;
const ON: u8 = 0x29;
const COLUMNS: u8 = 0x2a;
const ROWS: u8 = 0x2b;
const WRITE: u8 = 0x2c;
const ORIENTATION: u8 = 0x36;
const PIXELS: u8 = 0x3a;
/// How many lines' time it rests before each refresh. How long a line takes is
/// register 0xc2.
const REST: u8 = 0xc1;

/// Around 28 lines would make 60 refreshes a second.
const SHORT: u8 = 16;
const LONG: u8 = 42;
/// With 0x37 in register 0xc2, which is what the panel came with. Any shorter, and it
/// doesn't get to the end of each line: the left edge stays black.
const LINE_NS: u64 = 43_000;
const _: () = {
    let mut i = 0;
    while SETUP[i].0 != 0xc2 {
        i += 1;
    }
    assert!(SETUP[i].1[0] == 0x37, "then a line takes another time");
};
/// The earliest and latest that the first line comes after our frame starts:
/// its rest, and as far as the two can be out of step.
const REST_US: (u64, u64) = (700, 2_800);

pub const FRAME_US: u64 = engine::FRAME_US as u64;

pub fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

type Bus = SpiDma<'static, Blocking>;

enum State {
    Idle(Bus, DmaTxBuf),
    Sending(SpiDmaTransfer<'static, Blocking, DmaTxBuf>),
    /// Only while changing from one to the other.
    Moving,
}

/// Two buffers take turns: drawing a tile has to wait for the one before the
/// last to have left. Sending one waits for the last anyway.
pub struct Panel {
    state: State,
    /// Around the buffer that isn't on its way.
    spare: Option<DmaTxBuf>,
    /// How many lines, right now.
    resting: u8,
}

static PANEL: Mutex<RefCell<Option<(Panel, OneShotTimer<'static, Blocking>)>>> = Mutex::new(RefCell::new(None));

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> T {
    critical_section::with(|cs| f(&mut PANEL.borrow_ref_mut(cs).as_mut().unwrap().0))
}

#[handler]
#[ram]
fn beat() {
    critical_section::with(|cs| {
        if let Some((panel, timer)) = PANEL.borrow_ref_mut(cs).as_mut() {
            timer.clear_interrupt();
            timer.schedule(Duration::from_micros(panel.keep_time())).unwrap();
        }
    });
}

/// One frame on its way to the panel, right behind the panel's own refresh.
pub struct Behind {
    /// When that refresh began.
    refresh: u64,
    /// How long the frame has waited for it.
    pub held_us: u32,
    /// Part of it was so late that the panel showed half of it.
    pub torn: bool,
}

impl Behind {
    pub fn new(refresh: u64) -> Behind {
        Behind { refresh, held_us: 0, torn: false }
    }

    /// Sends the tile that was just drawn, and returns while it's on its way.
    /// Tiles have to alternate between the two buffers. They go from the bottom
    /// up, like the refresh.
    pub fn send(&mut self, px: &[u16], r: Rect) {
        finish();
        // Until the panel has shown the old picture in all of `r`. Then there's
        // a whole refresh of time to put the new one there.
        let passed = |lines: i32| lines as u64 * LINE_NS / 1000;
        let start = now_us();
        while now_us() < self.refresh + REST_US.1 + passed(H - r.y0) {}
        self.held_us += (now_us() - start) as u32;
        self.torn |= now_us() > self.refresh + FRAME_US + REST_US.0 + passed(H - r.y1);
        with(|p| p.send(px, r));
    }

}

/// Until the last tile is on the panel.
pub fn finish() {
    // Asking takes the lock that the other core needs too.
    while !with(|p| p.sent()) {
        Delay::new().delay_micros(2);
    }
}

impl Panel {
    /// # Safety
    /// The two are the renderer's own buffers, and it draws into the same
    /// memory. It may only do that while they're not being sent.
    pub unsafe fn start(p: crate::Screen<'static>, tiles: [&'static [u16]; 2], mut timer: OneShotTimer<'static, Blocking>) {
        let bus = Spi::new(p.spi, Config::default().with_frequency(Rate::from_mhz(engine::WIRE_MHZ)))
            .unwrap()
            .with_sck(p.clock)
            .with_cs(p.select)
            .with_sio0(p.data0)
            .with_sio1(p.data1)
            .with_sio2(p.data2)
            .with_sio3(p.data3)
            .with_dma(p.dma)
            // Commands are copied here; tiles go straight from the renderer.
            .with_buffers(esp_hal::dma_rx_buffer!(64).unwrap(), esp_hal::dma_tx_buffer!(64).unwrap());
        let mut reset = Output::new(p.reset, Level::Low, OutputConfig::default());
        let delay = Delay::new();
        delay.delay_millis(20);
        reset.set_high();
        delay.delay_millis(120);
        // It never changes again.
        core::mem::forget(reset);
        let wrap = |px: &'static [u16], descriptors| {
            let bytes = unsafe { core::slice::from_raw_parts_mut(px.as_ptr().cast_mut().cast::<u8>(), px.len() * 2) };
            DmaTxBuf::new(descriptors, unsafe { DmaAlignedMut::new_unchecked(bytes) }).unwrap()
        };
        let first = wrap(tiles[0], esp_hal::dma_descriptors_impl!(TILE_PX * 2, 4092));
        let second = wrap(tiles[1], esp_hal::dma_descriptors_impl!(TILE_PX * 2, 4092));
        let mut p = Panel { state: State::Idle(bus, first), spare: Some(second), resting: 0 };
        p.command(SOFT_RESET, &[0]);
        delay.delay_millis(120);
        p.command(PIXELS, &[0x55]);
        for (command, with) in SETUP {
            p.command(*command, with);
        }
        p.command(INVERT, &[0]);
        p.command(WAKE, &[0]);
        delay.delay_millis(120);
        p.command(ON, &[0]);
        // The glass sits the other way up from the panel: mirrored both ways.
        p.command(ORIENTATION, &[0xc0]);
        timer.set_interrupt_handler(beat);
        timer.listen();
        timer.schedule(Duration::from_micros(200)).unwrap();
        critical_section::with(|cs| PANEL.borrow_ref_mut(cs).replace((p, timer)));
    }

    fn command(&mut self, command: u8, with: &[u8]) {
        self.wait();
        let State::Idle(bus, _) = &mut self.state else { return };
        let address = Address::_24Bit((command as u32) << 8, DataMode::Single);
        let with = if with.is_empty() { &[0][..] } else { with };
        let done = bus.half_duplex_write(DataMode::Single, Command::_8Bit(0x02, DataMode::Single), address, 0, with);
        if let Err(e) = done {
            esp_println::println!("panel command {command:#x}: {e:?}");
        }
    }

    fn rest(&mut self, lines: u8) {
        // Timing can only be changed while it's unlocked.
        for (command, with) in [(0xf0, 1), (0xf1, 1), (REST, lines), (0xf1, 0x10), (0xf0, 0)] {
            self.command(command, &[with]);
        }
        self.resting = lines;
    }

    /// Keeps the panel's refresh in step with ours. Returns how many
    /// microseconds it is until it has to do that again.
    ///
    /// There's no wire that says when a refresh begins. But the panel reads how
    /// long to rest right then. If that's a bit too long just before our frame
    /// starts, and a bit too short just after, a refresh that comes early makes
    /// the next one later and the other way round, until they start together.
    fn keep_time(&mut self) -> u64 {
        const HALF: u64 = FRAME_US / 2;
        let now = now_us() % FRAME_US;
        let lines = if now < HALF { SHORT } else { LONG };
        if self.resting != lines {
            if !self.sent() {
                // After the tile that's on its way.
                return 200;
            }
            self.rest(lines);
        }
        if now < HALF { HALF - now } else { FRAME_US - now }
    }

    fn sent(&self) -> bool {
        if let State::Sending(transfer) = &self.state { transfer.is_done() } else { true }
    }

    fn wait(&mut self) {
        self.state = match core::mem::replace(&mut self.state, State::Moving) {
            State::Sending(transfer) => {
                let (bus, buffer) = transfer.wait();
                State::Idle(bus, buffer)
            }
            other => other,
        };
    }

    fn send(&mut self, px: &[u16], r: Rect) {
        self.wait();
        self.keep_time();
        let range = |a: i32, b: i32| [(a >> 8) as u8, a as u8, ((b - 1) >> 8) as u8, (b - 1) as u8];
        self.command(COLUMNS, &range(r.x0, r.x1));
        self.command(ROWS, &range(r.y0, r.y1));
        let State::Idle(bus, idle) = core::mem::replace(&mut self.state, State::Moving) else { return };
        let other = self.spare.take().unwrap();
        let (mut buffer, spare) = if idle.as_slice().as_ptr() == px.as_ptr().cast() { (idle, other) } else { (other, idle) };
        self.spare = Some(spare);
        let bytes = r.area() as usize * 2;
        buffer.set_length(bytes);
        let address = Address::_24Bit((WRITE as u32) << 8, DataMode::Single);
        let pixels = Command::_8Bit(0x32, DataMode::Single);
        self.state = match bus.half_duplex_write_buffer(DataMode::Quad, pixels, address, 0, bytes, buffer) {
            Ok(transfer) => State::Sending(transfer),
            Err((e, bus, buffer)) => {
                esp_println::println!("panel tile: {e:?}");
                State::Idle(bus, buffer)
            }
        };
    }
}
