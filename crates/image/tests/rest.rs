//! With nothing going on the chip can sleep, and what does go on draws little.

use image::Knob;

/// Frames that ask for another right away, and tiles drawn, in ten seconds
/// after things have settled.
fn ten_seconds(app: usize, data: u32, first: &[(u32, i32, i32)]) -> (u32, usize) {
    let mut k = Box::new(Knob::new());
    k.home.use_data(data);
    k.open(app);
    let (mut busy, mut tiles) = (0, 0);
    for f in 0..900 {
        for i in first.iter().filter(|_| f == 60) {
            k.input(i.0, i.1, i.2);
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

const TAP: [(u32, i32, i32); 2] = [(1, 180, 180), (3, 0, 0)];

#[test]
fn it_rests_when_nothing_happens() {
    // Radio, Timer and Settings.
    for app in [0, 3, 5] {
        for data in 0..3 {
            assert_eq!(ten_seconds(app, data, &[]), (0, 0), "app {app}, home {data}");
        }
    }
}

#[test]
fn what_plays_leaves_it_at_rest() {
    assert_eq!(ten_seconds(0, 0, &TAP), (0, 0), "a station");
    assert_eq!(ten_seconds(2, 0, &[]), (0, 0), "a song");
}

#[test]
fn a_running_timer_rests_between_its_steps() {
    let (busy, tiles) = ten_seconds(3, 0, &TAP);
    assert!(busy < 60, "{busy} of 625 frames");
    assert!(tiles <= 60, "{tiles} tiles");
}
