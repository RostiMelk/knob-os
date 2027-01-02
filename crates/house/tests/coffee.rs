//! An office that isn't there, in a Sanity that isn't either.

use std::cell::{Cell, RefCell};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Mutex;

use embassy_futures::block_on;
use embassy_futures::select::{select3, Either3};
use embassy_time::{Duration, Instant, Timer};
use house::coffee::{self, PAGE, people};
use house::link::Front;
use house::net::{Answer, Ask, Net, Trouble};
use house::outside;
use house::place::Town;
use house::zone::{Date, days};
use house::{Key, Memory, json, memory};
use shell::knob::Host;
use shell::{Action, Coffee, Input, Module, Modules, Shell};

#[allow(dead_code)]
mod common;
use common::Notes;

/// They share the way to the interface.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[derive(Clone)]
struct Log {
    id: String,
    who: String,
    kind: &'static str,
    many: u32,
    at: String,
    changed: String,
    office: Option<&'static str>,
}

/// Wednesday at noon in Oslo.
const NOW: (i32, u8, u8, i64) = (2026, 12, 30, 11);

fn now() -> i64 {
    days(NOW.0, NOW.1, NOW.2) * 86_400 + NOW.3 * 3600
}

fn ago(days: i64) -> String {
    let d = Date::of(now() / 86_400 - days);
    format!("{:04}-{:02}-{:02}T09:00:00.000Z", d.year, d.month, d.day)
}

fn log(n: usize, who: &str, kind: &'static str, many: u32, days: i64) -> Log {
    Log { id: format!("log-{n:05}"), who: who.into(), kind, many, at: ago(days), changed: ago(days), office: Some("Oslo") }
}

#[derive(Default)]
struct Sanity {
    logs: RefCell<Vec<Log>>,
    /// What it got for good.
    written: RefCell<Vec<String>>,
    /// How many logs it sent, page by page.
    sent: RefCell<Vec<usize>>,
    down: Cell<bool>,
    refuses: Cell<bool>,
}

impl Sanity {
    fn of(logs: Vec<Log>) -> Sanity {
        Sanity { logs: RefCell::new(logs), ..Sanity::default() }
    }

    fn page(&self, body: &str) -> String {
        let get = |name| json::text(body, name).unwrap();
        let (query, since, office, from) = (get("query"), get("since"), get("office"), get("from"));
        let all = self.logs.borrow();
        let here: Vec<_> = all.iter().filter(|l| l.at >= since && l.office.unwrap_or("Oslo") == office).collect();
        let by = |l: &Log| if query.contains("order(_id)") { l.id.clone() } else { l.changed.clone() };
        let strict = query.contains("_id>$from");
        let mut some: Vec<_> = here.iter().filter(|l| if strict { by(l) > from } else { by(l) >= from }).collect();
        some.sort_by_key(|l| by(l));
        some.truncate(PAGE);
        self.sent.borrow_mut().push(some.len());
        let logs: Vec<_> = some
            .iter()
            .map(|l| {
                let Log { id, who, kind, many, at, changed, .. } = l;
                format!(r#"{{"_id":"{id}","personId":"{who}","kind":"{kind}","quantity":{many},"occurredAt":"{at}","_updatedAt":"{changed}"}}"#)
            })
            .collect();
        format!(r#"{{"query":"…","result":{{"of":{},"logs":[{}]}},"ms":4}}"#, here.len(), logs.join(","))
    }
}

const TEAM: &str = r#"{"result":[
    {"_id":"p-zoe","name":"Zoë Example","picture":null},
    {"_id":"p-lukasz","name":" Łukasz Example ","picture":null},
    {"_id":"p-amal","name":"amal Example","picture":"https://cdn.sanity.io/amal.jpg"}
]}"#;

