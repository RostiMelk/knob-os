//! With nothing going on the chip can sleep, and what does go on draws little.

use demo::Data;
use shell::{Input, Module, Modules};

/// Frames that ask for another right away, and tiles drawn, in ten seconds
/// after things have settled.
fn ten_seconds(app: Module, data: Data, first: &[Input]) -> (u32, usize) {
    let mut k = Box::new(image::knob());
    k.host.start(&mut k.shell, data, Modules::ALL, false, Some(app));
    let (mut busy, mut tiles) = (0, 0);
    for f in 0..900 {
        for i in first.iter().filter(|_| f == 60) {
            k.shell.input(*i);
        }
        let n = k.frame(f * 16);
        (0..n).for_each(|i| _ = k.render(i));
        if f >= 275 {
            busy += k.busy() as u32;
            tiles += n;
        }
    }
    (busy, tiles)
}

const TAP: [Input; 2] = [Input::Down { x: 180, y: 180 }, Input::Up];

#[test]
fn it_rests_when_nothing_happens() {
    for app in [Module::Radio, Module::Timer, Module::Settings] {
        for data in [Data::Normal, Data::Crowded, Data::Empty] {
            assert_eq!(ten_seconds(app, data, &[]), (0, 0), "{app:?}, {data:?}");
        }
    }
}

#[test]
fn what_plays_leaves_it_at_rest() {
    assert_eq!(ten_seconds(Module::Radio, Data::Normal, &TAP), (0, 0), "a station");
    assert_eq!(ten_seconds(Module::Spotify, Data::Normal, &[]), (0, 0), "a song");
}

#[test]
fn a_running_timer_rests_between_its_steps() {
    let (busy, tiles) = ten_seconds(Module::Timer, Data::Normal, &TAP);
    assert!(busy < 60, "{busy} of 625 frames");
    assert!(tiles <= 60, "{tiles} tiles");
}
