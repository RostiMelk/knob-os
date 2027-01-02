#![cfg_attr(target_arch = "xtensa", no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "alone"), feature(asm_experimental_arch))]
//! The interface in the pretend home, behind a C interface: for the simulator's
//! chip and the browser. Call from one task only, and `knob_start` first.

pub mod scenarios;
pub mod timing;

use core::cell::UnsafeCell;

use demo::{Data, Home};
use gfx::Rect;
use shell::{Input, Module, Modules};

pub type Knob = shell::knob::Knob<Home>;

pub const fn knob() -> Knob {
    Knob::new(Home::new())
}

struct Global(UnsafeCell<(Knob, Rect)>);
// One task owns it; see the module docs.
unsafe impl Sync for Global {}

static KNOB: Global = Global(UnsafeCell::new((knob(), Rect::EMPTY)));

fn it() -> &'static mut Knob {
    unsafe { &mut (*KNOB.0.get()).0 }
}

/// By their places in `Data::ALL` and `Module::ALL`, the apps with a bit for
/// each. `calm` is reduced motion. An app that isn't there is the first one.
#[unsafe(no_mangle)]
pub extern "C" fn knob_start(data: usize, apps: u32, calm: bool, app: usize) {
    let k = it();
    k.host.start(&mut k.shell, Data::ALL[data], Modules::from_bits(apps), calm, Module::ALL.get(app).copied());
}

/// Where the simulator puts the cups of the coffee app: outside of the chip, as
/// on a knob.
#[cfg(target_arch = "xtensa")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_cups() -> usize {
    const AT: usize = 0x3c60_0000;
    // SAFETY: there's memory there that nothing else is in.
    shell::assets::cups_at(unsafe { &mut *core::ptr::with_exposed_provenance_mut(AT) });
    AT
}

/// Returns how many tiles there are to render.
#[unsafe(no_mangle)]
pub extern "C" fn knob_frame(now: u32) -> usize {
    it().frame(now)
}