impl Net for Sanity {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let body = str::from_utf8(ask.body).unwrap();
        let said = |status, body: String| Ok(Answer { status, body: body.into() });
        if !ask.url.contains(".api.sanity.io") {
            return said(404, String::new());
        }
        assert!(ask.headers.contains(&("Authorization", "Bearer secret")));
        if self.down.get() {
            return said(503, String::new());
        }
        if self.refuses.get() {
            return said(401, String::new());
        }
        if ask.url.contains("/mutate/") {
            self.written.borrow_mut().push(body.into());
            let get = |name| json::text(body, name).unwrap();
            let kind = if get("kind") == "brew" { "brew" } else { "cup" };
            let many = json::number(body, "quantity").unwrap() as u32;
            self.logs.borrow_mut().push(Log { id: get("_id"), who: get("personId"), kind, many, at: get("occurredAt"), changed: get("occurredAt"), office: Some("Oslo") });
            return said(200, "{}".into());
        }
        said(200, if ask.url.contains("r3dzy7he") { TEAM.into() } else { self.page(body) })
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        let mut answer = vec![0; 48];
        (answer[0], answer[1]) = (0x24, 3);
        answer[40..44].copy_from_slice(&((now() + 2_208_988_800) as u32).to_be_bytes());
        Some(answer)
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        Some(Ipv4Addr::LOCALHOST)
    }

    fn address(&self) -> Option<Ipv4Addr> {
        Some(Ipv4Addr::LOCALHOST)
    }
}

fn notes() -> Notes {
    let notes = Notes::default();
    notes.set(Key::Sanity, "secret");
    notes.set(Key::Office, "Oslo");
    notes
}

struct Knob {
    front: Front,
    shell: Box<Shell>,
    began: Instant,
}

impl Knob {
    fn says(&mut self, words: &str) -> bool {
        use shell::gfx::list::Shape;
        use shell::gfx::{Align, List};
        let hash = |l: &List| l.cmds().iter().filter_map(|c| if let Shape::Text { words, .. } = &c.shape { Some(words.hash) } else { None }).collect::<Vec<_>>();
        let (mut screen, mut wanted) = (Box::new(List::new()), Box::new(List::new()));
        self.shell.draw(&mut screen);
        wanted.text_at(0, 0, Align::Left, shell::assets::TEXT_16, words, 0, 32);
        hash(&screen).contains(&hash(&wanted)[0])
    }

    async fn frame(&mut self) {
        let now = self.began.elapsed().as_millis() as u32;
        self.front.tick(&mut self.shell, now);
        self.shell.tick(now);
        Timer::after(Duration::from_millis(5)).await;
    }

    async fn until(&mut self, what: &str, done: impl Fn(&mut Knob) -> bool) {
        let since = Instant::now();
        while !done(self) {
            assert!(since.elapsed() < Duration::from_secs(8), "{what}");
            self.frame().await;
        }
    }

    async fn sees(&mut self, words: &str) {
        self.until(words, |k| k.says(words)).await;
    }

    async fn tap(&mut self) {
        self.shell.input(Input::Down { x: 180, y: 180 });
        for up in [false, true] {
            if up {
                self.shell.input(Input::Up);
            }
            for _ in 0..12 {
                self.frame().await;
            }
        }
    }

    /// How much whoever made the most is ahead.
    async fn leads(&mut self, words: &str) {
        self.sees("Heroes").await;
        self.tap().await;
        self.sees(words).await;
    }

    fn does(&mut self, what: Coffee) {
        self.shell.services.act(Action::Coffee(what));
    }
}

/// What the app shows while that's the office, and someone does things there.
fn at(net: &Sanity, notes: &Notes, what: impl AsyncFnOnce(&mut Knob)) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut knob = Knob { front: Front::new(), shell: Box::new(Shell::new(Modules::from_ids("radio,coffee"))), began: Instant::now() };
    knob.shell.open(Module::Coffee);
    let town = Town::default();
    let n = Cell::new(0);
    let random = || {
        n.set(n.get() + 1);
        n.get()
    };
    let hand = async {
        what(&mut knob).await;
    };
    let done = block_on(select3(coffee::run(net, notes, random), outside::run(net, notes, &town), hand));
    assert!(matches!(done, Either3::Third(())));
}

