#[allow(dead_code)]
mod common;

use common::Notes;
use house::preferences::{read, save};
use house::Memory;
use shell::Module;
use shell::services::Preferences;

#[test]
fn what_they_like_outlives_a_restart() {
    let memory = Notes::default();
    assert_eq!(read(&memory), Preferences::DEFAULT);
    let theirs = Preferences { light: 35, calm: true, app: Some(Module::Spotify), station: 7, minutes: 12 };
    save(&memory, theirs);
    assert_eq!(read(&memory), theirs);
}

#[test]
fn a_screen_never_starts_black() {
    let memory = Notes::default();
    for broken in ["0", "", "250", "bright"] {
        memory.set("light", broken);
        assert_eq!(read(&memory).light, Preferences::DEFAULT.light);
    }
}
