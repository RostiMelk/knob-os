#[allow(dead_code)]
mod common;

use common::Household;
use embassy_futures::block_on;
use embassy_futures::select::select;
use embassy_time::Timer;
use house::departures::Board;
use house::lights::Door;
use house::link::{Front, Latest, News, Want, tell};
use house::my_knob::{MyKnob, run};
use house::pages::{Reply, Request};
use house::photo::Studio;
use house::place::Town;
use house::spotify::Desk;
use shell::knob::Host;
use shell::{Action, Event, Module, Power, Modules, Order, Preferences, Shell, Watch};

const US: std::net::Ipv4Addr = std::net::Ipv4Addr::new(10, 0, 0, 200);

#[derive(Default)]
struct Parts(Desk, Board, Door, Studio, Town);

impl Parts {
    fn with(&self, ids: &str) -> MyKnob<'_> {
        MyKnob { modules: Modules::from_ids(ids), name: "knob-1234.local", spotify: &self.0, stops: &self.1, lights: &self.2, photo: &self.3, place: &self.4 }
    }
}

fn ask(knob: &MyKnob, method: &str, path: &str, body: &str) -> Reply {
    knob.answer(&Request { method, path, query: "", body, bytes: body.as_bytes(), from: 0 }, US)
}

fn see(knob: &MyKnob, path: &str) -> String {
    let Reply::Page(page) = ask(knob, "GET", path, "") else { panic!("{path} is no page") };
    page.into()
}

#[test]
fn every_part_is_reached_from_it_and_leads_back() {
    let parts = Parts::default();
    let all = parts.with("spotify,podcasts,lights,departures");
    let page = see(&all, "/");
    let links: Vec<_> = page.split("<a class=\"").skip(1).map(|l| l.split('"').nth(2).unwrap()).collect();
    assert_eq!(links, ["/photo", "/place", "/spotify", "/lights", "/stops", "/software"]);
    for link in links {
        assert!(see(&all, link).contains("href=\"/\""), "{link} is a dead end");
    }
    // Nobody has to set up what isn't there.
    let some = see(&parts.with("radio,podcasts"), "/");
    assert!(some.contains("href=\"/spotify\"") && some.contains("Podcasts") && !some.contains("href=\"/lights\""));
}

#[test]
fn it_says_how_things_are() {
    let parts = Parts::default();
    let knob = parts.with("departures");
    ask(&knob, "POST", "/stops", "id=NSR%3AStopPlace%3A1&name=Torget+%3Cb%3E");
    ask(&knob, "POST", "/place", "name=Bergen&zone=Europe%2FOslo&north=60.39&east=5.32");
    let page = see(&knob, "/");
    assert!(page.contains("Torget &lt;b&gt;") && page.contains("Bergen"));
    assert!(page.contains("value=\"Quarters\"") && !page.contains("value=\"Photo\""), "there's no photo to show");
}

/// All in one test, as there's one line between the interface and the rest.
#[test]
fn what_is_set_on_a_phone_is_set_on_the_knob() {
    let parts = Parts::default();
    let knob = parts.with("radio,sonos");
    let mut shell = Box::new(Shell::new(Modules::from_ids("radio,sonos")));
    let mut front = Front::new();
    let theirs = Preferences { minutes: 12, app: Some(Module::Radio), ..Preferences::DEFAULT };
    block_on(async {
        tell(Event::Preferences(theirs)).await;
        tell(News::Rooms(vec!["Attic".into(), "Kitchen & hall".into()], 1)).await;
        tell(Event::Home(Some(0))).await;
        tell(News::Wifi { name: "Home".into(), bars: 3 }).await;
    });
    front.tick(&mut shell, 0);
    assert!(see(&knob, "/").contains("<option value=\"0\" selected>Attic</option><option value=\"1\">Kitchen &amp; hall</option>"));

    for body in ["light=35", "calm=1", "updates=0", "watch=Contour", "rest=300", "room=1"] {
        assert_eq!(ask(&knob, "POST", "/", body), Reply::Json("{}".into()), "{body}");
        front.tick(&mut shell, 16);
    }
    let wanted = Preferences { light: 35, calm: true, updates: false, watch: Watch::Contour, rest: 300, ..theirs };
    assert_eq!((shell.services.preferences, shell.services.playback.home), (wanted, Some(1)));
    assert_eq!(block_on(house::link::ordered()), Order::Room(1));
    assert_eq!(shell.services.take_action(), None::<Action>);
    // It also says so to the next phone, and is kept.
    let page = see(&knob, "/");
    for part in ["value=\"35\"", "value=\"Contour\" checked", "value=\"300\" selected", "role=\"switch\" class=\"switch\" name=\"calm\" checked", "Home</span>"] {
        assert!(page.contains(part), "{part}");
    }
    assert_eq!(block_on(house::link::preferred()), wanted);

    for odd in ["", "light=0", "light=200", "rest=1", "watch=Photo", "watch=x", "room=", "name=x"] {
        assert!(matches!(ask(&knob, "POST", "/", odd), Reply::Bad(_)), "{odd}");
    }

    // A new version is offered there too, and it's only installed from there.
    assert!(see(&knob, "/").contains(shell::VERSION));
    assert!(matches!(ask(&knob, "POST", "/software", ""), Reply::Bad(_)));
    block_on(tell(News::Latest(Latest { version: "99.0.0".into(), notes: vec!["Dogs & cats".into()], skipped: vec![("98.0.0".into(), vec!["Mice".into()])] })));
    front.tick(&mut shell, 48);
    assert!(see(&knob, "/").contains("99.0.0 is ready"));
    let page = see(&knob, "/software");
    assert!(page.contains("<li>Dogs &amp; cats</li>") && page.contains("class=\"main\"  >"));
    assert!(page.contains("New in 98.0.0</h2><ul class=\"rows notes\"><li>Mice</li>"));
    // Not on a battery that's nearly empty.
    block_on(tell(Event::Power(Power::Battery(12))));
    let page = see(&knob, "/software");
    assert!(page.contains("at least 30%") && page.contains("class=\"main\"  disabled>"));
    assert!(matches!(ask(&knob, "POST", "/software", ""), Reply::Bad(_)));
    block_on(tell(Event::Power(Power::Cable)));
    assert_eq!(ask(&knob, "POST", "/software", ""), Reply::Json("{}".into()));
    let so_far = || knob.answer(&Request { method: "GET", path: "/software", query: "so-far", body: "", bytes: &[], from: 0 }, US);
    assert_eq!(so_far(), Reply::Json("{\"part\":null,\"newer\":\"99.0.0\",\"short\":false}".into()));
    front.tick(&mut shell, 64);
    assert_eq!((shell.front(), shell.services.system.progress), (Module::Settings, Some(0)));
    house::link::mention(Event::Updating(40));
    assert_eq!(so_far(), Reply::Json("{\"part\":40,\"newer\":\"99.0.0\",\"short\":false}".into()));
    // Opening the page has the knob look for one first.
    assert_eq!([(); 2].map(|_| block_on(house::link::wanted())), [Want::Look, Want::Update]);

    // Codes lead to it.
    let home = Household::usual();
    block_on(select(run(&home), Timer::after_millis(50)));
    front.tick(&mut shell, 32);
    let codes = shell.services.codes.expect("there's a network");
    assert!(codes.all.side > 20 && codes.all.rows != codes.photo.rows);
}
