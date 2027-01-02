use shell::alarms::{Alarm, Days};
use shell::assets::STATIONS;
use shell::gfx::list::{Cmd, Shape};
use shell::gfx::{Align, Code, Image, List, Photo, Rect};
use shell::stations::{self, LINES, LOGO, MOST_STATIONS};
use shell::{
    Codes,
    Access, Account, Action, Ask, Clock, Coffee, Colleague, Cover, Departure, Dim, Episode, Event, HOURS, Hour, Input, Lamp, Lamps, Listed, MAX_SONGS, Module, Modules, Network, Office, Order, Own, Playlist, Power, Preferences,
    Progress, Seek, Setback, Shell, Show, Sky, Sound, Source, State, Station, Tally, Token, Unfinished, View, Watch, Weather, first_song,
};

fn hash(words: &str) -> u32 {
    let mut l = Box::new(List::new());
    l.text_at(0, 0, Align::Left, shell::assets::TEXT_16, words, 0, 32);
    let Shape::Text { words, .. } = l.cmds()[0].shape else { unreachable!() };
    words.hash
}

/// Plays input at 60 frames a second.
struct Hand {
    shell: Box<Shell>,
    now: u32,
}

impl Hand {
    fn new(ids: &str) -> Hand {
        let mut h = Hand { shell: Box::new(Shell::new(Modules::from_ids(ids))), now: 0 };
        h.shell.event(Event::Rooms(&["Kitchen", "Office"], 1));
        h.wait(500);
        h
    }

    fn wait(&mut self, ms: u32) {
        for _ in 0..ms.div_ceil(16) {
            self.now += 16;
            self.shell.tick(self.now);
        }
    }

    fn tap(&mut self) {
        self.tap_at(180, 180);
    }

    fn quick_tap_at(&mut self, x: i32, y: i32) {
        self.shell.input(Input::Down { x, y });
        self.wait(60);
        self.shell.input(Input::Up);
    }

    fn tap_at(&mut self, x: i32, y: i32) {
        self.quick_tap_at(x, y);
        self.wait(400);
    }

    /// Where it says that, or panics.
    fn shows(&mut self, words: &str) -> Option<(i32, i32)> {
        let mut l = Box::new(List::new());
        self.shell.draw(&mut l);
        let hash = hash(words);
        let there = |c: &&Cmd| matches!(c.shape, Shape::Text { words, .. } if words.hash == hash);
        let b = l.cmds().iter().find(there)?.bounds;
        Some(((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2))
    }

    fn find(&mut self, words: &str) -> (i32, i32) {
        self.shows(words).unwrap_or_else(|| panic!("{words:?} isn't on the screen"))
    }

    fn tap_on(&mut self, words: &str) {
        let (x, y) = self.find(words);
        self.tap_at(x, y);
    }

    fn drag(&mut self, dx: i32, dy: i32, ms: u32) {
        let steps = (ms / 16) as i32;
        self.shell.input(Input::Down { x: 180, y: 180 });
        for i in 1..=steps {
            self.wait(16);
            self.shell.input(Input::Move { x: 180 + dx * i / steps, y: 180 + dy * i / steps });
        }
        self.shell.input(Input::Up);
        self.wait(600);
    }

    /// From that far down.
    fn drag_from(&mut self, y: i32, dy: i32, ms: u32) {
        let steps = (ms / 16) as i32;
        self.shell.input(Input::Down { x: 180, y });
        for i in 1..=steps {
            self.wait(16);
            self.shell.input(Input::Move { x: 180, y: y + dy * i / steps });
        }
        self.shell.input(Input::Up);
        self.wait(600);
    }

    fn hold(&mut self) {
        self.shell.input(Input::Down { x: 180, y: 180 });
        self.wait(600);
        self.shell.input(Input::Up);
        self.wait(400);
    }

    fn all_apps(&mut self) {
        self.drag(0, -120, 200);
        assert_eq!(self.shell.view(), shell::View::Launcher);
    }

    /// The finger stays down after pulling the app up.
    fn pull_and_turn(&mut self, by: i32) {
        self.shell.input(Input::Down { x: 180, y: 300 });
        for y in (180..300).rev().step_by(10) {
            self.wait(16);
            self.shell.input(Input::Move { x: 180, y });
        }
        self.shell.input(Input::Turn(by));
        self.shell.input(Input::Up);
        self.wait(600);
    }

    fn actions(&mut self) -> Vec<Action> {
        std::iter::from_fn(|| self.shell.services.take_action())
            .filter(|a| !matches!(a, Action::Haptic(_) | Action::Prefer(_) | Action::Newest))
            .collect()
    }
}

#[test]
fn settings_cannot_be_removed() {
    let m = Modules::from_ids("");
    assert_eq!(m.iter().collect::<Vec<_>>(), [Module::Settings]);
}

#[test]
fn ids_this_version_does_not_have_are_skipped() {
    assert_eq!(Modules::from_ids("timer,weather"), Modules::from_ids("timer"));
}

#[test]
fn speakers_work_behind_the_other_apps() {
    let mut h = Hand::new("radio,sonos");
    h.shell.open(Module::Sonos);
    assert_eq!(h.shell.front(), Module::Radio, "it has no screen");
    h.pull_and_turn(1);
    assert_eq!(h.shell.front(), Module::Settings);
    assert_eq!(Modules::from_ids("sonos").first(), Module::Settings);
}

#[test]
fn radio_needs_something_to_play_through() {
    let mut alone = Hand::new("radio");
    assert!(says(&mut alone, "Add a speaker app on the web"));
    alone.tap();
    assert_eq!(alone.actions(), []);
    let mut with = Hand::new("radio,sonos");
    with.tap();
    assert_eq!(with.actions(), [Action::Speakers(Order::PlayStation(0))]);
}

#[test]
fn pull_turn_and_let_go_opens_the_next_app() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.pull_and_turn(2);
    assert_eq!(h.shell.front(), Module::Timer);
    h.pull_and_turn(-1);
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn removing_the_app_in_front_leaves_it() {
    let mut h = Hand::new("radio,timer");
    h.shell.open(Module::Timer);
    h.shell.set_modules(Modules::from_ids("radio"));
    assert_eq!(h.shell.front(), Module::Radio);
}

#[test]
fn a_swipe_up_opens_all_apps_from_every_app_and_a_nudge_does_not() {
    let after = |app, dy, ms| {
        let mut h = Hand::new("radio,sonos,spotify,podcasts,ambiance,timer,alarm,departures,lights,slip,coffee,assistant");
        h.shell.open(app);
        h.wait(300);
        h.drag_from(330, dy, ms);
        assert_eq!(h.shell.front(), app);
        h.shell.view()
    };
    // From the assistant it goes back to what that came up over.
    for app in Modules::ALL.shown().iter().filter(|app| *app != Module::Assistant) {
        assert_eq!(after(app, -40, 100), shell::View::Launcher, "{app:?}, a flick");
        assert_eq!(after(app, -100, 1500), shell::View::Launcher, "{app:?}, slowly");
        assert_eq!(after(app, -40, 600), shell::View::App, "{app:?}, a nudge");
    }
}

#[test]
fn an_app_can_be_pulled_up_and_put_back() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.input(Input::Down { x: 180, y: 300 });
    for y in (190..300).rev().step_by(10).chain((190..300).step_by(10)) {
        h.wait(16);
        h.shell.input(Input::Move { x: 180, y });
    }
    h.wait(100);
    h.shell.input(Input::Up);
    h.wait(500);
    assert_eq!((h.shell.front(), h.shell.view()), (Module::Radio, shell::View::App));
}

fn order(h: &Hand) -> Vec<&'static str> {
    h.shell.services.apps().map(|m| m.manifest().id).collect()
}

#[test]
fn an_app_is_picked_up_moved_and_put_down() {
    let mut h = Hand::new("radio,spotify,timer");
    assert_eq!(order(&h), ["radio", "spotify", "timer", "settings"]);
    h.all_apps();
    h.hold();
    assert!(says(&mut h, "Turn to move it"));
    h.shell.input(Input::Turn(2));
    h.wait(400);
    assert_eq!(order(&h), ["spotify", "timer", "radio", "settings"]);
    h.shell.input(Input::Turn(9));
    h.wait(400);
    assert_eq!(order(&h), ["spotify", "timer", "settings", "radio"], "no further than the end");
    let kept = std::iter::from_fn(|| h.shell.services.take_action()).filter_map(|a| if let Action::Prefer(p) = a { Some(p.order) } else { None }).last();
    assert_eq!(kept, Some(h.shell.services.preferences.order));
    h.tap();
    assert_eq!(h.shell.view(), View::Launcher, "that only puts it down");
    h.shell.input(Input::Turn(-1));
    h.wait(400);
    assert!(says(&mut h, "Settings"));
    assert_eq!(order(&h), ["spotify", "timer", "settings", "radio"]);
}

/// Takes hold of the app in the middle and drags it `dx` px.
fn carry(h: &mut Hand, dx: i32) {
    h.shell.input(Input::Down { x: 180, y: 160 });
    h.wait(600);
    for i in 1..=10 {
        h.shell.input(Input::Move { x: 180 + dx * i / 10, y: 160 });
        h.wait(16);
    }
}

#[test]
fn an_app_can_be_dragged_to_its_place_too() {
    let mut h = Hand::new("radio,spotify,timer");
    h.all_apps();
    carry(&mut h, 50);
    assert_eq!(order(&h), ["radio", "spotify", "timer", "settings"], "not far enough");
    h.shell.input(Input::Move { x: 260, y: 160 });
    h.wait(1000);
    assert_eq!(order(&h), ["spotify", "radio", "timer", "settings"]);
    h.shell.input(Input::Move { x: 180, y: 160 });
    h.wait(100);
    assert_eq!(order(&h), ["radio", "spotify", "timer", "settings"], "and back");
    h.shell.input(Input::Move { x: 260, y: 160 });
    h.shell.input(Input::Up);
    h.wait(800);
    assert_eq!(order(&h), ["spotify", "radio", "timer", "settings"]);
    assert!(!says(&mut h, "Turn to move it"));
    h.tap();
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Radio));
}

#[test]
fn the_row_comes_along_with_an_app_at_the_edge() {
    let mut h = Hand::new("radio,spotify,timer");
    h.all_apps();
    carry(&mut h, 130);
    h.wait(4000);
    assert_eq!(order(&h), ["spotify", "timer", "settings", "radio"]);
    h.shell.input(Input::Move { x: 60, y: 160 });
    h.wait(4000);
    assert_eq!(order(&h), ["radio", "spotify", "timer", "settings"]);
    h.shell.input(Input::Up);
    h.wait(800);
    h.tap();
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Radio));
}

#[test]
fn an_app_held_while_turning_is_put_down_by_letting_go() {
    let mut h = Hand::new("radio,spotify,timer");
    h.all_apps();
    carry(&mut h, 20);
    h.shell.input(Input::Turn(2));
    h.wait(400);
    assert!(says(&mut h, "Turn to move it"));
    h.shell.input(Input::Up);
    h.wait(800);
    assert!(!says(&mut h, "Turn to move it"));
    assert_eq!(order(&h), ["spotify", "timer", "radio", "settings"]);
    assert!(says(&mut h, "Radio"));
}

#[test]
fn an_app_left_in_the_air_comes_down_by_itself() {
    let mut h = Hand::new("radio,spotify,timer,assistant");
    h.shell.event(Event::Time(LUNCH));
    h.all_apps();
    h.hold();
    h.wait(61_000);
    assert_eq!(h.shell.view(), View::Idle);
    h.tap();
    h.shell.input(Input::Turn(1));
    h.wait(400);
    assert_eq!(order(&h)[0], "radio");
}

#[test]
fn apps_that_are_new_go_where_they_would_be() {
    let ids = |text| shell::lineup(text).map(|m| m.manifest().id);
    assert_eq!(shell::lineup(""), Module::ALL);
    let all = ids("settings,spotify,nonsense,radio,spotify");
    assert_eq!(all[..2], ["settings", "spotify"]);
    let after = |a: &str| all[all.iter().position(|m| *m == a).unwrap() + 1];
    assert_eq!((after("spotify"), after("radio")), ("podcasts", "sonos"));
    assert_eq!(all.len(), std::collections::BTreeSet::from(all).len());
}

#[test]
fn pulling_down_puts_the_app_back_from_all_apps() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.all_apps();
    h.drag(0, 120, 200);
    assert_eq!((h.shell.front(), h.shell.view()), (Module::Radio, shell::View::App));
}

#[test]
fn an_app_on_its_way_can_be_caught() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.all_apps();
    h.shell.input(Input::Turn(1));
    h.wait(400);
    h.shell.input(Input::Down { x: 180, y: 162 });
    h.wait(60);
    h.shell.input(Input::Up);
    h.wait(48);
    h.drag(0, -60, 100);
    assert_eq!((h.shell.front(), h.shell.view()), (Module::Spotify, shell::View::Launcher));
}

#[test]
fn a_timer_rings_over_any_app_until_tapped() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::SetTimer(2));
    h.shell.open(Module::Radio);
    h.wait(2100);
    assert!(h.shell.services.ring.is_some());
    h.tap();
    assert!(!h.shell.services.ring.is_some());
    assert_eq!(h.shell.front(), Module::Radio);
    assert_eq!(h.actions(), [Action::Speakers(Order::Ring), Action::Speakers(Order::Hush)], "the tap must not reach the app underneath");
}

#[test]
fn a_fast_spin_sends_only_the_last_volume() {
    let mut h = Hand::new("spotify,sonos");
    h.shell.event(Event::Track { source: Source::Other, title: "TV", by: "", art: None, state: State::Playing });
    h.shell.event(Event::Volume(20));
    for _ in 0..40 {
        h.shell.input(Input::Turn(1));
    }
    assert_eq!(h.actions(), [Action::Speakers(Order::Volume(100))]);
}

#[test]
fn reduced_motion_settles_in_one_frame() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.services.preferences.calm = true;
    h.shell.input(Input::Turn(3));
    h.shell.tick(h.now + 16);
    assert!(!h.shell.tick(h.now + 32));
}

#[test]
fn in_the_launcher_a_neighbor_comes_to_the_middle_before_it_opens() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.all_apps();
    h.tap_at(310, 170);
    assert_eq!(h.shell.front(), Module::Radio);
    h.tap_at(180, 170);
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn the_speakers_on_top_open_the_list_and_back_closes_it() {
    let mut h = Hand::new("spotify,sonos");
    h.tap_on("Kitchen");
    h.tap_on("Office");
    assert_eq!(h.actions(), [Action::Speakers(Order::Group(0b11))]);
    h.tap_on("Speakers");
    assert_eq!(h.actions(), [], "the title isn't a room");
    h.tap_on("Back");
    h.tap_at(180, 122);
    assert_eq!(h.actions(), [], "the list is gone, and nothing plays to pause");
}

static CODE: Code = Code { side: 21, rows: [0; 41] };
const CODES: Codes = Codes { all: &CODE, spotify: &CODE, stops: &CODE, lamps: &CODE, place: &CODE, photo: &CODE };
const PHONE: Own = Own { code: &CODE, name: "Knob", key: "secret" };
const AROUND: [Network; 3] = [
    Network { name: "Home", bars: 3, access: Access::Here },
    Network { name: "Next door", bars: 2, access: Access::Locked },
    Network { name: "Cabin", bars: 1, access: Access::Saved },
];

#[test]
fn a_new_knob_asks_for_a_network_a_room_and_a_try() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Rooms(&[], 0));
    h.shell.event(Event::Setup(Progress::New));
    // Nothing to go back to, and nothing to choose from yet.
    assert!(!says(&mut h, "Back"));
    h.tap();
    assert_eq!(h.actions(), []);
    h.shell.event(Event::Networks(&AROUND[1..]));
    h.wait(300);
    h.tap_on("Next door");
    assert_eq!(h.actions(), [Action::Network(Seek::Join(Some(0)))]);
    h.shell.event(Event::Welcome(PHONE));
    for step in [Progress::Phone, Progress::Joining, Progress::Refused, Progress::Joining] {
        h.shell.event(Event::Setup(step));
        h.wait(500);
        assert_eq!(h.shell.view(), View::Setup);
    }
    h.shell.event(Event::Wifi { name: "Next door", bars: 3 });
    h.wait(3000);
    h.shell.event(Event::Rooms(&["Kitchen", "Attic"], 1));
    h.wait(500);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::Room(1))]);
    h.shell.input(Input::Turn(1));
    h.drag(0, -120, 200);
    h.drag(0, 120, 200);
    // There's no assistant to hold for.
    assert_eq!(h.shell.view(), View::App);
    assert_eq!(h.shell.front(), Module::Radio);
}

/// Settings, with its networks open.
fn choosing() -> Hand {
    let mut h = Hand::new("radio");
    h.shell.open(Module::Settings);
    h.wait(300);
    h.tap_on("Wi-Fi");
    assert_eq!(h.actions(), [Action::Network(Seek::Look)]);
    h.shell.event(Event::Networks(&AROUND));
    h.wait(300);
    h
}

