#[allow(dead_code)]
mod common;

use common::Notes;
use house::preferences::{read, save};
use house::{Key, Memory};
use shell::alarms::{Alarm, Days};
use shell::{Module, Preferences, Watch, lineup};
use shell::assets::STATIONS;

#[test]
fn what_they_like_outlives_a_restart() {
    let memory = Notes::default();
    assert_eq!(read(&memory, STATIONS), Preferences::DEFAULT);
    let alarms = [Some(Alarm { minute: 0, days: Days::ONCE, on: false }), Some(Alarm { minute: 1435, days: Days::WEEKENDS, on: true }), None, None];
    let theirs = Preferences { light: 35, calm: true, updates: false, watch: Watch::Contour, rest: 300, app: Some(Module::Spotify), home: false, order: lineup("timer,radio"), station: 7, minutes: 12, alarms, best: 73 };
    save(&memory, theirs, STATIONS);
    assert_eq!(read(&memory, STATIONS), theirs);
}

#[test]
fn a_screen_never_starts_black() {
    let memory = Notes::default();
    for broken in ["0", "", "250", "bright"] {
        memory.set(Key::Light, broken);
        assert_eq!(read(&memory, STATIONS).light, Preferences::DEFAULT.light);
    }
}

#[test]
fn the_clock_never_comes_up_at_once() {
    let memory = Notes::default();
    for broken in ["0", "", "61", "soon"] {
        memory.set(Key::Rest, broken);
        assert_eq!(read(&memory, STATIONS).rest, 60);
    }
}
