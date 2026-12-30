#[allow(dead_code)]
mod common;

use common::Notes;
use embassy_futures::block_on;
use house::pages::{Reply, Request};
use house::place::{PAGE, Place, Town};
use house::{Key, Memory};

const BERGEN: &str = "name=Bergen+%3Cb%3E&zone=Europe%2FOslo&north=60.39&east=5.32";

fn ask(town: &Town, method: &str, body: &str) -> Reply {
    town.answer(&Request { method, path: PAGE, query: "", body, bytes: body.as_bytes(), from: 0 })
}

#[test]
fn it_is_the_city_of_the_zone_until_someone_says_better() {
    let (notes, town) = (Notes::default(), Town::new());
    assert_eq!(Place::read(&notes).name, "Oslo");
    notes.set(Key::Zone, "America/New_York");
    let place = Place::read(&notes);
    assert_eq!((place.name.as_str(), place.at.0 as i32, place.at.1 as i32), ("New York", 40, -74));

    assert_eq!(ask(&town, "POST", BERGEN), Reply::See(PAGE.into()));
    block_on(town.moved()).save(&notes);
    let place = Place::read(&notes);
    assert_eq!((place.name.as_str(), place.at), ("Bergen <b>", (60.39, 5.32)));
    assert_eq!(notes.get(Key::Zone).as_deref(), Some("Europe/Oslo"));
    let Reply::Page(page) = ask(&town, "GET", "") else { panic!() };
    assert!(page.contains("in Bergen &lt;b&gt;."));

    // They moved, and set up Wi-Fi there.
    notes.set(Key::Zone, "Europe/London");
    assert_eq!(Place::read(&notes).name, "London");
}

#[test]
fn a_place_that_can_not_be_is_refused() {
    let town = Town::new();
    for (from, to) in [("Oslo", "Atlantis"), ("60.39", "91"), ("5.32", "NaN"), ("5.32", ""), ("Bergen+%3Cb%3E", "+")] {
        assert!(matches!(ask(&town, "POST", &BERGEN.replacen(from, to, 1)), Reply::Bad(_)), "{to}");
    }
}