#[test]
fn a_saved_network_needs_no_phone() {
    let mut h = choosing();
    // News of the old one is no answer to anything.
    h.shell.event(Event::Wifi { name: "Home", bars: 2 });
    h.tap_on("Cabin");
    assert_eq!(h.actions(), [Action::Network(Seek::Join(Some(2)))]);
    h.shell.event(Event::Wifi { name: "Cabin", bars: 1 });
    h.wait(3000);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Settings));
}

#[test]
fn every_step_to_a_network_can_be_taken_back() {
    let mut h = choosing();
    h.tap();
    assert_eq!(h.actions(), [Action::Network(Seek::Join(Some(1)))]);
    h.shell.event(Event::Welcome(PHONE));
    h.wait(300);
    h.tap_on("Back");
    assert_eq!(h.actions(), [Action::Network(Seek::Look)]);
    // The phone's network came up after they had left.
    h.shell.event(Event::Welcome(PHONE));
    h.shell.event(Event::Setup(Progress::Phone));
    h.shell.event(Event::Networks(&AROUND));
    h.wait(300);
    h.tap_on("Back");
    assert_eq!(h.actions(), [Action::Network(Seek::Leave)]);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Settings));

    // The one it's on is an answer too.
    let mut h = choosing();
    h.tap_on("Home");
    assert_eq!(h.actions(), [Action::Network(Seek::Leave)]);
}

#[test]
fn snooze_gives_five_more_minutes() {
    let mut h = Hand::new("timer");
    h.shell.event(Event::SetTimer(1));
    h.wait(1500);
    h.tap_on("Snooze");
    assert!(h.shell.services.timer.running);
    assert_eq!(h.shell.services.timer.total, 5 * 60_000);
}

#[test]
fn a_finger_already_down_does_not_answer_the_alarm() {
    let mut h = Hand::new("timer");
    h.shell.event(Event::SetTimer(1));
    h.wait(900);
    h.shell.input(Input::Down { x: 180, y: 100 });
    h.wait(300);
    h.shell.input(Input::Up);
    h.wait(300);
    assert!(h.shell.services.ring.is_some());
}

#[test]
fn stopping_the_alarm_twice_leaves_the_app_alone() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::SetTimer(1));
    h.wait(1500);
    let (x, y) = h.find("Stop");
    for _ in 0..2 {
        h.quick_tap_at(x, y);
        h.wait(60);
    }
    h.wait(1500);
    assert!(!h.shell.services.ring.is_some());
    assert_eq!(h.actions(), [Action::Speakers(Order::Ring), Action::Speakers(Order::Hush)]);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(0))], "it hears again after that");
}

#[test]
fn a_tap_stops_and_starts_whatever_plays_in_every_app() {
    let mut h = Hand::new("radio,sonos,spotify");
    h.tap();
    h.shell.event(Event::State(State::Playing));
    h.actions();
    for app in [Module::Radio, Module::Spotify] {
        h.shell.open(app);
        h.wait(300);
        h.tap();
        h.tap();
        assert_eq!(h.actions(), [Action::Speakers(Order::Pause), Action::Speakers(Order::Resume)], "{app:?}");
    }
}

#[test]
fn a_stopped_radio_goes_through_the_stations() {
    let mut h = Hand::new("radio,sonos");
    h.tap();
    h.tap();
    h.shell.input(Input::Turn(1));
    h.wait(400);
    h.actions();
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(1))]);
}

#[test]
fn a_tap_beside_a_station_does_not_play_the_one_in_the_middle() {
    let mut h = Hand::new("radio,sonos");
    h.tap_at(320, 170);
    assert_eq!(h.actions(), []);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(1))]);
}

#[test]
fn radio_does_not_pretend_to_play_without_speakers() {
    let mut h = Hand::new("radio,sonos");
    h.shell.event(Event::Rooms(&[], 0));
    h.shell.event(Event::Wifi { name: "Home", bars: 3 });
    h.tap();
    assert_eq!(h.actions(), []);
    assert_eq!(h.shell.services.playback.state, State::Stopped);
}

#[test]
fn a_paused_timer_can_be_cancelled() {
    let mut h = Hand::new("timer");
    h.tap();
    h.tap();
    assert!(!h.shell.services.timer.running);
    h.tap_on("Cancel");
    assert_eq!(h.shell.services.timer.left, 0);
}

#[test]
fn turning_never_costs_anyone_the_alarm() {
    let mut h = Hand::new("timer");
    h.shell.event(Event::SetTimer(90));
    h.shell.input(Input::Turn(-9));
    h.shell.input(Input::Turn(-1));
    h.wait(1000);
    let t = &h.shell.services.timer;
    assert!(t.running && t.left > 28_000 && t.left <= 30_000, "{}", t.left);
}

#[test]
fn a_swipe_goes_through_the_apps_like_the_knob_does() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.all_apps();
    h.drag(-90, 0, 300);
    assert_eq!(h.shell.view(), shell::View::Launcher);
    h.tap();
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn an_update_asks_first() {
    let mut h = Hand::new("");
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    h.shell.input(Input::Turn(5));
    h.wait(300);
    h.tap_on("Update");
    h.actions();
    h.tap_on("Later");
    h.tap_on("Update");
    h.tap_at(232, 246);
    assert_eq!(h.actions(), [Action::Update]);
}

#[test]
fn the_assistant_goes_away_by_itself_and_only_listens_when_asked() {
    let mut h = Hand::new("radio,sonos,assistant");
    h.hold();
    assert_eq!(h.shell.front(), Module::Assistant);
    assert_eq!(h.actions(), [Action::Assistant(Ask::Listen)]);
    h.shell.event(Event::Reply("Done"));
    h.wait(5000);
    assert_eq!(h.shell.front(), Module::Radio);

    let mut alone = Hand::new("assistant");
    assert_eq!(alone.actions(), []);
    alone.tap();
    assert_eq!(alone.actions(), [Action::Assistant(Ask::Listen)]);
}

#[test]
fn asked_from_the_clock_the_assistant_goes_back_to_it() {
    let asked = |meanwhile: Option<Event>| {
        let mut h = Hand::new("radio,sonos,assistant,departures");
        h.shell.event(Event::Time(LUNCH));
        h.shell.open(Module::Departures);
        h.wait(300_000);
        assert_eq!(h.shell.view(), View::Idle);
        h.hold();
        assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Assistant));
        h.shell.event(Event::Reply("Done"));
        meanwhile.into_iter().for_each(|e| h.shell.event(e));
        h.wait(5000);
        h
    };
    let mut h = asked(None);
    assert_eq!((h.shell.view(), h.shell.light()), (View::Idle, 80));
    h.tap();
    h.wait(500);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Departures), "where they were");
    let h = asked(Some(ON_AIR));
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Radio), "what they asked for");

    let mut h = Hand::new("radio,sonos,assistant,departures");
    h.shell.open(Module::Departures);
    h.hold();
    h.shell.event(ON_AIR);
    h.shell.event(Event::Reply("Done"));
    h.wait(5000);
    assert_eq!(h.shell.front(), Module::Radio, "from an app, too");
}

#[test]
fn opened_from_all_apps_the_assistant_goes_back_to_them() {
    let asked = |then: fn(&mut Hand)| {
        let mut h = Hand::new("radio,sonos,assistant,departures");
        h.shell.open(Module::Radio);
        h.all_apps();
        let at = |h: &Hand, app| h.shell.services.apps().position(|a| a == app).unwrap() as i32;
        let by = at(&h, Module::Assistant) - at(&h, Module::Radio);
        h.shell.input(Input::Turn(by));
        h.wait(600);
        h.tap();
        assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Assistant));
        then(&mut h);
        h.wait(5000);
        h
    };
    let h = asked(|h| h.shell.event(Event::Reply("Done")));
    assert_eq!((h.shell.view(), h.shell.front()), (View::Launcher, Module::Assistant), "answered");
    let up = asked(|h| h.drag(0, -100, 150));
    assert_eq!((up.shell.view(), up.shell.front()), (View::Launcher, Module::Assistant), "never mind");
    let mut h = asked(|h| h.drag(0, 100, 150));
    assert_eq!((h.shell.view(), h.shell.front()), (View::Launcher, Module::Assistant), "never mind");
    h.shell.open(Module::Departures);
    h.hold();
    h.shell.event(Event::Reply("Done"));
    h.wait(5000);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Departures), "from an app, back to that");
    let h = asked(|h| {
        h.shell.event(ON_AIR);
        h.shell.event(Event::Reply("Done"));
    });
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Radio), "what they asked for");
}

#[test]
fn letting_go_after_talking_asks_and_holding_again_asks_something_else() {
    let (listen, answer) = (Action::Assistant(Ask::Listen), Action::Assistant(Ask::Answer));
    let mut h = Hand::new("radio,sonos,assistant");
    for _ in 0..2 {
        h.shell.input(Input::Down { x: 180, y: 180 });
        h.wait(2500);
        assert_eq!(h.actions(), [listen], "before they let go");
        h.shell.input(Input::Up);
        assert_eq!(h.actions(), [answer]);
        h.shell.event(Event::Reply("Done"));
    }
    // That was only to open it.
    h.hold();
    assert_eq!(h.actions(), [listen]);
}

#[test]
fn leaving_the_assistant_calls_off_what_was_asked() {
    for (dx, dy) in [(0, -100), (0, 100), (100, 0)] {
        let mut h = Hand::new("radio,sonos,assistant");
        h.hold();
        h.shell.event(Event::Heard("Set a timer"));
        h.actions();
        h.drag(dx, dy, 150);
        assert_eq!((h.shell.front(), h.shell.view()), (Module::Radio, View::App));
        assert_eq!(h.actions(), [Action::Assistant(Ask::Forget)]);
    }
}

#[test]
fn called_by_accident_the_assistant_leaves_the_page_as_it_was() {
    let settings = || {
        let mut h = Hand::new("radio,sonos,assistant");
        h.shell.event(Event::Time(LUNCH));
        h.shell.open(Module::Settings);
        h.wait(300);
        h.tap_on("Brightness");
        h.actions();
        h
    };
    let still = |h: &mut Hand| {
        assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Settings));
        assert!(says(h, "Brightness") && !says(h, "Reduce motion"), "not the list");
        assert_eq!(h.actions(), [Action::Assistant(Ask::Listen), Action::Assistant(Ask::Forget)]);
    };
    for (dx, dy) in [(0, -100), (0, 100), (100, 0)] {
        let mut h = settings();
        h.hold();
        h.drag(dx, dy, 150);
        still(&mut h);
    }

    // With the finger that's still there, however long it was.
    for ms in [600, 2500] {
        let mut h = settings();
        h.shell.input(Input::Down { x: 180, y: 180 });
        h.wait(ms);
        assert_eq!(h.shell.front(), Module::Assistant);
        for y in [150, 120, 90, 70, 60] {
            h.shell.input(Input::Move { x: 180, y });
            h.wait(16);
        }
        h.shell.input(Input::Up);
        h.wait(600);
        still(&mut h);
    }

    // Nobody keeps a finger all that still while they talk.
    let mut h = settings();
    h.shell.input(Input::Down { x: 180, y: 180 });
    h.wait(2500);
    h.shell.input(Input::Move { x: 200, y: 130 });
    h.wait(16);
    h.shell.input(Input::Up);
    assert_eq!(h.actions(), [Action::Assistant(Ask::Listen), Action::Assistant(Ask::Answer)]);

    // Over the clock, it's the clock.
    let mut h = settings();
    h.wait(300_000);
    h.hold();
    h.drag(0, -100, 150);
    h.wait(300);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn the_assistant_never_hangs() {
    let mut h = Hand::new("assistant");
    h.tap();
    h.tap();
    assert_eq!(h.actions(), [Action::Assistant(Ask::Listen), Action::Assistant(Ask::Forget)], "nothing was said");
    h.tap();
    h.shell.event(Event::Heard("Hello"));
    h.tap();
    h.wait(21_000);
    assert_eq!(h.shell.services.assistant.talk, shell::services::Talk::Failed);
}

#[test]
fn a_hold_right_after_the_alarm_still_reaches_the_assistant() {
    let mut h = Hand::new("timer,assistant");
    h.shell.event(Event::SetTimer(1));
    h.wait(1500);
    let (x, y) = h.find("Stop");
    h.quick_tap_at(x, y);
    h.wait(200);
    h.hold();
    assert_eq!(h.shell.front(), Module::Assistant);
}

#[test]
fn a_short_flick_changes_station_and_a_drag_brought_back_does_not() {
    let mut h = Hand::new("radio,sonos");
    h.tap();
    h.shell.event(Event::State(State::Playing));
    h.actions();
    h.drag(-70, 0, 130);
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(1))]);

    let mut h = Hand::new("spotify,sonos");
    h.shell.open(Module::Spotify);
    h.shell.event(Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Playing });
    h.actions();
    h.shell.input(Input::Down { x: 180, y: 180 });
    for x in (50..180).rev().step_by(16).chain((50..=180).step_by(16)).chain([180]) {
        h.wait(16);
        h.shell.input(Input::Move { x, y: 180 });
    }
    h.shell.input(Input::Up);
    h.wait(500);
    assert_eq!(h.actions(), []);
    h.drag(-70, 0, 130);
    assert_eq!(h.actions(), [Action::Speakers(Order::Skip(1))]);
}

#[test]
fn a_long_list_of_speakers_follows_the_finger() {
    let mut h = Hand::new("spotify,sonos");
    h.shell.event(Event::Rooms(&["A", "B", "C", "D", "E", "F"], 1));
    h.tap_on("A");
    h.drag(0, -174, 700);
    assert_eq!(h.shell.view(), shell::View::Speakers);
    h.tap_on("F");
    assert_eq!(h.actions(), [Action::Speakers(Order::Group(0b100001))], "the last of six");
    h.drag(0, 170, 100);
    h.drag(0, 170, 100);
    assert_eq!(h.shell.view(), shell::View::App, "from the top, down closes it");
}

#[test]
fn when_the_next_song_never_comes_the_old_one_returns() {
    let mut h = Hand::new("spotify,sonos");
    h.shell.open(Module::Spotify);
    h.shell.event(Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Playing });
    h.drag(-70, 0, 130);
    h.actions();
    h.wait(5000);
    h.drag(-70, 0, 130);
    assert_eq!(h.actions(), [Action::Speakers(Order::Skip(1))], "one further than A, not two");
}

/// The LVGL radio could get stuck showing a song paused long ago.
#[test]
fn a_song_paused_long_ago_does_not_hold_on_to_the_knob() {
    let mut h = Hand::new("radio,sonos,spotify");
    let song = Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Playing };
    h.shell.event(song);
    h.shell.event(Event::State(State::Paused));
    for _ in 0..200 {
        // The speaker keeps saying the same thing, every few seconds.
        h.wait(3000);
        h.shell.event(song);
        h.shell.event(Event::State(State::Paused));
    }
    assert_eq!(h.shell.services.playback.state, State::Paused);
    assert_eq!(h.shell.services.playback.source, Source::Spotify, "it can still be resumed");
    h.actions();
    h.shell.input(Input::Turn(2));
    h.wait(300);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(2))]);
}

#[test]
fn when_the_speaker_has_nothing_left_neither_has_the_knob() {
    let mut h = Hand::new("sonos,spotify");
    h.shell.event(Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Playing });
    h.shell.event(Event::State(State::Stopped));
    assert_eq!(h.shell.services.playback.source, Source::Nothing);
}

/// Nobody heard the LVGL radio's timer when the speaker was in a group.
#[test]
fn a_timer_rings_in_every_room_and_says_so_when_it_cannot() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Rooms(&["Kitchen", "Office", "Bath"], 0b011));
    h.shell.event(Event::SetTimer(1));
    h.wait(1500);
    assert_eq!(h.actions(), [Action::Speakers(Order::Ring)]);
    assert!(!says(&mut h, "Ringing only here"));
    h.shell.event(Event::Unheard);
    assert!(says(&mut h, "Ringing only here"));
    while h.shell.services.take_action().is_some() {}
    h.wait(4200);
    let buzzes = std::iter::from_fn(|| h.shell.services.take_action()).count();
    assert!(buzzes > 0, "it keeps buzzing");

    let mut alone = Hand::new("timer");
    alone.shell.event(Event::SetTimer(1));
    alone.wait(1500);
    assert_eq!(alone.actions(), []);
    assert!(says(&mut alone, "Ringing only here"));
}

#[test]
fn a_timer_is_a_pull_down_away_in_every_app() {
    for app in [Module::Radio, Module::Spotify, Module::Settings] {
        let mut h = Hand::new("radio,sonos,spotify,timer,assistant");
        h.shell.open(app);
        h.drag(0, 140, 200);
        assert_eq!((h.shell.front(), h.shell.view()), (app, shell::View::Timer));
        h.actions();
        h.shell.input(Input::Turn(2));
        h.tap();
        h.wait(800);
        assert_eq!(h.shell.view(), shell::View::App, "{app:?}: it's set, so it's out of the way");
        assert_eq!(h.shell.services.timer.total, 7 * 60_000);
        assert_eq!(h.actions(), [], "{app:?} noticed nothing");
    }
}