#[test]
fn people_come_by_name_in_letters_the_knob_has() {
    let all = people(TEAM).unwrap();
    assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["amal Example", "Lukasz Example", "Zoë Example"]);
    assert_eq!(people(r#"{"error":{"description":"no"}}"#), None);
}

#[test]
fn everything_of_the_year_counts_and_then_only_what_is_new() {
    let mut logs: Vec<_> = (0..PAGE + 20).map(|n| log(n, "p-zoe", "cup", 1, 300 - n as i64 / 2)).collect();
    logs.push(log(900, "p-amal", "brew", 2, 0));
    // A weekend is no reason to start over, and neither is a day off in the office.
    logs.extend([1, 2, 5, 6].map(|days| log(900 + days, "p-amal", "brew", 1, days as i64)));
    logs.push(log(950, "p-amal", "brew", 1, 8));
    // Of last year, of another office, and from before there were others.
    logs.push(log(960, "p-amal", "brew", 9, 400));
    logs.push(Log { office: Some("London"), ..log(961, "p-amal", "brew", 9, 1) });
    logs.push(Log { office: None, ..log(962, "p-amal", "cup", 1, 1) });
    let net = Sanity::of(logs);
    at(&net, &notes(), async |knob| {
        // 6 for two at once, 4 for each of the other five, less a cup.
        knob.leads("+25").await;
        knob.tap().await;
        knob.sees("5 days in a row").await;
        assert_eq!(net.sent.take(), [PAGE, 27]);
        knob.does(Coffee::Office(2));
        knob.leads("+20").await;
        assert_eq!(net.sent.take(), [1]);
    });
}

#[test]
fn a_cup_counts_at_once_and_is_sent_once_it_cannot_be_taken_back() {
    let net = Sanity::of(vec![log(1, "p-amal", "brew", 1, 0)]);
    let notes = notes();
    at(&net, &notes, async |knob| {
        knob.leads("+4").await;
        let amal = house::coffee::people(TEAM).unwrap()[0].number();
        knob.does(Coffee::Log { who: amal, pots: 0 });
        knob.sees("+3").await;
        knob.does(Coffee::Undo);
        knob.sees("+4").await;
        let since = Instant::now();
        knob.does(Coffee::Log { who: amal, pots: 2 });
        knob.sees("+10").await;
        knob.until("it's sent", |_| !net.written.borrow().is_empty()).await;
        assert!(since.elapsed() >= coffee::TAKE_BACK);
        knob.does(Coffee::Undo);
        for _ in 0..20 {
            knob.frame().await;
        }
        assert!(knob.says("+10"), "too late for that");
    });
    let written = net.written.take();
    assert_eq!(written.len(), 1);
    let get = |name| json::text(&written[0], name).unwrap();
    assert!(written[0].starts_with(r#"{"mutations":[{"createIfNotExists":{"_type":"coffeeEvent","#) && written[0].contains(r#""quantity":2"#));
    assert_eq!(["kind", "personId", "personName", "office"].map(get), ["brew", "p-amal", "amal Example", "Oslo"]);
    assert!(get("_id").starts_with("coffee-") && get("occurredAt").starts_with("2026-12-30T11:00:0"));
    assert_eq!(notes.get(Key::Coffee).unwrap_or_default(), "");
}

#[test]
fn what_could_not_be_sent_outlives_a_restart() {
    let net = Sanity::default();
    net.down.set(true);
    let (notes, waits) = (notes(), ["coffee-1", "p-amal", "amal Example", "0", "0", "1798628400"].map(String::from));
    notes.set(Key::Coffee, &memory::pack([waits].into_iter()));
    let before = notes.get(Key::Coffee);
    at(&net, &notes, async |knob| {
        knob.until("it tried", |k| k.began.elapsed() > Duration::from_millis(300)).await;
    });
    assert_eq!(notes.get(Key::Coffee), before);
    net.down.set(false);
    at(&net, &notes, async |knob| {
        knob.until("it's sent", |_| !net.written.borrow().is_empty()).await;
        knob.leads("-1").await;
    });
    assert!(net.written.borrow()[0].contains(r#""_id":"coffee-1""#) && net.written.borrow()[0].contains("2026-12-30T11:00:00Z"));
    assert_eq!(notes.get(Key::Coffee).as_deref(), Some(""));
}

#[test]
fn a_token_that_does_not_work_says_so() {
    let net = Sanity::default();
    net.refuses.set(true);
    at(&net, &notes(), async |knob| knob.sees("Sanity said no").await);
    at(&net, &Notes::default(), async |knob| knob.sees("Not set up").await);
}
