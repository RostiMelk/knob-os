#![cfg_attr(target_arch = "xtensa", no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "alone"), feature(asm_experimental_arch))]
//! The same few functions everywhere. A frame goes:
//!
//! ```text
//! n = knob_frame(ms)
//! for i in 0..n: knob_render(i) into knob_buffer(i & 1), start DMA
//! ```
//!
//! where drawing tile `i` has to wait for tile `i - 2` to leave its buffer.
//! Call from one task only.

pub mod scenarios;

use core::cell::UnsafeCell;

use demo::Home;
use gfx::engine::{Engine, TILE_PX};
use gfx::{H, Rect, W};
pub use shell::Modules;
use shell::{Haptic, Input, Module, Shell};

/// DMA needs the buffers aligned, and so do vector stores.
#[repr(C, align(64))]
struct Buffer([u16; TILE_PX]);

/// Whoever answers the shell's `Action`s.
pub trait Host {
    /// Called before every `Shell::tick`. Says whether something is under way.
    fn tick(&mut self, shell: &mut Shell, now: u32) -> bool;

    /// What the motor should do.
    fn haptic(&mut self) -> Option<Haptic>;

    /// The scripted home, for the scenarios.
    fn pretend(&mut self) -> &mut Home;
}

impl Host for Home {
    fn tick(&mut self, shell: &mut Shell, now: u32) -> bool {
        Home::tick(self, shell, now)
    }

    fn haptic(&mut self) -> Option<Haptic> {
        self.haptic.take()
    }

    fn pretend(&mut self) -> &mut Home {
        self
    }
}

pub struct Knob<H = Home> {
    pub engine: Engine,
    pub shell: Shell,
    pub home: H,
    buffers: [Buffer; 2],
    rect: Rect,
    busy: bool,
}

impl Knob {
    pub const fn new() -> Knob {
        Knob::with(Home::new())
    }
}

impl<H> Knob<H> {
    pub const fn with(home: H) -> Knob<H> {
        Knob {
            engine: Engine::new(),
            shell: Shell::new(Modules::ALL),
            home,
            buffers: [const { Buffer([0; TILE_PX]) }; 2],
            rect: Rect::EMPTY,
            busy: false,
        }
    }
}

impl<H: Host> Knob<H> {
    pub fn frame(&mut self, now: u32) -> usize {
        self.busy = self.home.tick(&mut self.shell, now);
        self.shell.glass = self.engine.glass_ready();
        self.busy |= self.shell.tick(now);
        self.shell.draw(self.engine.begin());
        let tiles = self.engine.plan(&mut self.buffers[0].0).len();
        self.busy |= self.engine.unfinished();
        tiles
    }

    /// Whether the next frame can differ from this one without new input.
    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn render(&mut self, i: usize) -> Rect {
        self.rect = self.engine.render(i, &mut self.buffers[i & 1].0);
        self.rect
    }

    pub fn buffer(&self, i: usize) -> &[u16] {
        &self.buffers[i & 1].0
    }

    pub fn input(&mut self, kind: u32, a: i32, b: i32) {
        self.shell.input(match kind {
            0 => Input::Turn(a),
            1 => Input::Down { x: a, y: b },
            2 => Input::Move { x: a, y: b },
            _ => Input::Up,
        });
    }

    /// Jumps straight to an app, with something for it to show.
    pub fn open(&mut self, app: usize) {
        let app = Module::ALL[app % Module::ALL.len()];
        if app == Module::Spotify && self.home.pretend().signed_in() {
            self.home.pretend().play_song(&mut self.shell);
        }
        self.shell.open(app);
    }
}

impl Default for Knob {
    fn default() -> Self {
        Knob::new()
    }
}

struct Global(UnsafeCell<Knob>);
// One task owns it; see the module docs.
unsafe impl Sync for Global {}

static KNOB: Global = Global(UnsafeCell::new(Knob::new()));

fn knob() -> &'static mut Knob {
    unsafe { &mut *KNOB.0.get() }
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_frame(now: u32) -> usize {
    knob().frame(now)
}

/// Draws a tile and returns its box: x0, y0, x1, y1.
#[unsafe(no_mangle)]
pub extern "C" fn knob_render(i: usize) -> *const i32 {
    let k = knob();
    k.render(i);
    (&raw const k.rect).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_buffer(i: usize) -> *const u16 {
    knob().buffer(i).as_ptr()
}

/// 0 turn (detents), 1 finger down, 2 finger moved (x, y), 3 finger up.
#[unsafe(no_mangle)]
pub extern "C" fn knob_input(kind: u32, a: i32, b: i32) {
    knob().input(kind, a, b)
}

/// Whether the next frame can differ from this one without new input.
#[unsafe(no_mangle)]
pub extern "C" fn knob_busy() -> bool {
    knob().busy
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_open(app: usize) {
    knob().open(app)
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_modules(bits: u32) {
    knob().shell.set_modules(Modules::from_bits(bits))
}

/// What the pretend home has: see `demo::Data`. Call before the first frame.
#[unsafe(no_mangle)]
pub extern "C" fn knob_data(kind: u32) {
    knob().home.use_data(kind)
}

/// Reduced motion.
#[unsafe(no_mangle)]
pub extern "C" fn knob_calm(on: bool) {
    knob().shell.services.preferences.calm = on
}

/// The app in front, by its place in `Module::ALL`.
#[unsafe(no_mangle)]
pub extern "C" fn knob_front() -> usize {
    knob().shell.front() as usize
}

/// What's on top: see `shell::View`.
#[unsafe(no_mangle)]
pub extern "C" fn knob_view() -> u32 {
    knob().shell.view() as u32
}

/// Sends the whole screen next frame, for a panel that was just switched on.
#[unsafe(no_mangle)]
pub extern "C" fn knob_invalidate() {
    knob().engine.invalidate()
}

/// The whole screen as a scenario leaves it after `ms`, or null if there's none
/// called that. The name goes in `knob_buffer(0)`. Call it on a fresh knob.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_scene(name: usize, ms: u32) -> *const u16 {
    const STEP: usize = 16;
    static mut SCREEN: [u16; (W * H) as usize] = [0; (W * H) as usize];

    let k = knob();
    let name = unsafe { core::slice::from_raw_parts(k.buffer(0).as_ptr().cast::<u8>(), name) };
    let Some(scene) = scenarios::SCENARIOS.iter().find(|s| s.name.as_bytes() == name) else {
        return core::ptr::null();
    };
    let screen = unsafe { &mut *(&raw mut SCREEN) };
    scene.start(k);
    let mut next = 0;
    for now in (0..=ms).step_by(STEP) {
        scene.play(now, &mut next, |(kind, a, b)| k.input(kind, a, b));
        for i in 0..k.frame(scene.clock(now)) {
            let r = k.render(i);
            for (y, row) in (r.y0..r.y1).zip(k.buffer(i).chunks(r.w() as usize)) {
                screen[(y * W + r.x0) as usize..][..row.len()].copy_from_slice(row);
            }
        }
    }
    screen.as_ptr()
}

pub const SCREEN: (i32, i32) = (W, H);

#[cfg(all(target_arch = "xtensa", feature = "alone"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { core::arch::asm!("ill") };
    #[allow(clippy::empty_loop)]
    loop {}
}