#[test]
fn the_timer_follows_the_finger_both_ways() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.drag(0, 60, 800);
    assert_eq!(h.shell.view(), shell::View::App, "not far enough");
    h.drag(0, 140, 800);
    assert_eq!(h.shell.view(), shell::View::Timer);
    h.drag(0, -60, 100);
    assert_eq!((h.shell.view(), h.shell.services.timer.left), (shell::View::App, 0), "a flick back up");
}

#[test]
fn a_running_timer_can_be_cancelled_from_the_sheet() {
    let mut h = Hand::new("radio,timer");
    h.shell.event(Event::SetTimer(300));
    h.drag(0, 140, 200);
    h.tap();
    h.wait(600);
    assert_eq!(h.shell.view(), shell::View::Timer, "paused, and asking what now");
    h.tap_on("Cancel");
    h.wait(400);
    assert_eq!((h.shell.view(), h.shell.services.timer.left), (shell::View::App, 0));
}

#[test]
fn nothing_comes_down_without_a_timer_or_over_itself() {
    let mut h = Hand::new("radio,sonos");
    h.drag(0, 140, 200);
    assert_eq!(h.shell.view(), shell::View::App);
    let mut h = Hand::new("timer");
    h.shell.open(Module::Timer);
    h.drag(0, 140, 200);
    assert_eq!(h.shell.view(), shell::View::App);
}

/// What's under the text of an open sheet, now: glass or something solid.
fn backs_a_sheet(h: &mut Hand) -> bool {
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    // The first thing on the screen is what the app itself is on.
    l.cmds()[1..].iter().any(|c| {
        c.bounds == Rect::SCREEN && c.alpha == 32 && matches!(c.shape, Shape::Frost { .. } | Shape::Round { .. })
    })
}

#[test]
fn a_finger_on_an_open_sheet_leaves_its_glass_alone() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.tap_on("Kitchen");
    h.wait(600);
    assert_eq!(h.shell.view(), View::Speakers);
    assert!(backs_a_sheet(&mut h));
    h.shell.input(Input::Down { x: 180, y: 72 });
    h.wait(32);
    assert!(backs_a_sheet(&mut h));
}

#[test]
fn an_alarm_over_an_open_sheet_leaves_it_something_to_stand_on() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.services.start_timer(3000);
    h.tap_on("Kitchen");
    assert_eq!(h.shell.view(), View::Speakers);
    while !h.shell.services.ring.is_some() {
        h.wait(16);
    }
    for _ in 0..30 {
        assert!(backs_a_sheet(&mut h));
        h.wait(16);
    }
}

const SONG: Event = Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Playing };
const LUNCH: Clock = Clock { since_midnight: 12 * 3_600_000, weekday: 2, day: 30, date: 20_817 };

fn sunny() -> Weather {
    Weather {
        sky: Sky::Clear,
        night: false,
        degrees: 3,
        high: 5,
        low: -2,
        wind: 4,
        damp: 60,
        rain: 0,
        sun: Some((540, 910)),
        hours: [Hour { sky: Sky::Clear, degrees: 3, rain: 0 }; HOURS],
        starts: 12,
    }
}

#[test]
fn turning_goes_through_the_hours_while_the_weather_shows() {
    let mut h = left_alone();
    let mut hours = sunny().hours;
    (hours[2], hours[3]) = (Hour { sky: Sky::Rain, degrees: -1, rain: 12 }, Hour { sky: Sky::Rain, degrees: 1, rain: 12 });
    h.shell.event(Event::Weather(Some(Weather { hours, ..sunny() })));
    h.wait(22_000);
    h.find("Sunny");
    h.find("Rain at 14∶00");
    h.shell.input(Input::Turn(2));
    h.wait(600);
    h.find("14∶00");
    h.find("Stops at 16∶00");
    h.wait(5000);
    h.find("Stops at 16∶00");
    // Further back than now there's nothing.
    h.shell.input(Input::Turn(-5));
    h.wait(600);
    h.find("Rain at 14∶00");
    h.shell.input(Input::Turn(99));
    h.wait(600);
    h.find("11∶00");
    assert_eq!(h.shell.view(), View::Idle);
    // It's now again after a while, and then the clock has its turn.
    h.wait(7500);
    h.find("Rain at 14∶00");
    h.shell.input(Input::Down { x: 180, y: 180 });
    h.shell.input(Input::Up);
    h.wait(300);
    assert_eq!(h.shell.view(), View::App);
}

#[test]
fn the_clock_and_the_weather_take_turns_unless_it_is_for_a_picture() {
    for (picture, next) in [(false, true), (true, false)] {
        let mut h = left_alone();
        if picture {
            h.shell.stay();
        }
        h.wait(22_000);
        assert_eq!(h.shows("Sunny").is_some(), next);
    }
}

#[test]
fn the_weather_keeps_still_unless_something_falls() {
    for (sky, rain, calm, moves) in [(Sky::Clear, 0, false, false), (Sky::Rain, 30, false, true), (Sky::Rain, 30, true, false), (Sky::Snow, 9, false, true)] {
        let mut h = left_alone();
        h.shell.event(Event::Weather(Some(Weather { hours: [Hour { sky, degrees: 3, rain }; HOURS], ..sunny() })));
        h.shell.services.prefer(Preferences { calm, ..Preferences::DEFAULT });
        h.wait(23_000);
        let mut drawn = || {
            let mut l = Box::new(List::new());
            h.wait(100);
            h.shell.draw(&mut l);
            l.cmds().iter().filter(|c| matches!(c.shape, Shape::Ring { .. })).copied().collect::<Vec<_>>()
        };
        let first = drawn();
        assert!(!first.is_empty());
        assert_eq!(drawn() != first, moves, "{sky:?}");
    }
}

/// Nobody has touched it for a while.
fn left_alone() -> Hand {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Weather(Some(sunny())));
    h.wait(61_000);
    assert_eq!(h.shell.view(), View::Idle);
    h
}

#[test]
fn the_clock_comes_up_once_nobody_is_there() {
    let mut h = Hand::new("radio");
    h.wait(70_000);
    assert_eq!(h.shell.view(), View::App, "it doesn't know the time");
    h.shell.event(Event::Time(LUNCH));
    h.wait(1000);
    assert_eq!(h.shell.view(), View::Idle);

    let mut h = Hand::new("radio");
    h.shell.event(Event::Time(LUNCH));
    h.wait(55_000);
    h.shell.input(Input::Turn(1));
    h.wait(55_000);
    assert_eq!(h.shell.view(), View::App, "someone was");
}

#[test]
fn how_long_until_the_clock_comes_up_is_theirs_to_choose() {
    let mut h = Hand::new("radio");
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.shell.input(Input::Turn(4));
    h.wait(300);
    h.tap_on("Idle after");
    h.wait(300);
    h.find("min");
    h.shell.input(Input::Turn(-9));
    h.wait(300);
    h.find("sec");
    h.wait(14_000);
    assert_eq!(h.shell.view(), View::App);
    h.wait(2000);
    assert_eq!(h.shell.view(), View::Idle, "after 15 seconds");

    h.shell.services.prefer(Preferences { rest: 600, ..Preferences::DEFAULT });
    h.tap();
    h.wait(590_000);
    assert_eq!(h.shell.view(), View::App);
    h.wait(11_000);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn music_keeps_the_clock_away_and_a_pause_only_for_a_while() {
    let mut h = Hand::new("radio,sonos,spotify");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(120_000);
    assert_eq!(h.shell.view(), View::App);
    h.shell.event(Event::State(State::Paused));
    h.wait(55_000);
    assert_eq!(h.shell.view(), View::App);
    h.wait(10_000);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn a_tap_or_a_real_turn_wakes_it_and_a_bump_does_not() {
    let mut h = left_alone();
    h.tap();
    assert_eq!((h.shell.view(), h.actions()), (View::App, vec![]), "and plays nothing");

    let mut h = left_alone();
    for _ in 0..4 {
        h.shell.input(Input::Turn(1));
        h.wait(2000);
    }
    assert_eq!((h.shell.view(), h.actions()), (View::Idle, vec![]));
    for _ in 0..3 {
        h.shell.input(Input::Turn(1));
        h.wait(100);
    }
    assert_eq!((h.shell.view(), h.actions()), (View::App, vec![]));
}

#[test]
fn music_that_starts_elsewhere_opens_its_app_but_a_tv_does_not() {
    let mut h = left_alone();
    h.shell.event(Event::Track { source: Source::Other, title: "TV", by: "", art: None, state: State::Playing });
    h.shell.event(Event::State(State::Playing));
    h.wait(1000);
    assert_eq!(h.shell.view(), View::Idle);
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(1000);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Spotify));
}

#[test]
fn everything_is_still_a_swipe_away_from_the_clock() {
    let mut h = left_alone();
    h.all_apps();
    let mut h = left_alone();
    h.drag(0, 120, 200);
    assert_eq!(h.shell.view(), View::Timer);
}

#[test]
fn a_swipe_up_from_all_apps_shows_the_clock_and_a_nudge_does_not() {
    let after = |time: bool, dy, ms| {
        let mut h = Hand::new("radio,sonos,spotify,timer");
        if time {
            h.shell.event(Event::Time(LUNCH));
        }
        h.all_apps();
        h.drag(0, dy, ms);
        h.shell.view()
    };
    assert_eq!(after(true, -120, 200), View::Idle);
    assert_eq!(after(true, -40, 600), View::Launcher, "a nudge");
    assert_eq!(after(false, -120, 200), View::Launcher, "it doesn't know the time");

    let mut h = left_alone();
    h.all_apps();
    h.drag(0, -120, 200);
    assert_eq!(h.shell.view(), View::Idle, "and back again");
}

#[test]
fn a_clock_someone_asked_for_stays_over_music_until_a_tap() {
    let mut h = Hand::new("radio,sonos,spotify");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(1000);
    let playing = h.shell.front();
    h.all_apps();
    h.drag(0, -120, 200);
    h.wait(60_000);
    assert_eq!(h.shell.view(), View::Idle);
    h.actions();
    h.tap();
    assert_eq!((h.shell.view(), h.shell.front(), h.actions()), (View::Launcher, playing, vec![]));
}

/// Which app it offers after someone was in `app`, went `away` and woke it.
fn wakes_up_at(app: Module, away: fn(&mut Hand)) -> (View, Module) {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Preferences(Preferences { app: Some(Module::Spotify), ..Preferences::DEFAULT }));
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(app);
    h.wait(300);
    away(&mut h);
    assert_eq!(h.shell.view(), View::Idle);
    h.tap();
    let view = h.shell.view();
    if view == View::Launcher {
        h.tap();
    }
    (view, h.shell.front())
}

#[test]
fn whoever_went_home_wakes_up_there_at_the_app_they_used_last() {
    let look_around = |h: &mut Hand| {
        h.all_apps();
        h.shell.input(Input::Turn(1));
        h.wait(500);
    };
    for app in [Module::Radio, Module::Timer] {
        assert_eq!(wakes_up_at(app, |h| { h.all_apps(); h.wait(61_000) }), (View::Launcher, app));
        assert_eq!(wakes_up_at(app, |h| { h.all_apps(); h.drag(0, -120, 200) }), (View::Launcher, app));
    }
    let mut h = left_alone();
    look_around(&mut h);
    h.wait(61_000);
    h.tap();
    assert!(says(&mut h, "Radio"), "not the one they only looked at");
}

#[test]
fn whoever_was_in_an_app_wakes_up_there() {
    for app in [Module::Radio, Module::Timer, Module::Settings] {
        assert_eq!(wakes_up_at(app, |h| h.wait(61_000)), (View::App, app));
    }
}

#[test]
fn a_cover_that_never_comes_is_not_waited_for_forever() {
    let mut h = Hand::new("radio,sonos,spotify");
    let Event::Track { source, title, by, state, .. } = SONG else { panic!() };
    h.shell.event(Event::Track { source, title, by, art: None, state });
    h.shell.event(Event::State(State::Playing));
    h.wait(500);
    let glow = |h: &mut Hand| {
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        l.cmds().iter().find_map(|c| matches!(c.shape, Shape::Squircle { .. }).then_some(c.alpha)).expect("something stands in")
    };
    let some: Vec<_> = (0..20).map(|_| { h.wait(100); glow(&mut h) }).collect();
    assert!(some.iter().any(|a| *a != some[0]), "it breathes");
    h.wait(10_000);
    let some: Vec<_> = (0..20).map(|_| { h.wait(100); glow(&mut h) }).collect();
    assert!(some.iter().all(|a| *a == some[0]));
}

#[test]
fn something_new_that_starts_takes_over_from_a_clock_someone_asked_for() {
    let mut h = Hand::new("radio,sonos,spotify");
    h.shell.event(Event::Time(LUNCH));
    h.all_apps();
    h.drag(0, -120, 200);
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(1000);
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Spotify));
}

#[test]
fn the_light_goes_down_when_nobody_looks_and_up_for_a_finger_or_a_timer() {
    let mut h = left_alone();
    h.wait(5000);
    let dim = h.shell.light();
    h.shell.input(Input::Turn(1));
    h.wait(1000);
    let bright = h.shell.light();
    assert!(dim <= 24 && bright >= 75, "{dim}, then {bright}");
    h.shell.event(Event::SetTimer(300));
    h.wait(70_000);
    assert_eq!(h.shell.view(), View::Idle);
    assert!(h.shell.light() >= 75);
}

#[test]
fn a_title_too_long_to_keep_is_still_the_same_song() {
    let mut h = Hand::new("spotify");
    let title = "La la la ".repeat(20);
    let song = Event::Track { source: Source::Spotify, title: &title, by: "B", art: None, state: State::Playing };
    h.shell.event(song);
    let songs = h.shell.services.playback.songs;
    h.shell.event(song);
    assert_eq!(h.shell.services.playback.songs, songs);
}


/// In the Spotify app, with nothing playing.
fn signed_in(lists: &[&str]) -> Hand {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Codes(CODES));
    h.shell.event(Event::Account(if lists.is_empty() { Account::Nobody } else { Account::Someone }));
    let all: Vec<_> = (0..).zip(lists).map(|(id, title)| Playlist { id, title, about: "", whose: 1 }).collect();
    h.shell.event(Event::Playlists { people: &["Ida"], lists: &all });
    h.shell.open(Module::Spotify);
    h.wait(500);
    h
}

fn shows_code(h: &mut Hand) -> bool {
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    l.cmds().iter().any(|c| matches!(c.shape, Shape::Code { .. }))
}

fn says(h: &mut Hand, text: &str) -> bool {
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    let hash = hash(text);
    l.cmds().iter().any(|c| matches!(c.shape, Shape::Text { words, .. } if words.hash == hash))
}

#[test]
fn turn_and_tap_plays_a_playlist() {
    let mut h = signed_in(&["A", "B", "C"]);
    h.shell.input(Input::Turn(2));
    h.wait(500);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayList(2))]);
    let p = &h.shell.services.playback;
    assert_eq!((p.title.as_str(), p.state), ("C", State::Loading), "it answers at once");
    // While it plays the knob is the volume again.
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.shell.input(Input::Turn(1));
    h.wait(300);
    assert!(matches!(h.actions()[..], [Action::Speakers(Order::Volume(_))]));
    // Paused, it's the first of what there is to choose.
    h.tap();
    h.wait(500);
    assert_eq!(h.actions(), [Action::Speakers(Order::Pause)]);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::Resume)]);
    h.tap();
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.actions();
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayList(0))]);
}

#[test]
fn playlists_are_a_tap_away_while_something_plays() {
    let mut h = signed_in(&["A", "B"]);
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(500);
    h.actions();
    h.tap_on("Playlists");
    assert_eq!(h.actions(), [], "it plays on");
    h.shell.input(Input::Turn(2));
    h.wait(500);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayList(1))]);
    // Left alone it goes back to what plays, and the knob to the volume.
    h.shell.event(Event::State(State::Playing));
    h.wait(300);
    h.tap_on("Playlists");
    h.wait(9_000);
    h.actions();
    h.shell.input(Input::Turn(1));
    h.wait(300);
    assert!(matches!(h.actions()[..], [Action::Speakers(Order::Volume(_))]));
}

#[test]
fn the_sides_go_to_the_next_song_and_the_one_before() {
    let mut h = Hand::new("spotify,sonos");
    h.shell.event(SONG);
    h.wait(500);
    h.tap_at(290, 162);
    h.tap_at(70, 162);
    assert_eq!(h.actions(), [Action::Speakers(Order::Skip(1)), Action::Speakers(Order::Skip(-1))]);
}

/// Forty songs lined up, the fifth of which is on. It's the speakers' part to
/// tell some of them.
fn lined_up() -> Hand {
    let mut h = Hand::new("spotify,sonos");
    h.shell.event(SONG);
    h.shell.event(Event::Queue { at: 4, of: 40 });
    h.wait(500);
    h
}

