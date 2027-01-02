//! The interface, for as long as the knob is on.

use esp_hal::ledc::channel::ChannelIFace;
use esp_hal::time::Instant;
use esp_hal::timer::{OneShotTimer, PeriodicTimer};
use esp_hal::timer::timg::TimerGroup;
use esp_println::println;
use house::link::Front;
use knob::panel::{self, FRAME_US, Panel, now_us};
use knob::screen::{draw, lamp, too_late, turn};
use shell::knob::Knob;
use shell::{Event, Input, Modules};

use crate::cable::{Cable, Command};
use crate::hand::{self, Skin};

/// How often it looks after things when nothing moves.
const IDLE_US: u64 = 100_000;

/// Too much for the stack, so it starts out where it stays.
static mut KNOB: Knob<Front> = Knob::new(Front::new());

/// What it needs of the board.
pub struct Parts {
    pub light: knob::Light<'static>,
    pub screen: knob::Screen<'static>,
    pub ring: knob::Ring<'static>,
    pub skin: knob::Skin<'static>,
    pub cable: knob::Cable<'static>,
    pub timers: knob::Timers<'static>,
}

fn now_ms() -> u32 {
    (now_us() / 1000) as u32
}

fn picture(knob: &mut Knob<Front>, cable: &mut Cable) {
    // It draws faster than the cable takes it, so a tile might still be leaving.
    panel::finish();
    knob.engine.invalidate();
    for i in 0..knob.frame(now_ms()) {
        let rect = knob.render(i);
        cable.send(rect, knob.buffer(i));
    }
    println!("whole picture");
    // The screen has it already, but the renderer can't know.
    knob.engine.invalidate();
}

/// `alone` is whether it has restarted to update itself with nobody there, and
/// whether that worked.
pub fn run(p: Parts, modules: Modules, alone: Option<bool>) -> ! {
    // Dark until there's something to see.
    let light = lamp(p.light);
    let timers = TimerGroup::new(p.timers.group);
    // SAFETY: `draw` keeps to the order that `shell::knob` gives.
    unsafe {
        let tiles = [0, 1].map(|i| (*&raw const KNOB).buffer(i));
        Panel::start(p.screen, tiles, OneShotTimer::new(timers.timer1));
    }
    hand::watch_ring(p.ring, PeriodicTimer::new(timers.timer0));
    let mut skin = Skin::new(p.skin);
    let mut cable = Cable::new(p.cable);
    // SAFETY: only this function has it, apart from the tile buffers above.
    let knob = unsafe { &mut *&raw mut KNOB };
    knob.shell.set_modules(modules);
    if let Some(updated) = alone {
        knob.shell.event(Event::Alone { updated });
    } else {
        knob.shell.boot();
    }
    let first = draw(knob, 0);
    println!("first frame: {} us, {} of it drawing", first.us, first.cpu_us);
    light.set_duty(knob.shell.light()).unwrap();
    let mut finger = None;
    let (mut drawn, mut late, mut torn, mut worst, mut said) = (0u32, 0u32, 0u32, 0u32, Instant::now());
    let (mut last, mut last_turn, mut asked) = (Instant::now(), turn(), false);
    let mut lit = knob.shell.light();
    loop {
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
        let touch = skin.touch();
        let turned = hand::turned();
        let news = touch != finger || turned != 0;
        let moving = asked || news || knob.busy() || finger.is_some();
        if turn() == last_turn || too_late() || !moving && last.elapsed().as_micros() < IDLE_US {
            // What was turned meanwhile still counts.
            hand::put_back(turned);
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
        let frame = draw(knob, now_ms());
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