/// Draws a tile and returns its box: x0, y0, x1, y1.
#[unsafe(no_mangle)]
pub extern "C" fn knob_render(i: usize) -> *const i32 {
    let rect = unsafe { &mut (*KNOB.0.get()).1 };
    *rect = it().render(i);
    (&raw const *rect).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_buffer(i: usize) -> *const u16 {
    it().buffer(i).as_ptr()
}

/// In detents, clockwise.
#[unsafe(no_mangle)]
pub extern "C" fn knob_turn(by: i32) {
    it().shell.input(Input::Turn(by))
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_down(x: i32, y: i32) {
    it().shell.input(Input::Down { x, y })
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_move(x: i32, y: i32) {
    it().shell.input(Input::Move { x, y })
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_up() {
    it().shell.input(Input::Up)
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_install(apps: u32) {
    it().shell.set_modules(Modules::from_bits(apps))
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_open(app: usize) {
    let k = it();
    k.host.open(&mut k.shell, Module::ALL[app]);
}

#[unsafe(no_mangle)]
pub extern "C" fn knob_calm(on: bool) {
    it().shell.services.preferences.calm = on
}

/// Where a list of stations goes, as `shell::stations` reads it.
#[cfg(target_arch = "wasm32")]
static mut LIST: Aligned = Aligned([0xff; LIST_LENGTH]);
#[cfg(target_arch = "wasm32")]
const LIST_LENGTH: usize = shell::stations::LINES + shell::stations::MOST_STATIONS * shell::stations::LOGO;
#[cfg(target_arch = "wasm32")]
#[repr(align(4))]
struct Aligned([u8; LIST_LENGTH]);

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_list() -> *mut u8 {
    (&raw mut LIST).cast()
}

/// Has the radio play what's in there from now on.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_stations() {
    use shell::stations::{MOST_STATIONS, read};
    static mut ROOM: [shell::Station; MOST_STATIONS] = [shell::assets::STATIONS[0]; MOST_STATIONS];
    // SAFETY: nothing is drawn while this runs, and the interface forgets the
    // old ones right here.
    let all = unsafe { read(&(*&raw const LIST).0, &mut *&raw mut ROOM) };
    it().shell.event(shell::Event::Stations(all));
}

/// By its place in `Module::ALL`.
#[unsafe(no_mangle)]
pub extern "C" fn knob_front() -> usize {
    it().shell.front() as usize
}

/// By its place in `View::ALL`.
#[unsafe(no_mangle)]
pub extern "C" fn knob_view() -> usize {
    it().shell.view() as usize
}

/// The scenario that's on, and how far it is through its `input`.
#[cfg(target_arch = "wasm32")]
static mut PLAYING: (Option<&scenarios::Scenario>, usize) = (None, 0);

/// The whole screen as a scenario leaves it after `ms`, or null if there's none
/// called that. The name goes in `knob_buffer(0)`. Call it on a fresh knob.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_scene(name: usize, ms: u32) -> *const u16 {
    use gfx::{H, W};
    static mut SCREEN: [u16; (W * H) as usize] = [0; (W * H) as usize];

    let k = it();
    let name = unsafe { core::slice::from_raw_parts(k.buffer(0).as_ptr().cast::<u8>(), name) };
    let Some(scene) = scenarios::SCENARIOS.iter().find(|s| s.name.as_bytes() == name) else {
        return core::ptr::null();
    };
    let screen = unsafe { &mut *(&raw mut SCREEN) };
    scene.start(k);
    // The page says which one it is, however long someone watches.
    k.shell.stay();
    unsafe { PLAYING = (Some(scene), 0) };
    for now in (0..=ms).step_by(scenarios::STEP_MS as usize) {
        for i in 0..knob_play(now, true) {
            let k = it();
            let r = k.render(i);
            for (y, row) in (r.y0..r.y1).zip(k.buffer(i).chunks(r.w() as usize)) {
                screen[(y * W + r.x0) as usize..][..row.len()].copy_from_slice(row);
            }
        }
    }
    screen.as_ptr()
}

/// Goes on with the scenario `knob_scene` started, at a moment in it. Without
/// `hands` nobody touches it from then on.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn knob_play(now: u32, hands: bool) -> usize {
    let k = it();
    let (Some(scene), next) = (unsafe { &mut *(&raw mut PLAYING) }) else { return 0 };
    if hands {
        scene.play(now, next, |input| k.shell.input(input));
    }
    k.frame(scene.clock(now))
}

#[cfg(all(target_arch = "xtensa", feature = "alone"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { core::arch::asm!("ill") };
    #[allow(clippy::empty_loop)]
    loop {}
}

/// For the lists apps ask for once and keep. Nothing is ever given back. Large
/// ones go outside of the chip, as on a knob.
#[cfg(all(target_arch = "xtensa", feature = "alone"))]
mod heap {
    use core::alloc::{GlobalAlloc, Layout};
    use core::cell::UnsafeCell;

    const ROOM: usize = 16 * 1024;
    const LARGE: usize = 4096;
    /// Behind the cups.
    const OUTSIDE: usize = 0x3c68_0000;

    #[repr(align(16))]
    struct Heap(UnsafeCell<([u8; ROOM], usize, usize)>);
    // One task owns it; see the module docs.
    unsafe impl Sync for Heap {}

    #[global_allocator]
    static HEAP: Heap = Heap(UnsafeCell::new(([0; ROOM], 0, OUTSIDE)));

    unsafe impl GlobalAlloc for Heap {
        unsafe fn alloc(&self, what: Layout) -> *mut u8 {
            let (room, used, outside) = unsafe { &mut *self.0.get() };
            if what.size() > LARGE {
                let at = *outside;
                *outside += what.size().next_multiple_of(16);
                return at as *mut u8;
            }
            let from = used.next_multiple_of(what.align().min(16));
            if what.align() > 16 || from + what.size() > ROOM {
                return core::ptr::null_mut();
            }
            *used = from + what.size();
            unsafe { room.as_mut_ptr().add(from) }
        }

        unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
    }
}