fn tell_songs(h: &mut Hand) {
    for a in h.actions() {
        let Action::Speakers(Order::Songs(around)) = a else { panic!("{a:?}") };
        let first = first_song(around);
        let names: Vec<_> = (first..40.min(first + MAX_SONGS)).map(|i| format!("Song {i}")).collect();
        let songs: Vec<_> = names.iter().map(|title| Listed { title, about: "B" }).collect();
        h.shell.event(Event::Songs { first, of: 40, songs: &songs });
    }
}

#[test]
fn a_song_further_on_can_be_chosen() {
    let mut h = lined_up();
    h.tap_on("Songs");
    assert_eq!(h.shell.view(), View::Songs);
    tell_songs(&mut h);
    for _ in 0..15 {
        h.shell.input(Input::Turn(2));
        h.wait(100);
        tell_songs(&mut h);
    }
    h.wait(500);
    h.tap_on("Song 34");
    assert_eq!(h.actions(), [Action::Speakers(Order::PlaySong(34))]);
    let p = &h.shell.services.playback;
    assert_eq!((h.shell.view(), p.title.as_str(), p.state), (View::App, "Song 34", State::Loading));
}

#[test]
fn songs_a_phone_plays_can_t_be_looked_through() {
    let mut h = lined_up();
    h.shell.event(Event::Queue { at: 0, of: 0 });
    h.tap_at(180, 314);
    assert_eq!(h.shell.view(), View::App);
}

#[test]
fn without_anyone_signed_in_there_is_a_code_and_it_stays_a_while() {
    let mut h = signed_in(&[]);
    h.shell.event(Event::Time(LUNCH));
    assert!(shows_code(&mut h));
    h.wait(60_000);
    assert!(shows_code(&mut h), "the clock gives them time");
    assert!(h.shell.light() > 75, "and a camera the light");
    h.shell.event(Event::Account(Account::Busy));
    h.wait(300);
    assert!(!shows_code(&mut h));
    h.shell.event(Event::Account(Account::Failed));
    h.wait(300);
    assert!(shows_code(&mut h), "for another try");
    h.wait(200_000);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn signing_in_is_a_tap_away_from_a_song() {
    let mut h = signed_in(&[]);
    h.shell.event(SONG);
    h.wait(500);
    assert!(!shows_code(&mut h));
    h.tap_on("Sign in");
    assert!(shows_code(&mut h));
    h.tap();
    assert!(!shows_code(&mut h));
    assert_eq!(h.actions(), []);
}

#[test]
fn other_stations_are_a_button_away_while_one_plays() {
    let mut h = Hand::new("radio,sonos");
    h.shell.event(Event::Track { source: Source::Station(3), title: STATIONS[3].name, by: "", art: None, state: State::Playing });
    h.wait(500);
    h.shell.input(Input::Turn(1));
    assert!(matches!(actions(&mut h)[..], [Action::Speakers(Order::Volume(_))]));
    h.wait(3000);
    let start = |h: &mut Hand| {
        h.tap_on("Stations");
        h.shell.input(Input::Turn(2));
        h.wait(500);
        assert_eq!(actions(h), [], "it plays on");
        let name = h.shell.services.stations[5].name;
        h.find(name);
    };
    start(&mut h);
    h.wait(9000);
    h.find("Stations");
    assert_eq!(actions(&mut h), [], "it went back by itself");
    start(&mut h);
    h.shell.input(Input::Turn(-2));
    h.wait(500);
    h.find("Playing now");
    h.tap();
    h.find("Stations");
    assert_eq!(actions(&mut h), [], "that one was on already");
    start(&mut h);
    h.tap();
    assert_eq!(actions(&mut h), [Order::PlayStation(5).into()]);
}

#[test]
fn whoever_signs_out_is_gone_with_what_only_they_play() {
    let mut h = signed_in(&[]);
    let list = |id, title, whose| Playlist { id, title, about: "Playlist", whose };
    h.shell.event(Event::Playlists { people: &["Ida", "Jonas", "Kim"], lists: &[list(1, "Ida's", 1), list(2, "Jonas's", 2), list(3, "All", 7), list(4, "Liked", 0)] });
    h.shell.event(Event::Account(Account::Someone));
    h.shell.input(Input::Turn(-1));
    h.wait(500);
    h.find("Ida, Jonas and Kim");
    h.tap();
    h.tap_on("Jonas");
    h.tap_on("Back");
    h.tap_on("Jonas");
    h.tap_on("Sign out");
    assert_eq!(actions(&mut h), [Action::SignOut(1)]);
    assert!(says(&mut h, "Ida") && says(&mut h, "Kim") && !says(&mut h, "Jonas"));
    h.drag(120, 0, 100);
    for title in ["Ida's", "All", "Liked"] {
        h.find(title);
        h.shell.input(Input::Turn(1));
        h.wait(500);
    }
    h.find("Ida and Kim");
    h.tap();
    for _ in 0..2 {
        h.tap_at(180, 102);
        h.tap_on("Sign out");
        assert_eq!(actions(&mut h), [Action::SignOut(0)]);
    }
    assert!(shows_code(&mut h), "and it starts over");
}

#[test]
fn someone_else_signs_in_after_the_last_playlist() {
    let mut h = signed_in(&["A", "B"]);
    h.shell.input(Input::Turn(2));
    h.wait(500);
    assert!(!shows_code(&mut h));
    h.tap();
    h.tap_on("Add someone");
    assert!(shows_code(&mut h));
    h.shell.input(Input::Turn(1));
    h.wait(500);
    assert!(shows_code(&mut h), "a nudge isn't a no");
    h.tap();
    assert!(!shows_code(&mut h), "never mind");
    h.tap_on("Add someone");
    h.shell.event(Event::Account(Account::Busy));
    h.wait(100);
    h.shell.event(Event::Account(Account::Someone));
    h.wait(100);
    assert!(!shows_code(&mut h));
    assert_eq!(h.actions(), []);
}

#[test]
fn a_speaker_without_spotify_says_what_to_do() {
    let mut h = signed_in(&["A"]);
    h.tap();
    h.shell.event(Event::Refused);
    h.wait(500);
    assert_eq!(h.shell.services.playback.source, Source::Nothing);
    assert!(says(&mut h, "Add Spotify in the Sonos app"));
    h.actions();
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayList(0))], "it can be tried again");
}

#[test]
fn turning_sets_how_bright_it_is_and_it_shows_at_once() {
    let mut h = Hand::new("radio");
    h.shell.open(Module::Settings);
    h.shell.event(Event::Power(Power::Battery(50)));
    h.wait(300);
    h.tap_on("Brightness");
    h.shell.input(Input::Turn(-3));
    h.wait(300);
    assert_eq!(h.shell.light(), 65);
    let kept = std::iter::from_fn(|| h.shell.services.take_action()).find_map(|a| if let Action::Prefer(p) = a { Some(p) } else { None });
    assert_eq!(kept.unwrap().light, 65);
    h.shell.input(Input::Turn(-100));
    h.wait(300);
    assert_eq!(h.shell.light(), 5, "never off");
    // Left alone it's darker, but never too dark to read.
    for (light, dim) in [(5, 5), (10, 5), (40, 12), (100, 30)] {
        h.shell.event(Event::Preferences(Preferences { light, ..Preferences::DEFAULT }));
        h.wait(70_000);
        assert_eq!(h.shell.light(), dim, "{light}");
    }
}

#[test]
fn without_a_reading_there_is_no_battery_in_the_list() {
    let mut h = Hand::new("timer");
    h.shell.open(Module::Settings);
    h.wait(300);
    // Second is what's bright, then.
    h.tap_on("Brightness");
    h.shell.input(Input::Turn(1));
    h.wait(300);
    assert_eq!(h.shell.light(), 85);
}

fn starts(h: &mut Hand, track: Event) {
    h.shell.event(track);
    h.shell.event(Event::State(State::Playing));
}

#[test]
fn what_already_plays_is_in_front_from_the_start() {
    let mut h = Hand::new("radio,sonos,spotify");
    starts(&mut h, SONG);
    h.wait(500);
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn music_waits_for_whoever_is_using_something_else() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.open(Module::Settings);
    h.shell.input(Input::Turn(1));
    h.wait(1000);
    starts(&mut h, SONG);
    for _ in 0..5 {
        h.wait(3000);
        assert_eq!(h.shell.front(), Module::Settings);
        h.shell.input(Input::Turn(1));
    }
    h.wait(6000);
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn it_goes_back_to_what_plays_once_they_are_done() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    starts(&mut h, SONG);
    h.wait(500);
    h.shell.open(Module::Settings);
    h.shell.input(Input::Turn(1));
    h.wait(55_000);
    assert_eq!(h.shell.front(), Module::Settings);
    h.wait(6_000);
    assert_eq!(h.shell.front(), Module::Spotify);
    // A timer that runs is worth watching.
    h.shell.open(Module::Timer);
    h.wait(300);
    h.tap();
    h.wait(70_000);
    assert_eq!(h.shell.front(), Module::Timer);
}

#[test]
fn it_starts_with_what_was_on_before_it_went_off() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Preferences(Preferences { app: Some(Module::Spotify), ..Preferences::DEFAULT }));
    assert_eq!(h.shell.front(), Module::Spotify);
}

#[test]
fn it_offers_the_station_and_the_timer_from_last_time() {
    let mut h = Hand::new("radio,sonos,timer");
    h.shell.event(Event::Preferences(Preferences { station: 4, minutes: 12, ..Preferences::DEFAULT }));
    h.wait(300);
    h.tap();
    assert_eq!(h.actions(), [Action::Speakers(Order::PlayStation(4))]);
    h.shell.open(Module::Timer);
    h.wait(300);
    h.tap();
    assert_eq!(h.shell.services.timer.total, 12 * 60_000);
}

#[test]
fn a_song_that_is_only_paused_leaves_the_clock_up() {
    let mut h = left_alone();
    h.shell.event(Event::Track { source: Source::Spotify, title: "A", by: "B", art: None, state: State::Paused });
    h.wait(3000);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn the_clock_takes_its_time_without_motion_too() {
    let mut h = left_alone();
    h.shell.services.preferences.calm = true;
    // Only the clock has hands.
    let hands = |h: &mut Hand| {
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        l.cmds().iter().any(|c| matches!(c.shape, Shape::Bar { .. }))
    };
    let mut changes = 0;
    let mut was = hands(&mut h);
    for _ in 0..100 {
        h.wait(300);
        let now = hands(&mut h);
        changes += (now != was) as u32;
        was = now;
    }
    assert!((1..=3).contains(&changes), "{changes} in half a minute");
}

#[test]
fn an_alarm_takes_over_from_the_assistant_and_gives_way_again() {
    let mut h = Hand::new("radio,sonos,timer,assistant");
    h.shell.event(Event::SetTimer(3));
    h.hold();
    assert_eq!(h.shell.front(), Module::Assistant);
    h.wait(2500);
    h.tap_on("Stop");
    assert!(!h.shell.services.ring.is_some() && !says(&mut h, "Stop"));
}

#[test]
fn a_timer_shows_while_it_rests_whichever_app_was_open() {
    let mut h = Hand::new("radio,sonos,timer,assistant");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::SetTimer(600));
    h.hold();
    h.tap();
    h.wait(70_000);
    assert_eq!(h.shell.view(), View::Idle);
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    assert!(l.cmds().iter().any(|c| matches!(c.shape, Shape::Ring { .. })), "its marks");
}

#[test]
fn the_bar_is_tapped_where_it_is_seen() {
    let mut h = Hand::new("timer");
    h.tap_at(180, 308);
    assert!(!h.shell.services.timer.running);
}

#[test]
fn choosing_the_app_that_is_already_there_starts_it_over() {
    let mut h = signed_in(&["A", "B"]);
    h.shell.event(SONG);
    h.shell.event(Event::State(State::Playing));
    h.wait(500);
    h.tap_on("Playlists");
    h.wait(500);
    // Only put back, it's as it was.
    h.all_apps();
    h.drag(0, 120, 200);
    h.wait(800);
    assert!(!says(&mut h, "Playlists"));
    h.all_apps();
    h.tap();
    h.wait(800);
    assert_eq!(h.shell.view(), View::App);
    assert!(says(&mut h, "Playlists"));
}

#[test]
fn a_new_timer_answers_the_one_that_rings() {
    let mut h = Hand::new("timer");
    h.shell.event(Event::SetTimer(1));
    h.wait(1500);
    h.shell.event(Event::SetTimer(60));
    assert!(!h.shell.services.ring.is_some() && h.shell.services.timer.running);
    assert!(h.actions().contains(&Action::Speakers(Order::Hush)));
}

#[test]
fn what_a_version_brings_can_be_read() {
    let mut h = Hand::new("");
    let long = "something ".repeat(40);
    let notes = ["First of all", &long, "and last"];
    h.shell.event(Event::Latest { version: "9.9.9", notes: &notes });
    h.shell.input(Input::Turn(5));
    h.wait(300);
    h.tap_on("Update");
    h.tap_on("What\u{2019}s new");
    h.wait(100);
    assert!(says(&mut h, "First of all") && !says(&mut h, "and last"));
    h.shell.input(Input::Turn(20));
    h.wait(1000);
    assert!(says(&mut h, "and last") && !says(&mut h, "First of all"));
    h.tap();
    h.wait(100);
    assert!(says(&mut h, "Version 9.9.9") && says(&mut h, "Later"));
    // Once it's installed, that's still there to read.
    h.tap_on("Later");
    h.shell.event(Event::Latest { version: shell::VERSION, notes: &notes });
    h.wait(300);
    h.tap_on("Software");
    h.wait(100);
    assert!(says(&mut h, "First of all"));
    h.tap();
    h.wait(100);
    assert!(says(&mut h, "Software"));
}

#[test]
fn of_too_much_news_the_first_is_kept_whole() {
    let mut h = Hand::new("");
    let long = "æøå ".repeat(40);
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[&*long; 16] });
    let kept: Vec<_> = h.shell.services.system.notes.iter().collect();
    assert!(kept.len() >= 7 && kept.iter().all(|n| n.ends_with('…') && n.len() <= 120), "{kept:?}");
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    assert_eq!(h.shell.services.system.notes.iter().count(), 0);
}

#[test]
fn an_update_stays_in_sight() {
    let mut h = Hand::new("radio,sonos");
    h.shell.event(Event::Time(Clock { since_midnight: 0, weekday: 0, day: 1, date: 20_452 }));
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    h.shell.open(Module::Settings);
    h.wait(500);
    h.tap_on("Update");
    h.tap_at(232, 246);
    h.shell.event(Event::Updating(10));
    h.wait(240_000);
    assert_eq!((h.shell.view(), h.shell.front(), h.shell.light()), (View::App, Module::Settings, 80));
    // Also from elsewhere, and for a while after it's over.
    h.shell.open(Module::Radio);
    h.wait(120_000);
    assert_eq!((h.shell.view(), h.shell.light()), (View::App, 80));
    h.shell.event(Event::NotUpdated(Setback::Lost));
    h.wait(50_000);
    assert_eq!((h.shell.view(), h.shell.light()), (View::App, 80));
    h.wait(20_000);
    assert_eq!(h.shell.view(), View::Idle);
}

/// With the clock as soon as they can have it.
fn hasty(ids: &str) -> Hand {
    let mut h = Hand::new(ids);
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Codes(CODES));
    h.shell.services.preferences.rest = 15;
    h
}

#[test]
fn whoever_did_something_on_their_phone_sees_that_it_worked() {
    let mut h = hasty("radio,departures");
    h.shell.event(Event::Stops(&[]));
    h.shell.open(Module::Departures);
    h.wait(100_000);
    assert!(shows_code(&mut h));
    h.shell.event(Event::Stops(&["Home"]));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.shell.input(Input::Turn(4));
    h.wait(300);
    h.tap_on("Location");
    h.wait(100_000);
    assert!(shows_code(&mut h));
    h.shell.event(Event::Place("Bergen"));
    h.wait(10_000);
    assert_eq!((h.shell.view(), h.shell.light()), (View::App, 80));
    h.find("Bergen");
    h.wait(7000);
    assert_eq!(h.shell.view(), View::Idle);
}

#[test]
fn an_answer_stays_until_it_is_read() {
    let mut h = hasty("radio,assistant");
    h.hold();
    h.shell.event(Event::Heard("Tell me a story"));
    h.tap();
    h.wait(12_000);
    h.shell.event(Event::Reply(&"Once upon a time. ".repeat(20)));
    h.wait(7000);
    assert_eq!((h.shell.view(), h.shell.front(), h.shell.light()), (View::App, Module::Assistant, 80));
    h.wait(60_000);
    assert_eq!((h.shell.view(), h.shell.front()), (View::Idle, Module::Radio));
}

#[test]
fn what_is_new_can_be_read_without_a_hand_on_it() {
    let mut h = hasty("radio");
    h.shell.event(Event::Latest { version: shell::VERSION, notes: &["Something new"] });
    h.shell.open(Module::Settings);
    h.wait(300);
    h.shell.input(Input::Turn(5));
    h.wait(300);
    h.tap_on("Software");
    h.wait(90_000);
    h.find("Something new");
    h.wait(200_000);
    assert_eq!(h.shell.view(), View::Idle, "not forever");
}

