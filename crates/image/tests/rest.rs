//! With nothing going on the chip can sleep, and what does go on draws little.

use std::ops::Range;

use demo::Data;
use shell::{Event, Input, Module, Modules, Power, State};

struct Seen {
    /// Frames that ask for another right away.
    busy: u32,
    tiles: usize,
    plays: bool,
}

/// Ten seconds, after things have settled.
fn ten_seconds(app: Module, data: Data, first: &[Input]) -> Seen {
    seen(app, data, first, Power::Cable, 275..900)
}

fn seen(app: Module, data: Data, first: &[Input], power: Power, when: Range<u32>) -> Seen {
    let mut k = Box::new(image::knob());
    k.host.start(&mut k.shell, data, Modules::ALL, false, Some(app));
    k.shell.event(Event::Power(power));
    let (mut busy, mut tiles) = (0, 0);
    for f in 0..when.end {
        for i in first.iter().filter(|_| f == 60) {
            k.shell.input(*i);
        }
        let n = k.frame(f * 16);
        (0..n).for_each(|i| _ = k.render(i));
        if when.contains(&f) {
            busy += k.busy() as u32;
            tiles += n;
        }
    }
    Seen { busy, tiles, plays: k.shell.services.playback.state == State::Playing }
}

const TAP: [Input; 2] = [Input::Down { x: 180, y: 180 }, Input::Up];

#[test]
fn it_rests_when_nothing_happens() {
    for app in [Module::Radio, Module::Timer, Module::Settings] {
        for data in [Data::Normal, Data::Crowded, Data::Empty] {
            let seen = ten_seconds(app, data, &[]);
            assert_eq!((seen.busy, seen.tiles), (0, 0), "{app:?}, {data:?}");
        }
    }
}

/// There's a clock to see by then, whose second hand moves on.
#[test]
fn what_plays_lets_it_sleep_on_its_battery() {
    for (app, first) in [(Module::Radio, &TAP[..]), (Module::Spotify, &[])] {
        let seen = seen(app, Data::Normal, first, Power::Battery(70), 6000..6600);
        assert!(seen.plays && seen.busy < 200, "{app:?}: {} of 600 frames", seen.busy);
    }
}

#[test]
fn a_running_timer_rests_between_its_steps() {
    let Seen { busy, tiles, .. } = ten_seconds(Module::Timer, Data::Normal, &TAP);
    assert!(busy < 60, "{busy} of 625 frames");
    assert!((10..=60).contains(&tiles), "{tiles} tiles");
}