#[test]
fn a_look_lights_it_up_but_leaves_the_clock() {
    let mut h = left_alone();
    h.wait(5000);
    assert!(h.shell.light() <= 24);
    h.shell.look();
    h.wait(1000);
    assert_eq!((h.shell.view(), h.shell.light()), (View::Idle, 80));
    h.wait(70_000);
    assert!(h.shell.light() <= 24);
}

/// Nobody has been there for that long, and there's a newer version.
fn gone_for(minutes: u32, change: fn(&mut Hand)) -> Vec<Action> {
    let mut h = Hand::new("radio,sonos,timer,alarm");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    change(&mut h);
    h.wait(minutes * 60_000);
    h.actions()
}

#[test]
fn a_newer_version_installs_itself_only_when_nobody_would_notice() {
    let may = vec![Action::Unattended(true)];
    assert_eq!(gone_for(11, |_| {}), may);
    assert_eq!(gone_for(9, |_| {}), []);
    assert_eq!(gone_for(11, |h| h.shell.event(Event::Power(Power::Battery(80)))), may);
    let keeps_it: [fn(&mut Hand); 8] = [
        |h| h.shell.services.preferences.updates = false,
        |h| h.shell.event(Event::Latest { version: shell::VERSION, notes: &[] }),
        |h| h.shell.event(Event::NotUpdated(Setback::Undone)),
        |h| h.shell.event(Event::Power(Power::Battery(30))),
        |h| h.shell.event(Event::SetTimer(3600)),
        // 12:20, if that's in time for lunch.
        |h| h.shell.services.preferences.alarms[0] = Some(Alarm { minute: (LUNCH.since_midnight / 60_000) as u16 + 20, days: Days::DAILY, on: true }),
        |h| h.shell.event(Event::Track { source: Source::Station(0), title: "P3", by: "", art: None, state: State::Playing }),
        |h| h.shell.event(Event::Track { source: Source::Other, title: "TV", by: "", art: None, state: State::Playing }),
    ];
    for (i, change) in keeps_it.into_iter().enumerate() {
        assert!(!gone_for(11, change).contains(&may[0]), "{i}");
    }
}

#[test]
fn whoever_comes_back_stops_an_update_that_nobody_asked_for() {
    let mut h = Hand::new("radio");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    h.wait(700_000);
    assert_eq!(h.actions(), [Action::Unattended(true)]);
    h.shell.input(Input::Turn(1));
    h.wait(16);
    assert_eq!(h.actions(), [Action::Unattended(false)]);
}

/// Just switched on.
fn starting() -> Hand {
    let mut h = Hand { shell: Box::new(Shell::new(Modules::from_ids("radio,sonos,spotify"))), now: 0 };
    h.shell.boot();
    h.shell.event(Event::Preferences(Preferences::DEFAULT));
    h
}

/// Whether it's still starting.
fn blooms(h: &mut Hand) -> bool {
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    l.cmds().iter().any(|c| matches!(c.shape, Shape::Flower { .. }))
}

const ONLINE: Event = Event::Wifi { name: "Home", bars: 3 };

#[test]
fn the_app_shows_once_all_of_it_is_there() {
    let mut h = starting();
    for news in [ONLINE, Event::Time(LUNCH), Event::Rooms(&["Kitchen"], 1), Event::Home(Some(0))] {
        h.wait(700);
        h.shell.event(news);
    }
    h.wait(700);
    assert!(blooms(&mut h), "what plays is still to come");
    h.shell.event(Event::Track { source: Source::Spotify, title: "Song", by: "Band", art: None, state: State::Playing });
    h.wait(1500);
    assert!(!blooms(&mut h));
    assert_eq!((h.shell.view(), h.shell.front(), says(&mut h, "Song")), (View::App, Module::Spotify, true));
}

#[test]
fn it_waits_for_speakers_only_as_long_as_they_would_take() {
    let mut h = starting();
    h.shell.event(ONLINE);
    h.shell.event(Event::Time(LUNCH));
    h.wait(3500);
    assert!(blooms(&mut h));
    h.wait(2000);
    assert!(!blooms(&mut h));
}

#[test]
fn after_a_restart_they_are_back_where_they_were() {
    let again = |leave: fn(&mut Hand)| {
        let ids = "radio,sonos,spotify,lights,assistant";
        let mut h = Hand::new(ids);
        h.shell.event(Event::Time(LUNCH));
        h.shell.open(Module::Lights);
        h.wait(300);
        leave(&mut h);
        h.wait(600);
        let kept = h.shell.services.preferences;
        // By itself, or with nobody there.
        [false, true].map(|alone| {
            let mut h = Hand { shell: Box::new(Shell::new(Modules::from_ids(ids))), now: 0 };
            if alone { h.shell.event(Event::Alone { updated: false }) } else { h.shell.boot() }
            for news in [Event::Preferences(kept), ONLINE, Event::Time(LUNCH), Event::Home(Some(0)), Event::State(State::Stopped)] {
                h.shell.event(news);
            }
            h.wait(3500);
            if alone {
                h.tap();
                h.wait(500);
            }
            (h.shell.view(), h.shell.front())
        })
    };
    let (app, home) = ([(View::App, Module::Lights); 2], [(View::Launcher, Module::Lights); 2]);
    assert_eq!(again(|_| {}), app);
    assert_eq!(again(|h| h.all_apps()), home);
    assert_eq!(again(|h| h.hold()), app, "with the assistant over it");
    assert_eq!(again(|h| h.wait(300_000)), app, "at rest");
    assert_eq!(again(|h| { h.all_apps(); h.wait(300_000) }), home, "at rest, from all apps");
    assert_eq!(again(|h| h.shell.open(Module::Settings)), home);
}

#[test]
fn a_first_start_shows_all_apps() {
    let mut h = starting();
    h.shell.event(Event::Preferences(Preferences { app: Some(Module::Spotify), ..Preferences::DEFAULT }));
    for news in [ONLINE, Event::Time(LUNCH), Event::Home(Some(0)), Event::State(State::Stopped)] {
        h.shell.event(news);
    }
    h.wait(3500);
    assert_eq!((h.shell.view(), h.shell.front()), (View::Launcher, Module::Spotify));
    h.tap();
    assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Spotify));

    // The speakers took longer than it waits.
    for last in [Module::Radio, Module::Spotify] {
        let mut h = starting();
        h.shell.event(Event::Preferences(Preferences { app: Some(last), ..Preferences::DEFAULT }));
        h.shell.event(ONLINE);
        h.shell.event(Event::Time(LUNCH));
        h.wait(6000);
        assert_eq!(h.shell.view(), View::Launcher);
        h.shell.event(ON_AIR);
        h.wait(1000);
        assert_eq!((h.shell.view(), h.shell.front()), (View::App, Module::Radio), "{last:?}");
    }
}

#[test]
fn without_a_network_it_says_so_and_goes_on() {
    let mut h = starting();
    h.wait(6500);
    assert!(!says(&mut h, "Looking for Wi-Fi"));
    h.wait(1500);
    assert!(says(&mut h, "Looking for Wi-Fi"));
    h.wait(10_000);
    assert!(blooms(&mut h));
    h.wait(3000);
    assert!(!blooms(&mut h));

    // None that it knows is around, so there's less to wait for.
    let mut h = starting();
    h.wait(3000);
    h.shell.event(Event::Wifi { name: "", bars: 0 });
    h.wait(5000);
    assert!(blooms(&mut h), "it tries again");
    h.wait(5000);
    assert!(!blooms(&mut h));
}

#[test]
fn whoever_wont_wait_goes_on_without_doing_anything_else() {
    for tap in [true, false] {
        let mut h = starting();
        h.wait(1000);
        h.actions();
        if tap { h.tap() } else { h.shell.input(Input::Turn(1)) }
        h.wait(600);
        assert!(!blooms(&mut h));
        assert_eq!((h.shell.view(), h.shell.front(), h.actions()), (View::Launcher, Module::Radio, vec![]));
        assert_eq!(h.shell.services.preferences.station, 0);
    }
}

#[test]
fn a_new_knob_goes_right_on_to_its_network() {
    let mut h = starting();
    h.wait(1000);
    h.shell.event(Event::Setup(Progress::New));
    h.wait(1000);
    assert_eq!((h.shell.view(), blooms(&mut h)), (View::Setup, false));
}

#[test]
fn after_an_update_it_stays_dark_until_the_clock_is_up_and_says_so_once() {
    let back = |updated| {
        let mut h = Hand { shell: Box::new(Shell::new(Modules::from_ids("radio,sonos"))), now: 0 };
        h.shell.event(Event::Alone { updated });
        h.shell.event(Event::Preferences(Preferences::DEFAULT));
        h.wait(3000);
        assert_eq!(h.shell.light(), 0);
        h
    };
    let mut h = back(true);
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Latest { version: shell::VERSION, notes: &["Something new"] });
    h.wait(3000);
    assert_eq!((h.shell.view(), h.shell.light()), (View::Idle, 24), "as it was left");
    h.tap();
    h.tap_on("What\u{2019}s new");
    h.find("Something new");
    h.tap();
    h.tap_on("Done");
    h.wait(300);
    assert_eq!(h.shell.view(), View::Launcher);
    h.wait(70_000);
    h.tap();
    assert_eq!(h.shell.view(), View::Launcher, "they know");

    // Nobody can aim at what's dark.
    let mut h = back(true);
    h.tap();
    h.find("Updated while you were away");
    assert_eq!((h.shell.light(), h.actions()), (80, vec![]));

    let mut h = back(false);
    h.shell.event(Event::Time(LUNCH));
    h.wait(3000);
    h.tap();
    assert_eq!((h.shell.view(), h.shell.front()), (View::Launcher, Module::Radio), "it's still the old one");
}

#[test]
fn an_update_takes_some_battery_or_a_cable() {
    let mut h = Hand::new("radio");
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    h.shell.event(Event::Power(Power::Battery(29)));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.tap_on("Update");
    h.find("Charge the knob first");
    h.actions();
    h.tap_at(232, 246);
    assert_eq!(h.actions(), []);
    h.find("Settings");
    h.tap_on("Update");
    for power in [Power::Cable, Power::Battery(30), Power::Unknown] {
        h.shell.event(Event::Power(power));
        h.find("Update");
    }
    h.tap_on("Update");
    assert_eq!(h.actions(), [Action::Update]);
}

#[test]
fn settings_look_for_an_update_right_away() {
    let mut h = Hand::new("radio,sonos");
    let software = |h: &mut Hand| {
        h.shell.input(Input::Turn(7));
        h.wait(500);
    };
    h.shell.event(Event::Wifi { name: "Home", bars: 3 });
    h.shell.open(Module::Settings);
    h.wait(500);
    software(&mut h);
    h.find("Looking for updates");
    h.shell.event(Event::Latest { version: shell::VERSION, notes: &[] });
    h.shell.event(Event::Looked(true));
    h.find(&format!("{} is the latest", shell::VERSION));
    h.shell.event(Event::Looked(false));
    h.find(shell::VERSION);

    // One that turns up is there to see, unless they've gone on already.
    for (turn, seen) in [(0, true), (1, false)] {
        let mut h = Hand::new("radio,sonos");
        h.shell.event(Event::Wifi { name: "Home", bars: 3 });
        h.shell.open(Module::Settings);
        h.wait(300);
        h.shell.input(Input::Turn(turn));
        h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
        h.wait(800);
        assert_eq!(h.shows("9.9.9 is ready").is_some(), seen);
    }
}

#[test]
fn an_update_that_did_not_work_can_be_tried_again() {
    let mut h = Hand::new("radio,sonos");
    h.shell.event(Event::Latest { version: "9.9.9", notes: &[] });
    h.shell.open(Module::Settings);
    assert!(std::iter::from_fn(|| h.shell.services.take_action()).any(|a| a == Action::Newest));
    h.wait(500);
    h.tap_on("Update");
    h.tap_at(232, 246);
    h.shell.event(Event::Updating(10));
    h.shell.event(Event::NotUpdated(Setback::Lost));
    h.wait(100);
    assert!(says(&mut h, "Nothing has changed"));
    h.actions();
    h.tap_on("Try again");
    assert!(h.actions().contains(&Action::Update));
    h.shell.event(Event::Updating(10));
    h.wait(100);
    assert!(!says(&mut h, "Nothing has changed"));
}

#[test]
fn a_paused_timer_does_not_take_the_place_of_the_clock() {
    let mut h = left_alone();
    h.shell.services.start_timer(300_000);
    h.shell.services.timer.running = false;
    h.wait(40_000);
    assert_eq!(h.shell.view(), View::Idle);
    assert!(!says(&mut h, "Resume"), "a tap there only wakes the knob");
}

#[test]
fn songs_that_someone_s_phone_took_over_are_put_away() {
    let mut h = lined_up();
    h.tap_on("Songs");
    h.wait(500);
    assert_eq!(h.shell.view(), View::Songs);
    h.shell.event(Event::Queue { at: 0, of: 0 });
    // An answer that was on its way.
    tell_songs(&mut h);
    h.wait(800);
    assert_eq!(h.shell.view(), View::App);
    assert!(!says(&mut h, "Songs"));
}

#[test]
fn a_double_tap_on_the_alarm_does_not_choose_a_network() {
    let mut h = choosing();
    h.shell.event(Event::SetTimer(1));
    h.wait(2_600);
    h.quick_tap_at(180, 246);
    h.wait(100);
    h.actions();
    h.quick_tap_at(180, 246);
    h.wait(300);
    assert_eq!(h.actions(), []);
}

#[test]
fn a_playlist_without_speakers_says_so() {
    let mut h = signed_in(&["A", "B"]);
    h.shell.event(Event::Rooms(&[], 0));
    h.shell.event(Event::Wifi { name: "Home", bars: 3 });
    h.wait(100);
    assert!(says(&mut h, "No speakers. Check Wi-Fi"));
    h.tap();
    assert_eq!(h.actions(), []);
}

#[test]
fn spotify_s_absence_is_only_told_of_the_playlist_that_was_tried() {
    let mut h = signed_in(&["A", "B", "C"]);
    h.tap();
    h.shell.event(Event::Refused);
    h.wait(300);
    assert!(says(&mut h, "Add Spotify in the Sonos app"));
    h.drag(-120, 0, 120);
    h.wait(600);
    assert!(!says(&mut h, "Add Spotify in the Sonos app"));
}

#[test]
fn a_playlist_that_s_turned_down_late_is_back_in_the_middle() {
    let mut h = signed_in(&["A", "B", "C"]);
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.tap();
    h.wait(3_000);
    h.shell.event(Event::Refused);
    // The song from before is still on.
    h.shell.event(Event::Track { source: Source::Spotify, title: "Before", by: "", art: None, state: State::Playing });
    h.wait(1_000);
    assert!(says(&mut h, "Add Spotify in the Sonos app") && says(&mut h, "B"));
}

#[test]
fn a_playlist_shows_whose_it_is() {
    let mut h = Hand::new("sonos,spotify");
    h.shell.event(Event::Account(Account::Someone));
    h.shell.open(Module::Spotify);
    let list = |whose| [Playlist { id: 0, title: "A", about: "Playlist", whose }];
    h.shell.event(Event::Playlists { people: &["Ida", "Åse"], lists: &list(2) });
    h.wait(500);
    assert!(says(&mut h, "Å") && !says(&mut h, "I"), "a letter, until there's a picture");
    let small = Image::new(42, 42, &[0; 42 * 42]);
    h.shell.event(Event::Face(1, Cover { small, large: None }));
    let round = |h: &mut Hand| {
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        l.cmds().iter().filter(|c| matches!(c.shape, Shape::Scaled { image, .. } if image.round)).count()
    };
    assert!(!says(&mut h, "Å") && round(&mut h) == 1);
    // Told again, with someone else in that place.
    h.shell.event(Event::Playlists { people: &["Ida", "Åse"], lists: &list(2) });
    assert_eq!(round(&mut h), 1);
    h.shell.event(Event::Playlists { people: &["Åse", "Ida"], lists: &list(3) });
    assert!(says(&mut h, "Å") && says(&mut h, "I"));
    h.shell.event(Event::Playlists { people: &["Ida"], lists: &list(0) });
    assert!(!says(&mut h, "I") && round(&mut h) == 0, "nobody's in particular");
}

#[test]
fn a_song_that_ends_leaves_the_first_playlist_in_the_middle() {
    let mut h = signed_in(&["A", "B", "C"]);
    h.shell.event(Event::Track { source: Source::Spotify, title: "Song", by: "", art: None, state: State::Playing });
    h.wait(1_000);
    h.shell.event(Event::State(State::Stopped));
    h.wait(1_000);
    assert!(says(&mut h, "A") && !says(&mut h, "Add or sign out"));
}

#[test]
fn the_playlist_in_the_middle_stays_there_when_a_song_goes() {
    let mut h = Hand::new("radio,sonos,spotify,timer");
    h.shell.event(Event::Account(Account::Someone));
    let lists = [(0, "A"), (1, "B"), (2, "C")].map(|(id, title)| Playlist { id, title, about: "", whose: 1 });
    h.shell.event(Event::Playlists { people: &["Ida"], lists: &lists });
    h.shell.open(Module::Spotify);
    h.shell.event(Event::Track { source: Source::Spotify, title: "Song", by: "", art: None, state: State::Paused });
    h.wait(500);
    // The long way round.
    h.shell.input(Input::Turn(-2));
    h.wait(500);
    assert!(says(&mut h, "C"));
    h.shell.event(Event::State(State::Stopped));
    h.wait(500);
    assert!(says(&mut h, "C"));
}

/// As the page that installs writes it.
fn own_stations(lines: &str) -> &'static [Station] {
    let n = lines.lines().count();
    let mut list = vec![0xffffu16; (LINES + n * LOGO) / 2];
    list[LINES / 2..].fill(7);
    let bytes = unsafe { std::slice::from_raw_parts_mut(list.as_mut_ptr().cast::<u8>(), list.len() * 2) };
    bytes[..lines.len()].copy_from_slice(lines.as_bytes());
    let list = Box::leak(list.into_boxed_slice());
    let bytes = unsafe { std::slice::from_raw_parts(list.as_ptr().cast::<u8>(), list.len() * 2) };
    assert_eq!(stations::length(bytes), if lines.contains('\t') { bytes.len() } else { 0 });
    stations::read(bytes, Box::leak(Box::new([STATIONS[0]; MOST_STATIONS])))
}

#[test]
fn a_household_can_have_stations_of_its_own() {
    let own = own_stations("Jazz\thttps://jazz/live\t102030\nRock\thttp://rock\t000000\n");
    assert_eq!(own.iter().map(|s| (s.name, s.url)).collect::<Vec<_>>(), [("Jazz", "https://jazz/live"), ("Rock", "http://rock")]);
    assert_eq!(own[0].color, 0x102030);
    let mut h = Hand::new("radio,sonos");
    // It remembers one the new list doesn't have.
    h.shell.event(Event::Preferences(Preferences { station: 11, ..Preferences::DEFAULT }));
    h.shell.event(Event::Track { source: Source::Station(9), title: "x", by: "", art: None, state: State::Playing });
    h.shell.event(Event::Stations(own));
    h.wait(500);
    assert!(says(&mut h, "Jazz"));
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.tap();
    assert_eq!(h.actions().last(), Some(&Action::Speakers(Order::PlayStation(1))));
    assert!(says(&mut h, "Rock"));
}

#[test]
fn a_list_that_makes_no_sense_is_none() {
    assert_eq!(own_stations("").len(), STATIONS.len());
    assert_eq!(own_stations("garbage").len(), STATIONS.len());
}

const SEVEN: u16 = 7 * 60;

/// So many seconds past seven.
fn past_seven(weekday: u8, seconds: i32) -> Clock {
    Clock { since_midnight: ((7 * 3600 + seconds) * 1000) as u32, weekday, day: 1, date: 20_452 }
}

/// A knob with an alarm at seven, a second before that.
fn before_seven(weekday: u8, days: Days) -> Hand {
    let mut h = Hand::new("radio,sonos,timer,alarm");
    let alarms = [Some(Alarm { minute: SEVEN, days, on: true }), None, None, None];
    h.shell.event(Event::Preferences(Preferences { alarms, ..Preferences::DEFAULT }));
    h.shell.event(Event::Time(past_seven(weekday, -1)));
    h.wait(500);
    assert!(!rings(&h), "too early");
    h
}

fn rings(h: &Hand) -> bool {
    h.shell.services.ring.is_some()
}

#[test]
fn an_alarm_rings_on_its_days() {
    let (monday, friday, saturday, sunday) = (0, 4, 5, 6);
    for (day, days, expected) in [
        (monday, Days::WEEKDAYS, true),
        (friday, Days::WEEKDAYS, true),
        (saturday, Days::WEEKDAYS, false),
        (friday, Days::WEEKENDS, false),
        (sunday, Days::WEEKENDS, true),
        (sunday, Days::DAILY, true),
        (monday, Days::ONCE, true),
    ] {
        let mut h = before_seven(day, days);
        h.wait(1000);
        assert_eq!(rings(&h), expected, "{days:?} on day {day}");
        let sounds = h.actions() == [Action::Speakers(Order::Ring)];
        assert_eq!(sounds, expected);
    }
}

#[test]
fn an_alarm_for_once_is_off_after_that_and_the_others_stay_on() {
    for (days, on) in [(Days::ONCE, false), (Days::WEEKDAYS, true)] {
        let mut h = before_seven(1, days);
        h.wait(1000);
        h.tap_on("Stop");
        assert_eq!(h.shell.services.preferences.alarms[0].map(|a| a.on), Some(on));
    }
}

#[test]
fn midnight_on_sunday_is_no_place_to_lose_an_alarm() {
    let mut h = Hand::new("alarm");
    let alarms = [Some(Alarm { minute: 0, days: Days::WEEKDAYS, on: true }), None, None, None];
    h.shell.event(Event::Preferences(Preferences { alarms, ..Preferences::DEFAULT }));
    h.shell.event(Event::Time(Clock { since_midnight: 86_399_500, weekday: 6, day: 1, date: 20_452 }));
    h.wait(1000);
    assert!(rings(&h));
}

#[test]
fn an_alarm_rings_once_though_the_clock_is_set_back_or_ahead() {
    // A little, as it is now and then, and an hour when summer ends.
    for back in [-2, -3600] {
        let mut h = before_seven(1, Days::DAILY);
        h.wait(1000);
        h.tap_on("Stop");
        h.shell.event(Event::Time(past_seven(1, back)));
        h.wait(back.unsigned_abs() * 1000 + 2000);
        assert!(!rings(&h), "again, {back} s back");
    }
    // Past it.
    let mut h = before_seven(1, Days::DAILY);
    h.shell.event(Event::Time(past_seven(1, 3)));
    h.wait(16);
    assert!(rings(&h));
    // The knob was switched on after it.
    let mut h = Hand::new("alarm");
    let alarms = [Some(Alarm { minute: SEVEN, days: Days::DAILY, on: true }), None, None, None];
    h.shell.event(Event::Preferences(Preferences { alarms, ..Preferences::DEFAULT }));
    h.shell.event(Event::Time(past_seven(1, 60)));
    h.wait(1000);
    assert!(!rings(&h));
}

#[test]
fn a_snoozed_alarm_comes_back_and_leaves_the_timer_alone() {
    let mut h = before_seven(1, Days::ONCE);
    h.shell.event(Event::SetTimer(30 * 60));
    h.wait(1000);
    h.tap_on("Snooze");
    h.wait(300);
    assert!(says(&mut h, "Until 07∶09"), "what they chose");
    assert!(!rings(&h) && h.shell.services.timer.running);
    assert_eq!(h.shell.services.timer.total, 30 * 60_000);
    h.wait(8 * 60_000 + 50_000);
    assert!(!rings(&h));
    h.wait(12_000);
    assert!(rings(&h));

    h.tap_on("Snooze");
    h.shell.open(Module::Alarm);
    h.wait(2500);
    h.tap_on("Stop");
    h.wait(10 * 60_000);
    assert!(!rings(&h), "someone was up already");
}

#[test]
fn an_alarm_nobody_answers_keeps_sounding_and_then_gives_up() {
    let mut h = before_seven(1, Days::DAILY);
    h.wait(1000);
    h.actions();
    h.wait(5 * 60_000);
    assert_eq!(h.actions(), [Action::Speakers(Order::Ring)], "the same one twice takes one place in line");
    assert!(rings(&h));
    h.wait(6 * 60_000);
    h.actions();
    h.wait(3 * 60 * 60_000);
    h.find("Missed alarm");
    assert_eq!(h.shell.services.ring.as_ref().and_then(|r| r.at), Some(7 * 60));
    assert_eq!((h.shell.light() < 30, h.actions()), (true, vec![]), "it's quiet, and dark again");
    h.tap();
    assert!(!rings(&h) && h.actions().is_empty());
}

#[test]
fn a_timer_nobody_heard_says_when_it_ended() {
    let mut h = Hand::new("radio,sonos,timer");
    h.shell.event(Event::Time(past_seven(1, 0)));
    h.shell.event(Event::SetTimer(5 * 60));
    h.wait(16 * 60_000);
    h.find("Timer ended");
    assert_eq!(h.shell.services.ring.as_ref().and_then(|r| r.at), Some(7 * 60 + 5));
    h.tap_on("OK");
    assert!(!rings(&h) && h.shell.services.timer.left == 0);
}

#[test]
fn a_sleepy_tap_snoozes_an_alarm_and_says_until_when() {
    for (x, y) in [(128, 200), (180, 40), (180, 330), (128, 246)] {
        let mut h = before_seven(1, Days::DAILY);
        h.wait(1000);
        h.tap_at(x, y);
        assert!(!rings(&h) && h.shell.services.alarms.snoozed(h.now).is_some(), "at {x}, {y}");
        h.find("Rings again at 07\u{2236}09");
    }
}

#[test]
fn a_finger_scrolls_a_long_list_and_leaves_from_its_ends() {
    let mut h = Hand::new("radio,sonos,timer");
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.find("Wi-Fi");
    for _ in 0..4 {
        h.drag(0, -120, 300);
        if h.shell.view() == View::Launcher {
            break;
        }
    }
    assert_eq!(h.shell.view(), View::Launcher, "at the end there's nothing left to scroll");
    h.shell.open(Module::Settings);
    h.shell.input(Input::Turn(-20));
    h.wait(800);
    h.drag(0, -90, 300);
    assert_eq!(h.shell.view(), View::App);
    h.drag(0, 90, 300);
    h.find("Wi-Fi");
    h.drag(0, 150, 300);
    assert_eq!(h.shell.view(), View::Timer);
}

#[test]
fn without_its_app_no_alarm_rings() {
    let mut h = before_seven(1, Days::DAILY);
    h.shell.set_modules(Modules::from_ids("radio,timer"));
    h.wait(2000);
    assert!(!rings(&h));
}

#[test]
fn an_alarm_is_set_with_a_few_turns_and_taps() {
    let mut h = Hand::new("radio,sonos,alarm");
    h.shell.event(Event::Time(past_seven(1, 0)));
    h.shell.open(Module::Alarm);
    h.wait(300);
    let first = |h: &Hand| h.shell.services.preferences.alarms[0];
    h.tap();
    h.shell.input(Input::Turn(-1));
    h.tap();
    h.shell.input(Input::Turn(-3));
    h.tap();
    h.shell.input(Input::Turn(1));
    assert_eq!(first(&h), None, "it isn't right yet");
    h.tap();
    assert_eq!(first(&h), Some(Alarm { minute: 6 * 60 + 45, days: Days::WEEKDAYS, on: true }));
    assert!(says(&mut h, "Rings in 23 h 45 min"));

    h.tap_on("Turn off");
    assert_eq!(first(&h).map(|a| a.on), Some(false));
    h.tap_on("Turn on");
    h.shell.input(Input::Turn(1));
    assert_eq!(first(&h).map(|a| (a.on, a.minute)), Some((true, 6 * 60 + 45)));
    h.tap_on("Turn off");
    h.tap_on("Delete");
    assert!(first(&h).is_some() && says(&mut h, "Hold to delete"));
    let (x, y) = h.find("Delete");
    h.shell.input(Input::Down { x, y });
    h.wait(900);
    h.shell.input(Input::Up);
    h.wait(600);
    assert!(first(&h).is_some(), "they thought better of it");
    for _ in 0..2 {
        h.shell.input(Input::Down { x, y });
        h.wait(1400);
        h.shell.input(Input::Up);
        h.wait(1500);
        assert_eq!(first(&h), None);
        h.tap_on("Deleted");
        assert!(first(&h).is_some(), "it can be had back");
    }
    h.shell.input(Input::Down { x, y });
    h.wait(7000);
    h.shell.input(Input::Up);
    assert!(first(&h).is_none() && says(&mut h, "No alarms"));
}

#[test]
fn a_swipe_takes_back_a_step_of_setting_an_alarm() {
    let mut h = before_seven(1, Days::DAILY);
    h.shell.event(Event::Time(past_seven(1, -600)));
    h.shell.open(Module::Alarm);
    h.wait(300);
    h.tap_on("Every day");
    h.tap_on("Change");
    h.shell.input(Input::Turn(2));
    h.tap();
    h.drag(120, 0, 150);
    assert!(says(&mut h, "Tap to set the minutes"));
    h.drag(120, 0, 150);
    assert!(says(&mut h, "Change"));
    h.drag(120, 0, 150);
    assert!(says(&mut h, "New alarm"));
    assert_eq!(h.shell.services.preferences.alarms[0].map(|a| a.minute), Some(SEVEN));
}

/// A stop with two lines: one in 4 and 14 minutes, one in 90 seconds.
fn at_the_stop() -> Hand {
    let mut h = Hand::new("radio,departures");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Stops(&["Home", "Work"]));
    h.shell.open(Module::Departures);
    h.wait(300);
    assert_eq!(h.actions(), [Action::Leaving(0)]);
    let at = |ms: &[u32]| std::array::from_fn(|i| ms.get(i).map(|ms| LUNCH.since_midnight + ms));
    let line = |line, to, at| Departure { line, to, color: 0, ink: 0xffff, at };
    h.shell.event(Event::Leaving(0, Some(&[line("11", "North", at(&[270_000, 870_000])), line("31", "South", at(&[90_000]))])));
    h.wait(100);
    h
}

#[test]
fn departures_count_down_and_make_way_for_the_next() {
    let mut h = at_the_stop();
    assert!(says(&mut h, "4 min") && says(&mut h, "1 min"));
    let later = |h: &mut Hand, ms| {
        h.shell.event(Event::Time(Clock { since_midnight: LUNCH.since_midnight + ms, ..LUNCH }));
        h.wait(100);
    };
    later(&mut h, 60_000);
    assert!(says(&mut h, "3 min") && says(&mut h, "Now"));
    later(&mut h, 120_000);
    assert!(!says(&mut h, "South"), "it has left");
    later(&mut h, 280_000);
    assert!(says(&mut h, "9 min"));
}

#[test]
fn the_soonest_departure_is_on_top_and_makes_way_once_it_left() {
    let mut h = Hand::new("radio,departures");
    let noon = LUNCH.since_midnight;
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Stops(&["Home"]));
    h.shell.open(Module::Departures);
    h.wait(300);
    let line = |line, to, at: [u32; 2]| Departure { line, to, color: 0, ink: 0xffff, at: [Some(noon + at[0]), Some(noon + at[1]), None] };
    let night = [line("11", "Harbor", [5_580_000, 9_000_000]), line("11", "Hill", [6_780_000, 9_000_000]), line("12", "Hill", [310_000, 7_000_000])];
    h.shell.event(Event::Leaving(0, Some(&night)));
    h.wait(100);
    let mut top = |after: u32| {
        h.shell.event(Event::Time(Clock { since_midnight: noon + after, ..LUNCH }));
        h.wait(100);
        // The first row.
        h.shell.input(Input::Down { x: 180, y: 102 });
        h.shell.input(Input::Up);
        h.wait(300);
        let which = ["11", "12"].map(|line| says(&mut h, line));
        h.tap();
        h.wait(300);
        which
    };
    assert_eq!(top(0), [false, true]);
    assert_eq!(top(400_000), [true, false], "that one has left");
}

#[test]
fn someone_who_looks_gets_the_latest_and_nobody_else_asks() {
    let mut h = at_the_stop();
    h.actions();
    for _ in 0..4 {
        h.shell.input(Input::Turn(1));
        h.wait(16_000);
    }
    assert_eq!(h.actions(), [Action::Leaving(0)], "the same one twice takes one place in line");
    h.shell.open(Module::Radio);
    h.wait(1000);
    h.actions();
    h.wait(120_000);
    assert_eq!(h.actions(), []);
}

#[test]
fn a_departure_can_be_kept_in_sight() {
    let mut h = at_the_stop();
    h.tap_on("South");
    assert!(says(&mut h, "31") && !says(&mut h, "North"));
    h.shell.input(Input::Turn(1));
    h.wait(300);
    assert!(says(&mut h, "North") && says(&mut h, "4"));
    let new = Departure { line: "1", to: "East", color: 0, ink: 0xffff, at: [Some(LUNCH.since_midnight + 600_000), None, None] };
    let north = Departure { line: "11", to: "North", ..new };
    h.shell.event(Event::Leaving(0, Some(&[new, north])));
    h.wait(100);
    assert!(says(&mut h, "North"), "another line came in before it");
    h.tap();
    h.tap_on("Home");
    h.tap_on("Work");
    assert!(h.actions().contains(&Action::Leaving(1)));
    // What was asked of the other stop comes late.
    h.shell.event(Event::Leaving(0, Some(&[])));
    h.wait(100);
    assert!(says(&mut h, "Looking"));
    h.shell.event(Event::Leaving(1, None));
    h.wait(100);
    assert!(says(&mut h, "No answer"));
}

#[test]
fn a_stop_added_with_a_phone_is_there_at_once() {
    let mut h = Hand::new("radio,departures");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Codes(CODES));
    h.shell.event(Event::Stops(&[]));
    h.shell.open(Module::Departures);
    h.wait(300);
    assert!(says(&mut h, "Scan to add a stop"));
    h.shell.event(Event::Stops(&["Home"]));
    h.wait(100);
    assert!(says(&mut h, "Home"));
    assert_eq!(h.actions(), [Action::Leaving(0)]);
    h.tap_on("Home");
    h.tap_on("Add or remove");
    h.shell.event(Event::Stops(&[]));
    h.wait(100);
    assert!(says(&mut h, "Scan to add a stop"));
}

const fn episode(id: u32, title: &'static str, ago: u32) -> Episode<'static> {
    Episode { id, title, date: LUNCH.date - ago, minutes: 90 }
}

const BIRDS: Show = Show { id: 1, title: "Birds", latest: episode(11, "Owls", 0) };
const BOATS: Show = Show { id: 2, title: "Boats", latest: episode(21, "Knots", 8) };

fn podcasts() -> Hand {
    let mut h = Hand::new("radio,sonos,spotify,podcasts");
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(Event::Account(Account::Someone));
    h.shell.event(Event::Shows(&[BIRDS, BOATS]));
    h.shell.open(Module::Podcasts);
    h.wait(500);
    h
}

fn actions(h: &mut Hand) -> Vec<Action> {
    std::iter::from_fn(|| h.shell.services.take_action()).filter(|a| !matches!(a, Action::Haptic(_) | Action::Prefer(_))).collect()
}

#[test]
fn a_tap_plays_the_latest_episode_and_another_pauses_it() {
    let mut h = podcasts();
    h.find("Today, 1 h 30 min");
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.find("Last week, 1 h 30 min");
    actions(&mut h);
    h.tap();
    assert_eq!(actions(&mut h), [Order::PlayList(21).into()]);
    h.find("Knots");
    h.shell.event(Event::Track { source: Source::Podcast, title: "Knots", by: "Boats", art: None, state: State::Playing });
    assert_eq!(h.shell.view(), View::App);
    h.tap();
    assert_eq!(actions(&mut h), [Order::Pause.into()]);
}

#[test]
fn a_podcast_goes_on_from_where_they_left_it() {
    let mut h = podcasts();
    let left = |id, title, show, left| Unfinished { id, title, show, left };
    h.shell.event(Event::Unfinished(&[left(12, "Gulls", "Birds", 65), left(21, "Knots", "Boats", 12)]));
    h.wait(100);
    h.find("Gulls");
    h.find("Continue, 1 h 5 min left");
    h.shell.input(Input::Turn(2));
    h.wait(500);
    h.find("Last week, 12 min left");
    h.shell.input(Input::Turn(-2));
    h.wait(500);
    actions(&mut h);
    h.tap_on("Episodes");
    assert_eq!(actions(&mut h), [Action::Episodes(1)]);
    h.drag(120, 0, 100);
    h.tap();
    assert_eq!(actions(&mut h), [Order::PlayList(12).into()]);
    // What plays isn't something to go on with.
    h.shell.event(Event::Track { source: Source::Podcast, title: "Gulls", by: "Birds", art: None, state: State::Playing });
    h.wait(1000);
    h.tap_on("Podcasts");
    h.wait(500);
    assert!(!says(&mut h, "Continue, 1 h 5 min left"));
    h.shell.event(Event::State(State::Stopped));
    h.shell.event(Event::Unfinished(&[left(99, "Lost", "Not followed", 3)]));
    h.shell.open(Module::Radio);
    h.wait(300);
    h.shell.open(Module::Podcasts);
    h.wait(300);
    h.find("Lost");
    assert!(!says(&mut h, "Episodes"), "nobody knows its show");
}

#[test]
fn beside_what_plays_it_jumps_and_says_how_far() {
    let mut h = podcasts();
    h.shell.event(Event::Track { source: Source::Podcast, title: "Knots", by: "Boats", art: None, state: State::Playing });
    h.wait(800);
    actions(&mut h);
    for _ in 0..2 {
        h.tap_at(292, 162);
    }
    h.find("60");
    h.find("15");
    h.wait(2000);
    h.find("30");
    h.tap_at(68, 162);
    let far: i32 = actions(&mut h).iter().map(|a| if let Action::Speakers(Order::Jump(by)) = a { *by } else { panic!("{a:?}") }).sum();
    assert_eq!(far, 45);
}

#[test]
fn an_older_episode_is_in_the_list() {
    let mut h = podcasts();
    actions(&mut h);
    h.tap_on("Episodes");
    assert_eq!(actions(&mut h), [Action::Episodes(1)]);
    // The latest is there while the others are on their way.
    h.find("Owls");
    // What comes too late, about another, isn't shown.
    h.shell.event(Event::Episodes(2, Some(&[BOATS.latest])));
    h.find("Owls");
    h.shell.event(Event::Episodes(1, Some(&[BIRDS.latest, episode(12, "Gulls", 3), episode(13, "Terns", 400)])));
    h.wait(100);
    h.find("Sunday, 1 h 30 min");
    h.find("13 months ago, 1 h 30 min");
    h.tap_on("Gulls");
    assert_eq!(actions(&mut h), [Order::PlayList(12).into()]);
}

#[test]
fn new_episodes_leave_someone_where_they_were() {
    let mut h = podcasts();
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.shell.event(Event::Shows(&[Show { latest: episode(22, "Sails", 0), ..BOATS }, BIRDS]));
    h.wait(100);
    h.find("Boats");
    h.find("Today, 1 h 30 min");
    h.tap_on("Episodes");
    // They stopped following it.
    h.shell.event(Event::Shows(&[BIRDS]));
    h.wait(100);
    h.find("Birds");
}

#[test]
fn a_podcast_is_one_more_thing_from_spotify_without_an_app_for_them() {
    for (apps, front) in [("spotify,sonos", Module::Spotify), ("spotify,sonos,podcasts", Module::Podcasts)] {
        let mut h = Hand::new(apps);
        h.shell.event(Event::Track { source: Source::Podcast, title: "Knots", by: "Boats", art: None, state: State::Playing });
        assert_eq!(h.shell.services.music_app(), Some(front));
    }
}

#[test]
fn a_sound_plays_for_as_long_as_they_chose_and_stops_with_a_tap() {
    let mut h = Hand::new("radio,sonos,ambiance");
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(Module::Ambiance);
    h.wait(500);
    h.shell.input(Input::Turn(1));
    h.wait(500);
    h.find("Waves");
    let at = h.find("For 1 hour");
    h.tap_at(at.0, at.1);
    h.find("For 2 hours");
    actions(&mut h);
    h.tap();
    assert_eq!(actions(&mut h), [Order::PlaySound { sound: Sound::Waves, minutes: 120 }.into()]);
    h.shell.event(Event::Track { source: Source::Sound(Sound::Waves), title: "Waves", by: "", art: None, state: State::Playing });
    let (hour, minute) = (LUNCH.since_midnight / 3_600_000 + 2, LUNCH.since_midnight / 60_000 % 60);
    h.find(&format!("Until {hour:02}∶{minute:02}"));
    // Now the knob is for the volume.
    h.shell.input(Input::Turn(1));
    assert!(matches!(actions(&mut h)[..], [Action::Speakers(Order::Volume(_))]));
    h.wait(3000);
    h.tap();
    assert_eq!(actions(&mut h), [Order::Pause.into()]);
}

#[test]
fn a_sound_started_elsewhere_comes_to_the_front() {
    let mut h = Hand::new("radio,sonos,ambiance");
    h.shell.event(Event::Track { source: Source::Sound(Sound::Fire), title: "Fireplace", by: "", art: None, state: State::Playing });
    h.wait(1000);
    assert_eq!(h.shell.front(), Module::Ambiance);
    h.find("Fireplace");
}

#[test]
fn a_tap_a_little_off_a_pill_still_opens_what_it_says() {
    for (dx, dy) in [(0, -20), (0, 23), (-48, 0), (48, 0)] {
        let mut h = Hand::new("radio,sonos,ambiance");
        h.shell.open(Module::Ambiance);
        h.wait(500);
        let (x, y) = h.find("For 1 hour");
        h.tap_at(x + dx, y + dy);
        assert!(says(&mut h, "For 2 hours"), "{dx} {dy} off");
    }
}

#[test]
fn a_tap_on_the_end_of_a_title_does_not_skip_the_song() {
    let mut h = lined_up();
    h.actions();
    h.tap_at(50, 252);
    assert_eq!(h.actions(), [Action::Speakers(Order::Pause)]);
}

#[test]
fn snooze_is_hit_from_well_outside_of_it_but_not_from_the_middle() {
    for (x, y, snoozes) in [(62, 246, true), (128, 286, true), (128, 206, true), (170, 246, true), (180, 246, false), (128, 172, false)] {
        let mut h = Hand::new("radio,sonos,timer");
        h.shell.event(Event::SetTimer(1));
        h.wait(3000);
        h.find("Snooze");
        h.quick_tap_at(x, y);
        assert_eq!(h.shell.services.timer.left > 0, snoozes, "at {x}, {y}");
    }
}

fn lamp(name: &'static str, on: bool, level: Option<u8>) -> Lamp<'static> {
    Lamp { name, on, level, color: 0xf1e0b5, there: true, all: false, inside: false }
}

fn inside(lamp: Lamp<'static>) -> Lamp<'static> {
    Lamp { inside: true, ..lamp }
}

fn with_lamps(all: &[Lamp]) -> Hand {
    let mut h = Hand::new("lights");
    h.shell.event(Event::Codes(CODES));
    h.shell.open(Module::Lights);
    h.shell.event(Event::Lamps(Lamps::All(all)));
    h.wait(300);
    h.actions();
    h
}

fn told(h: &mut Hand) -> Option<Action> {
    h.actions().into_iter().find(|a| matches!(a, Action::Lamp(..)))
}

#[test]
fn a_room_is_switched_in_the_list_and_dimmed_with_a_turn() {
    let mut h = Hand::new("lights");
    h.shell.event(Event::Codes(CODES));
    h.shell.open(Module::Lights);
    h.wait(300);
    assert!(h.actions().contains(&Action::Lamps), "it wants to know how they are");
    h.shell.event(Event::Lamps(Lamps::Locked));
    h.wait(16);
    h.find("Scan to add your lamps");

    let all = [lamp("Office", true, Some(40)), lamp("Fan", false, None), Lamp { there: false, ..lamp("Hall", false, Some(10)) }];
    let mut h = with_lamps(&all);
    h.find("40%");
    h.tap_at(270, 102);
    assert_eq!(told(&mut h), Some(Action::Lamp(0, Dim::To(0))));
    h.tap_at(270, 102);
    assert_eq!(told(&mut h), Some(Action::Lamp(0, Dim::On)));
    // One that's only on or off, and one nobody can reach.
    h.tap_on("Fan");
    assert_eq!(told(&mut h), Some(Action::Lamp(1, Dim::On)));
    h.find("No answer");
    h.tap_on("Hall");
    h.tap_at(270, 218);
    assert_eq!(told(&mut h), None);

    // Down to the least there is, off, and up from there.
    h.tap_on("Office");
    let mut turn = |by| {
        h.shell.input(Input::Turn(by));
        h.wait(200);
        told(&mut h)
    };
    assert_eq!(turn(1), Some(Action::Lamp(0, Dim::To(45))));
    assert_eq!(turn(-12), Some(Action::Lamp(0, Dim::To(1))));
    assert_eq!(turn(-1), Some(Action::Lamp(0, Dim::To(0))));
    assert_eq!(turn(-1), None);
    assert_eq!(turn(2), Some(Action::Lamp(0, Dim::To(10))));
    h.tap();
    assert_eq!(told(&mut h), Some(Action::Lamp(0, Dim::To(0))));
    h.tap_on("Back");
    h.find("Lights");
}

#[test]
fn lights_opens_at_the_first_room() {
    let rooms = ["Attic", "Bedroom", "Hall", "Kitchen", "Living room", "Office"].map(|name| lamp(name, true, Some(40)));
    with_lamps(&rooms).find("Attic");
}

#[test]
fn a_room_opens_to_the_lamps_in_it() {
    let all = [
        lamp("Kitchen", true, Some(60)),
        inside(lamp("Ceiling", true, Some(60))),
        inside(lamp("Corner", false, Some(20))),
        lamp("Office", false, Some(40)),
        inside(lamp("Ceiling", false, Some(40))),
        inside(lamp("Desk", false, Some(40))),
    ];
    let mut h = with_lamps(&all);
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    let inner = hash("Corner");
    assert!(!l.cmds().iter().any(|c| matches!(c.shape, Shape::Text { words, .. } if words.hash == inner)), "rooms come first");
    h.tap_on("Kitchen");
    h.shell.input(Input::Turn(1));
    h.wait(300);
    assert_eq!(told(&mut h), Some(Action::Lamp(0, Dim::To(65))));
    h.tap_on("Lamps");
    h.find("65%");
    // Those that were off stay off.
    h.find("Off");
    h.tap_on("Corner");
    h.find("Tap to switch on");
    // Someone switches another room on: still the same lamp.
    let more = [&[lamp("Bedroom", true, None)][..], &all[..]].concat();
    h.shell.event(Event::Lamps(Lamps::All(&more)));
    h.wait(300);
    h.tap();
    assert_eq!(told(&mut h), Some(Action::Lamp(3, Dim::On)));
    h.tap_on("Back");
    h.tap_on("Back");
    h.find("Tap to switch off");
    h.tap_on("Back");
    h.find("Lights");
    h.find("Bedroom");
    h.shell.input(Input::Turn(9));
    h.wait(600);
    h.tap_on("Arrange rooms");
    h.find("Scan to arrange rooms");
}

fn preferred(h: &mut Hand) -> Option<Watch> {
    std::iter::from_fn(|| h.shell.services.take_action()).filter_map(|a| if let Action::Prefer(p) = a { Some(p.watch) } else { None }).last()
}

#[test]
fn the_clock_someone_chooses_is_the_one_that_comes_up() {
    let mut h = Hand::new("radio");
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.tap_on("Clock");
    h.find("Quarters");
    h.find("In use");
    h.shell.input(Input::Turn(1));
    h.wait(800);
    h.find("Tap to use");
    h.tap_at(180, 134);
    assert_eq!(preferred(&mut h), Some(Watch::Track));
    h.wait(60_000);
    let mut l = Box::new(List::new());
    h.shell.draw(&mut l);
    assert!(l.cmds().iter().any(|c| matches!(c.shape, Shape::Dial { .. })));
}

#[test]
fn the_knob_can_get_another_speaker_of_its_own() {
    let mut h = Hand::new("radio,sonos");
    h.shell.open(Module::Settings);
    h.shell.event(Event::Rooms(&["Attic", "Kitchen"], 0b10));
    h.shell.event(Event::Home(Some(1)));
    h.wait(300);
    h.shell.input(Input::Turn(7));
    h.wait(800);
    h.find("Kitchen");
    h.tap_on("Main speaker");
    h.actions();
    h.tap_on("Attic");
    assert!(h.actions().contains(&Order::Room(0).into()));
    h.find("Settings");
    h.find("Attic");
    assert_eq!(h.shell.services.playback.home, Some(0));
}

#[test]
fn a_phone_says_where_the_weather_is_from() {
    let mut h = Hand::new("radio");
    h.shell.event(Event::Codes(CODES));
    h.shell.event(Event::Place("Oslo"));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.shell.input(Input::Turn(5));
    h.wait(800);
    h.find("Oslo");
    h.tap_on("Location");
    // Typing a name takes a while.
    h.wait(100_000);
    h.find("Scan to set your town");
    h.shell.event(Event::Place("Bergen"));
    h.wait(300);
    h.find("Settings");
    h.find("Bergen");
}

#[test]
fn a_photo_from_a_phone_becomes_the_clock() {
    const PLAIN: Image = Image::new(1, 1, &[0]);
    static PICTURE: Photo = Photo { full: PLAIN, half: PLAIN, front: None };
    let photo = Event::Photo(shell::Photo { picture: &PICTURE, ink: 0xffff, low: false });
    let trial = Event::Trial(shell::Photo { picture: &PICTURE, ink: 0xffff, low: true });
    let mut h = Hand::new("radio");
    h.shell.event(Event::Codes(CODES));
    h.shell.open(Module::Settings);
    h.wait(300);
    h.tap_on("Clock");
    h.shell.input(Input::Turn(-1));
    h.wait(800);
    h.find("Tap to add yours");
    preferred(&mut h);
    h.tap_at(180, 134);
    assert_eq!(preferred(&mut h), None, "there's nothing to show yet");
    // Long enough to look for one.
    h.wait(60_000);
    h.find("Scan to add a photo");
    // Where they were a while ago doesn't matter: they look here now.
    h.wait(600_000);
    h.shell.event(trial);
    h.wait(300);
    assert_eq!((preferred(&mut h), h.shell.services.photo.is_none()), (None, true));
    h.shell.event(photo);
    h.wait(300);
    assert_eq!(preferred(&mut h), Some(Watch::Photo));
    h.find("In use");
    // A tap keeps the one they have, also right above the button.
    h.tap_on("In use");
    h.find("Settings");
    h.tap_on("Clock");
    h.tap_on("Change photo");
    h.find("Scan to add a photo");
}

#[test]
fn one_code_leads_to_all_there_is_to_set_on_a_phone() {
    let mut h = Hand::new("radio");
    h.shell.open(Module::Settings);
    h.wait(300);
    h.tap_on("My Knob");
    h.find("No network");
    h.shell.event(Event::Codes(CODES));
    h.wait(60_000);
    h.find("Scan for My Knob");
    assert!(shows_code(&mut h));
    h.tap();
    h.find("Settings on your phone");
}

const ON_AIR: Event = Event::Track { source: Source::Station(0), title: "One", by: "", art: None, state: State::Playing };

fn radio_on(ids: &str) -> Hand {
    let mut h = Hand::new(ids);
    h.shell.event(Event::Time(LUNCH));
    h.shell.event(ON_AIR);
    h.wait(1000);
    h.actions();
    h
}

#[test]
fn a_tap_on_the_code_to_sign_in_leaves_the_radio_on() {
    let mut h = radio_on("radio,sonos,spotify");
    h.shell.event(Event::Codes(CODES));
    h.shell.event(Event::Account(Account::Nobody));
    h.shell.open(Module::Spotify);
    h.wait(500);
    h.find("Scan to sign in");
    h.tap();
    assert_eq!((h.actions(), h.shell.services.playback.state), (vec![], State::Playing));
}

#[test]
fn what_plays_is_a_tap_away_from_all_apps() {
    let mut h = radio_on("radio,sonos,spotify,timer");
    h.all_apps();
    h.shell.input(Input::Turn(2));
    h.wait(500);
    h.tap_on("One");
    assert_eq!((h.shell.view(), h.shell.front(), h.actions()), (View::App, Module::Radio, vec![]));
}

#[test]
fn turning_the_clock_goes_for_the_volume_of_what_plays() {
    let mut h = radio_on("radio,sonos,spotify,timer");
    h.shell.open(Module::Timer);
    h.wait(300);
    h.all_apps();
    h.drag(0, -120, 200);
    assert_eq!(h.shell.view(), View::Idle);
    h.shell.input(Input::Turn(2));
    h.wait(500);
    assert_eq!((h.shell.view(), h.shell.front(), h.actions()), (View::App, Module::Radio, vec![]));
    h.shell.input(Input::Turn(-10));
    assert_eq!(h.actions(), [Action::Speakers(Order::Volume(0))]);
    h.wait(3000);
    h.find("Muted");
}

#[test]
fn a_swipe_to_the_right_closes_a_sheet_and_the_last_speaker_stays() {
    let mut h = radio_on("radio,sonos,timer");
    h.tap_at(180, 68);
    h.tap_at(180, 122);
    assert_eq!(h.actions(), []);
    h.find("Add another one first");
    h.drag(120, 0, 150);
    assert_eq!(h.shell.view(), View::App);
    h.drag(0, 150, 200);
    assert_eq!(h.shell.view(), View::Timer);
    h.drag(120, 0, 150);
    assert_eq!((h.shell.view(), h.shell.front(), h.actions()), (View::App, Module::Radio, vec![]));
}

#[test]
fn without_wi_fi_a_tap_goes_to_the_networks() {
    for (app, name) in [(Module::Radio, "radio"), (Module::Spotify, "spotify"), (Module::Podcasts, "podcasts"), (Module::Ambiance, "ambiance")] {
        let mut h = Hand::new(&format!("{name},sonos"));
        h.shell.event(Event::Rooms(&[], 0));
        h.shell.open(app);
        h.wait(300);
        h.tap_on("No Wi-Fi. Tap to connect");
        assert_eq!((h.shell.view(), h.actions()), (View::Setup, vec![Seek::Look.into()]), "{app:?}");
    }
}

#[test]
fn the_time_of_an_alarm_does_not_move_as_the_clock_leaves() {
    let mut h = Hand::new("radio,alarm");
    let alarms = [Some(Alarm { minute: 420, days: Days::DAILY, on: true }), None, None, None];
    h.shell.event(Event::Preferences(Preferences { alarms, ..Preferences::DEFAULT }));
    h.shell.event(Event::Time(LUNCH));
    h.wait(62_000);
    assert_eq!(h.shell.view(), View::Idle);
    h.find("07\u{2236}00");
    h.shell.input(Input::Down { x: 180, y: 180 });
    h.wait(2000);
    h.find("07\u{2236}00");
}

#[test]
fn names_leave_out_what_there_are_no_letters_for() {
    for (name, shown) in [("\u{1f525} Hot \u{1f525} \u{e5}r", "Hot \u{e5}r"), ("Party \u{1f389}", "Party")] {
        signed_in(&[name, "B"]).find(shown);
    }
}

/// In a round of Slip, with nobody turning.
fn slips() -> Hand {
    let mut h = Hand::new("timer,slip");
    h.shell.event(Event::Time(LUNCH));
    h.shell.open(Module::Slip);
    h.wait(600);
    h.find("Tap to start");
    h.tap();
    h
}

#[test]
fn a_round_ends_at_a_wall_and_the_best_time_stays() {
    let mut h = slips();
    let mut lasted = vec![];
    for _ in 0..12 {
        h.wait(20_000);
        h.find("Tap to play again");
        lasted.push(h.shell.services.preferences.best);
        h.tap();
    }
    assert!(lasted[0] > 0 && lasted.is_sorted(), "{lasted:?}");
    let saved = std::iter::from_fn(|| h.shell.services.take_action()).filter(|a| matches!(a, Action::Prefer(_))).count();
    assert!(saved < 12, "only when it's better");
}

#[test]
fn a_round_waits_while_something_else_is_in_front() {
    let mut h = slips();
    h.wait(800);
    h.all_apps();
    h.wait(20_000);
    h.tap();
    h.wait(100);
    assert_eq!(h.shell.view(), View::App);
    assert_eq!(h.shell.services.preferences.best, 0, "it would have ended by now");
}

#[test]
fn what_is_behind_an_app_is_its_own_unless_it_shows_the_music() {
    let behind = |app, plays| {
        let mut h = Hand::new("radio,sonos,spotify,departures,timer");
        if plays {
            let cover = Image::new(42, 42, &[0xf800; 42 * 42]);
            let Event::Track { source, title, by, state, .. } = SONG else { panic!() };
            h.shell.event(Event::Track { source, title, by, art: Some(cover), state });
        }
        h.shell.open(app);
        h.wait(3000);
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        (l.cmds()[0].shape, l.cmds()[0].color)
    };
    assert!(behind(Module::Spotify, true) != behind(Module::Spotify, false));
    for app in [Module::Departures, Module::Timer, Module::Settings] {
        assert!(behind(app, true) == behind(app, false), "{app:?}");
    }
    assert!(behind(Module::Departures, false) != behind(Module::Timer, false));
}

#[test]
fn the_marks_around_an_app_have_its_color_not_that_of_the_last_station() {
    let marks = |heard: bool| {
        let mut h = signed_in(&["A", "B"]);
        if heard {
            h.shell.event(ON_AIR);
            h.shell.event(Event::State(State::Paused));
        }
        h.shell.open(Module::Spotify);
        h.wait(3000);
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        l.cmds().iter().find_map(|c| if let Shape::Ring { hash, .. } = c.shape { Some(hash) } else { None }).expect("there are marks")
    };
    assert_eq!(marks(true), marks(false));
}

#[test]
fn at_home_the_light_is_that_of_the_app_in_the_middle() {
    let mut h = Hand::new("radio,spotify,timer");
    h.all_apps();
    let light = |h: &mut Hand| {
        h.wait(1000);
        let mut l = Box::new(List::new());
        h.shell.draw(&mut l);
        l.cmds().iter().find_map(|c| matches!(c.shape, Shape::Glow { .. }).then_some(c.shape)).expect("there's light")
    };
    let radio = light(&mut h);
    h.shell.input(Input::Turn(1));
    assert!(light(&mut h) != radio);
    h.shell.input(Input::Turn(-1));
    assert!(light(&mut h) == radio);
}

const fn colleague(id: u32, name: &str, pots: u16, cups: u16, streak: u16) -> Colleague<'_> {
    Colleague { id, name, tally: Some(Tally { pots, cups, balance: pots as i16 * 4 - cups as i16, streak, at_risk: false }) }
}

const TEAM: [Colleague; 4] = [colleague(7, "Amal", 1, 1, 0), colleague(8, "Ben", 0, 9, 0), colleague(9, "Cleo", 5, 2, 3), colleague(10, "Dag", 0, 0, 0)];

fn office<'a>(which: Option<u8>, people: &'a [Colleague<'a>]) -> Event<'a> {
    Event::Colleagues(Office { which, token: Token::Fine, waiting: 0, people: Some(people) })
}

fn at_the_office() -> Hand {
    let mut h = Hand::new("radio,coffee");
    h.shell.event(office(Some(0), &TEAM));
    h.shell.open(Module::Coffee);
    h.wait(300);
    assert_eq!(h.actions(), [Action::Coffee(Coffee::Look(2))], "that of who leads");
    h
}

fn turn(h: &mut Hand, by: i32) {
    h.shell.input(Input::Turn(by));
    h.wait(600);
}

fn logs(h: &mut Hand) -> Vec<Coffee> {
    let coffee = |a| if let Action::Coffee(c) = a { Some(c) } else { None };
    h.actions().into_iter().filter_map(coffee).filter(|c| !matches!(c, Coffee::Look(_))).collect()
}

#[test]
fn someone_says_what_they_drank_and_takes_it_back() {
    let mut h = at_the_office();
    assert!(says(&mut h, "Heroes") && says(&mut h, "Cleo leads"));
    turn(&mut h, 1);
    assert!(says(&mut h, "Amal") && says(&mut h, "In credit"));
    turn(&mut h, 1);
    assert!(says(&mut h, "Ben") && says(&mut h, "Mega freeloader"));
    h.tap();
    turn(&mut h, -2);
    assert!(says(&mut h, "One cup"));
    h.tap();
    assert_eq!(logs(&mut h), [Coffee::Log { who: 8, pots: 0 }]);
    h.wait(3500);
    h.tap_on("Undo");
    assert_eq!(logs(&mut h), [Coffee::Undo]);
    h.wait(600);
    h.tap();
    turn(&mut h, 6);
    assert!(says(&mut h, "Two pots"));
    h.wait(1500);
    assert_eq!(logs(&mut h), [Coffee::Log { who: 8, pots: 2 }], "they needn't say that they're done");
    h.wait(7000);
    assert!(!says(&mut h, "Undo") && says(&mut h, "Ben"), "it's on its way by then");
}

#[test]
fn a_streak_that_grew_is_what_they_hear() {
    let mut h = at_the_office();
    turn(&mut h, 3);
    assert!(says(&mut h, "3 days in a row"));
    h.tap();
    turn(&mut h, 3);
    h.tap();
    h.shell.event(office(Some(0), &[colleague(7, "Amal", 1, 1, 0), colleague(9, "Cleo", 6, 2, 4)]));
    h.wait(1000);
    assert!(says(&mut h, "Day 4 in a row!"));
    h.wait(7000);
    assert!(says(&mut h, "Cleo"), "and they're still there when others come and go");
}

#[test]
fn nothing_counts_that_nobody_poured() {
    let mut h = at_the_office();
    turn(&mut h, 1);
    h.tap();
    h.wait(300);
    assert!(says(&mut h, "Turn"));
    turn(&mut h, 2);
    h.wait(5200);
    assert!(!says(&mut h, "Turn") && says(&mut h, "Amal"));
    assert_eq!(logs(&mut h), []);
}

#[test]
fn a_tap_on_the_edge_leads_to_who_is_there() {
    let mut h = at_the_office();
    // The fourth of five places, a little to the left of the bottom.
    h.tap_at(90, 318);
    h.wait(900);
    assert!(says(&mut h, "Cleo"));
}

#[test]
fn heroes_come_in_order_and_a_tap_leads_to_them() {
    let mut h = at_the_office();
    h.tap();
    for (name, worth) in [("Cleo", "+18"), ("Amal", "+3"), ("Ben", "-9")] {
        h.wait(600);
        assert!(says(&mut h, name) && says(&mut h, worth));
        h.shell.input(Input::Turn(1));
    }
    h.wait(600);
    assert!(says(&mut h, "Change office"), "those who had none aren't there");
    turn(&mut h, 1);
    h.tap();
    h.wait(900);
    assert!(says(&mut h, "3 days in a row"));
}

#[test]
fn the_knob_has_to_know_which_office_it_is_in() {
    let mut h = Hand::new("radio,coffee");
    h.shell.event(Event::Colleagues(Office { which: None, token: Token::Fine, waiting: 0, people: None }));
    h.shell.open(Module::Coffee);
    h.wait(300);
    h.tap_on("London");
    assert_eq!(logs(&mut h), [Coffee::Office(2)]);
    h.shell.event(office(Some(2), &TEAM));
    h.wait(300);
    turn(&mut h, 1);
    h.tap();
    turn(&mut h, 9);
    assert!(says(&mut h, "One pot"), "they make one at a time there");
}

#[test]
fn only_who_asks_for_it_gets_the_coffee() {
    assert!(Modules::ALL.has(Module::Coffee));
    assert!(!Modules::LISTED.has(Module::Coffee) && !Modules::FINISHED.has(Module::Coffee));
}

#[test]
fn what_plays_goes_on_between_two_looks_at_it() {
    let mut h = Hand::new("spotify");
    let part = |h: &Hand| h.shell.services.playback.part(h.now).map(|p| (p * 100.0).round());
    let song = |title| Event::Track { source: Source::Spotify, title, by: "Someone", art: None, state: State::Playing };
    h.shell.event(song("One"));
    h.wait(100);
    assert_eq!(part(&h), None, "nobody has said yet");
    h.shell.event(Event::Along { at: 50, of: 100 });
    h.wait(10_000);
    assert_eq!(part(&h), Some(60.0));
    h.shell.event(Event::State(State::Paused));
    h.wait(20_000);
    assert_eq!(part(&h), Some(60.0));
    h.shell.event(Event::State(State::Playing));
    h.wait(10_000);
    assert_eq!(part(&h), Some(70.0));
    h.shell.event(song("Two"));
    assert_eq!(part(&h), None);
}

#[test]
fn icons_that_show_something_keep_it_fresh_while_they_can_be_seen() {
    let mut h = Hand::new("radio,lights,departures");
    h.shell.event(Event::Stops(&["Home"]));
    h.wait(40_000);
    assert!(h.actions().iter().all(|a| !matches!(a, Action::Lamps | Action::Leaving(_))));
    h.all_apps();
    let first = h.actions();
    assert!(first.contains(&Action::Lamps) && first.contains(&Action::Leaving(0)), "{first:?}");
    h.wait(35_000);
    let later = h.actions();
    assert!(later.contains(&Action::Lamps) && later.contains(&Action::Leaving(0)), "{later:?}");
}

#[test]
fn an_icon_shows_what_plays_with_a_badge_and_is_the_apps_own_after() {
    struct Nobody;
    impl shell::knob::Host for Nobody {
        fn tick(&mut self, _: &mut Shell, _: u32) -> bool {
            false
        }
    }
    let mut knob = Box::new(shell::knob::Knob::new(Nobody));
    let mut now = 0;
    let mut wait = |knob: &mut shell::knob::Knob<Nobody>, ms: u32| {
        for _ in 0..ms / 16 {
            now += 16;
            knob.frame(now);
        }
    };
    // Whether the one in the middle is the app's own, and whether it has a badge.
    let look = |knob: &mut shell::knob::Knob<Nobody>| {
        let mut l = Box::new(List::new());
        knob.shell.draw(&mut l);
        let pictures: Vec<Image> = l
            .cmds()
            .iter()
            .filter_map(|c| match c.shape {
                Shape::Scaled { cx, image, .. } if (cx - 180 * 16).abs() < 60 * 16 => Some(image),
                Shape::Picture { x, image, .. } if (100..260).contains(&x) => Some(image),
                _ => None,
            })
            .collect();
        (pictures[0].px.as_ptr() == Module::Radio.icon().px.as_ptr(), pictures.len() > 1)
    };
    knob.shell.input(Input::Down { x: 180, y: 300 });
    for y in (120..300).rev().step_by(10) {
        wait(&mut knob, 16);
        knob.shell.input(Input::Move { x: 180, y });
    }
    knob.shell.input(Input::Up);
    wait(&mut knob, 2000);
    assert_eq!(knob.shell.view(), View::Launcher);
    assert_eq!(look(&mut knob), (true, false));
    knob.shell.event(Event::Track { source: Source::Station(0), title: "News", by: "", art: None, state: State::Playing });
    wait(&mut knob, 2000);
    assert_eq!(look(&mut knob), (false, true));
    knob.shell.event(Event::State(State::Stopped));
    wait(&mut knob, 2000);
    assert_eq!(look(&mut knob), (true, false));
}
