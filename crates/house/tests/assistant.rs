use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[allow(dead_code)]
mod common;

use common::Notes;
use embassy_futures::block_on;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use embedded_io_async::{ErrorType, Read, Write};
use house::assistant::{Ears, Errand, Others, Outcome, RATE, Tuning, answer, brief, carry_out, loudness, pick, run};
use house::departures::Board;
use house::json;
use house::lights::Lamp;
use house::link::{Front, ordered};
use house::net::{Answer, Ask, Conversation, Net, Trouble};
use house::pages::{self, Reply};
use house::place::Town;
use house::socket::Socket;
use house::spotify::Desk;
use house::{Key, Memory, base64};
use shell::knob::Host;
use shell::services::Talk;
use shell::{Clock, Event, Input, Modules, Order, Shell};

fn frame(head: u8, text: &str) -> Vec<u8> {
    let mut out = vec![head];
    match text.len() {
        n @ 0..126 => out.push(n as u8),
        n => {
            out.push(126);
            out.extend((n as u16).to_be_bytes());
        }
    }
    out.extend(text.as_bytes());
    out
}

/// Takes the first frame out of what a client sent.
fn unmask(from: &mut Vec<u8>) -> Option<(u8, String)> {
    let [head, length, ..] = from[..] else { return None };
    assert!(length & 0x80 != 0, "a client has to mask");
    let wide = |n: usize| from.get(2..2 + n).map(|b| b.iter().fold(0, |all, b| all << 8 | *b as usize));
    let (start, length) = match length & 0x7f {
        126 => (4, wide(2)?),
        127 => (10, wide(8)?),
        n => (2, n as usize),
    };
    let mask: Vec<u8> = from.get(start..start + 4)?.to_vec();
    let text = from.get(start + 4..start + 4 + length)?;
    let text = text.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect();
    from.drain(..start + 4 + length);
    Some((head & 15, String::from_utf8(text).unwrap()))
}

/// The other end of a connection. It answers each text with what `with` makes
/// of it.
struct Server<F> {
    with: F,
    status: u16,
    open: bool,
    asked: Vec<u8>,
    /// In the pieces it comes in.
    coming: VecDeque<Vec<u8>>,
}

impl<F: FnMut(u8, &str) -> Vec<Vec<u8>>> Server<F> {
    fn new(status: u16, with: F) -> Server<F> {
        Server { with, status, open: false, asked: Vec::new(), coming: VecDeque::new() }
    }
}

impl<F> ErrorType for Server<F> {
    type Error = Infallible;
}

impl<F> Read for Server<F> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Infallible> {
        let mut some = loop {
            match self.coming.pop_front() {
                Some(some) => break some,
                None => Timer::after(Duration::from_millis(1)).await,
            }
        };
        let n = some.len().min(buf.len());
        buf[..n].copy_from_slice(&some[..n]);
        if n < some.len() {
            self.coming.push_front(some.split_off(n));
        }
        Ok(n)
    }
}

impl<F: FnMut(u8, &str) -> Vec<Vec<u8>>> Write for Server<F> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Infallible> {
        self.asked.extend(buf);
        if !self.open {
            if let Some(end) = self.asked.windows(4).position(|w| w == b"\r\n\r\n") {
                let head: Vec<_> = self.asked.drain(..end + 4).collect();
                assert!(String::from_utf8(head).unwrap().starts_with("GET /"));
                self.open = true;
                self.coming.push_back(format!("HTTP/1.1 {} X\r\nUpgrade: websocket\r\n\r\n", self.status).into());
            }
            return Ok(buf.len());
        }
        while let Some((kind, text)) = unmask(&mut self.asked) {
            self.coming.extend((self.with)(kind, &text));
        }
        Ok(buf.len())
    }

    async fn flush(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

#[test]
fn texts_arrive_whole_however_they_come() {
    let mut pongs = Vec::new();
    let mut server = Server::new(101, |kind, text: &str| {
        if kind != 1 {
            pongs.push((kind, text.to_string()));
            return vec![];
        }
        let long = "å".repeat(3000);
        let mut all = frame(0x89, "still there?");
        // One in three parts, and another right behind it.
        all.extend(frame(0x01, "one "));
        all.extend(frame(0x00, "and "));
        all.extend(frame(0x80, text));
        all.extend(frame(0x81, &long));
        all.chunks(7).map(<[u8]>::to_vec).collect()
    });
    block_on(async {
        let Ok(mut line) = Socket::open(&mut server, "x", "/", &[], || 0x1234_5678).await.unwrap() else { panic!() };
        line.say("two").await.unwrap();
        // Given up again and again, as when there's something to say meanwhile.
        let mut heard = Vec::new();
        while heard.len() < 2 {
            if let Either::First(text) = select(line.hear(), Timer::after(Duration::from_micros(300))).await {
                heard.push(text.unwrap());
            }
        }
        assert_eq!(heard[0], "one and two");
        assert_eq!(heard[1].chars().count(), 3000);
        line.say(&"x".repeat(70_000)).await.unwrap();
    });
    assert_eq!(pongs, [(10, "still there?".into())]);
}

#[test]
fn a_server_that_leaves_or_says_too_much_is_the_end_of_it() {
    for last in [frame(0x88, ""), vec![0x81, 127, 0, 0, 0, 0, 0x7f, 0, 0, 0]] {
        let mut server = Server::new(101, |_, _: &str| vec![last.clone()]);
        block_on(async {
            let Ok(mut line) = Socket::open(&mut server, "x", "/", &[], || 1).await.unwrap() else { panic!() };
            line.say("hi").await.unwrap();
            assert!(line.hear().await.is_err());
        });
    }
}

#[test]
fn bytes_survive_as_letters() {
    for n in 0..70 {
        let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 250) as u8).collect();
        let mut back = Vec::new();
        base64::decode(&base64::encode(&bytes), &mut back);
        assert_eq!(back, bytes);
    }
    assert_eq!(base64::encode(b"any carnal pleas"), "YW55IGNhcm5hbCBwbGVhcw==");
    assert_eq!(base64::for_address(&[0xfb, 0xff]), "-_8");
}

#[test]
fn a_quiet_room_is_far_from_a_voice() {
    let at = |loud: i16| loudness(&(0..600).map(|i| if i % 2 == 0 { loud } else { -loud }).collect::<Vec<_>>());
    assert_eq!((at(0), loudness(&[])), (0, 0));
    assert!(at(30) < 20 && at(1000) > 90 && at(1000) < 200 && at(i16::MAX) == 255);
    let steps: Vec<_> = (0..12).map(|i| at(16 << i >> 1)).collect();
    assert!(steps.is_sorted(), "{steps:?}");
}

#[test]
fn a_quiet_voice_is_turned_up_and_silence_is_zero() {
    // As the knob's microphone has it: silence at 1268, and a voice of 200 Hz.
    let voice = |i: usize, loud: f32| ((i as f32 * 200.0 / RATE as f32 * core::f32::consts::TAU).sin() * loud) as i16;
    let mut tuning = Tuning::default();
    assert!((0..RATE).all(|_| tuning.tune(1268) == 0));
    let of = |tuning: &mut Tuning, loud: f32| (0..RATE).map(|i| tuning.tune(1268 + voice(i, loud))).max().unwrap();
    assert!((760..=840).contains(&of(&mut tuning, 100.0)));
    assert_eq!(of(&mut tuning, 20_000.0), i16::MAX, "too loud is only that");
}

#[test]
fn a_name_is_found_as_it_sounds() {
    let radio = ["NRK P1", "NRK P13", "NRK P3", "P4", "Radio Rock", "A"];
    let find = |name| pick(name, radio.into_iter()).map(|i| radio[i]);
    assert_eq!(find("nrk p 3"), Some("NRK P3"));
    assert_eq!(find("P1"), Some("NRK P1"));
    assert_eq!(find("P13"), Some("NRK P13"));
    assert_eq!(find("p4 fm"), Some("P4"));
    assert_eq!(find("rock"), Some("Radio Rock"));
    assert_eq!(find("Dancing Queen by Abba"), None, "one letter of it is no name");
    assert_eq!((find(""), find("?")), (None, None));
}

fn home() -> Box<Shell> {
    let mut shell = Box::new(Shell::new(Modules::ALL));
    shell.event(Event::Wifi { name: "Home", bars: 3 });
    shell.event(Event::Time(Clock { since_midnight: 14 * 3_600_000, weekday: 2, day: 30, date: 20817 }));
    shell.event(Event::Rooms(&["Kitchen", "Office", "Living room"], 1));
    shell.event(Event::Home(Some(0)));
    shell
}

fn lamp(name: &str, inside: bool) -> Lamp {
    Lamp { name: name.into(), on: true, level: Some(40), color: 0, there: true, all: false, inside }
}

fn orders(shell: &mut Shell) -> Vec<shell::Action> {
    let mut all = Vec::new();
    while let Some(action) = shell.services.take_action() {
        if !matches!(action, shell::Action::Haptic(_) | shell::Action::Prefer(_)) {
            all.push(action);
        }
    }
    all
}

#[test]
fn it_does_what_a_finger_could() {
    let lamps = [lamp("Bedroom", false), lamp("Reading", true), lamp("Kitchen", false), lamp("Reading", true)];
    let mut shell = home();
    let mut ask = |name: &str, with: &str| {
        orders(&mut shell);
        let said = carry_out(&mut shell, &lamps, &Errand::Tool { name: name.into(), with: with.into() });
        (said, orders(&mut shell))
    };
    let done = |text: &str| Outcome::Done(text.into());

    assert_eq!(ask("set_volume", r#"{"percent":"30"}"#), (done("Volume 30%"), vec![Order::Volume(30).into()]));
    assert_eq!(ask("set_volume", r#"{"percent":140}"#).0, done("Volume 100%"));
    assert_eq!(
        ask("group_rooms", r#"{"rooms":"living room, kitchen"}"#),
        (done("Playing in Kitchen, Living room"), vec![Order::Group(0b101).into()])
    );
    let (said, asked) = ask("group_rooms", r#"{"rooms":"garage"}"#);
    assert!(matches!(said, Outcome::Told(_)) && asked.is_empty());
    let (said, asked) = ask("play_station", r#"{"station":"nrk p 3"}"#);
    assert_eq!(said, done("Playing NRK P3"));
    assert!(matches!(asked[..], [shell::Action::Speakers(Order::PlayStation(_))]), "{asked:?}");
    assert_eq!(
        ask("set_lights", r#"{"lights":"reading in kitchen","how":"off"}"#),
        (done("Reading in Kitchen: off"), vec![shell::Action::Lamp(3, shell::Dim::To(0))])
    );
    assert_eq!(ask("set_lights", r#"{"lights":"Bedroom","how":"20%"}"#).1, [shell::Action::Lamp(0, shell::Dim::To(20))]);
    assert_eq!(ask("set_alarm", r#"{"time":"7:30","days":"weekdays"}"#).0, done("Alarm at 07:30, weekdays"));
    assert_eq!(ask("cancel_alarm", r#"{"time":""}"#).0, done("Alarm at 07:30 is off"));
    assert!(matches!(ask("cancel_alarm", r#"{"time":""}"#).0, Outcome::Told(_)));
    assert_eq!(ask("set_timer", r#"{"seconds":"5400"}"#).0, done("Timer for 1 h 30 min"));
    assert!(matches!(ask("set_timer", r#"{"seconds":"0"}"#).0, Outcome::Told(_)));
    assert_eq!(ask("cancel_timer", "{}").0, done("Timer off"));
    assert!(matches!(ask("launch_rocket", "{}").0, Outcome::Told(_)));
}

#[test]
fn it_only_offers_what_the_apps_on_the_knob_can_do() {
    let few = |ids| {
        let mut shell = Box::new(Shell::new(Modules::from_ids(ids)));
        shell.event(Event::Rooms(&["Kitchen"], 1));
        shell.event(Event::Home(Some(0)));
        let brief = brief(&shell, &[]);
        let tools: Vec<_> = json::items(&brief.tools).map(|t| json::text(t, "name").unwrap()).collect();
        (tools, brief.aloud, carry_out(&mut shell, &[], &Errand::Tool { name: "set_timer".into(), with: r#"{"seconds":"60"}"#.into() }))
    };
    let (tools, aloud, went) = few("timer,assistant");
    assert_eq!((tools, aloud), (vec!["set_timer".to_string(), "cancel_timer".into()], false));
    assert!(matches!(went, Outcome::Done(_)));
    let (tools, aloud, went) = few("radio,sonos,assistant");
    assert!(tools.contains(&"set_volume".into()) && !tools.contains(&"set_timer".into()) && aloud);
    assert!(matches!(went, Outcome::Told(_)));
}

/// How much that is.
static SPOKEN: AtomicUsize = AtomicUsize::new(0);

/// Someone who says as much as OpenAI wants to hear.
struct Voice;

impl Ears for Voice {
    async fn listen(&self, mut hear: impl FnMut(&[i16])) {
        loop {
            hear(&[2000; RATE / 40]);
            SPOKEN.fetch_add(RATE / 40, Ordering::Relaxed);
            Timer::after(Duration::from_millis(2)).await;
        }
    }
}

/// OpenAI, which says these things one after the other.
struct OpenAi {
    status: u16,
    rounds: RefCell<VecDeque<String>>,
    asked: RefCell<Vec<String>>,
    /// The rest of the last one, once someone has listened to the start.
    later: RefCell<Vec<String>>,
    listened: Cell<bool>,
    /// What becomes of each connection, in turn. After that they're all fine.
    lines: RefCell<VecDeque<Fate>>,
    opened: Cell<usize>,
    /// It never notices by itself that someone has stopped talking.
    attentive: bool,
    /// How much sound has arrived, over the last one.
    sound: Cell<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Fine,
    /// It looks fine, but nothing gets through any longer.
    Dead,
}

impl Net for OpenAi {
    async fn fetch(&self, _: &Ask<'_>) -> Result<Answer, Trouble> {
        Err(Trouble::Unreachable)
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        Some(Ipv4Addr::LOCALHOST)
    }

    async fn stay(&self, host: &str, with: &mut impl Conversation) -> Result<(), Trouble> {
        assert_eq!(host, "api.openai.com");
        let (mut pieces, mut short) = (0, false);
        self.opened.set(self.opened.get() + 1);
        self.sound.set(0);
        let fate = self.lines.borrow_mut().pop_front().unwrap_or(Fate::Fine);
        let server = Server::new(self.status, |kind, text: &str| {
            if fate == Fate::Dead {
                return vec![];
            }
            if kind == 9 {
                return vec![frame(0x8a, text)];
            }
            let kind = json::text(text, "type").unwrap();
            if kind == "input_audio_buffer.append" {
                let mut sound = Vec::new();
                base64::decode(&json::text(text, "audio").unwrap(), &mut sound);
                assert!(sound.chunks(2).all(|s| s == 2000i16.to_le_bytes()));
                assert!(!short, "only what's left at the end may be");
                short = sound.len() < RATE / 5;
                pieces += 1;
                self.sound.set(self.sound.get() + sound.len() / 2);
                if !self.attentive {
                    return if pieces == 2 { vec![frame(0x81, r#"{"type":"input_audio_buffer.speech_started"}"#)] } else { vec![] };
                }
                let heard = [
                    r#"{"type":"input_audio_buffer.speech_started"}"#,
                    r#"{"type":"conversation.item.input_audio_transcription.delta","delta":"Ten \"min"}"#,
                    r#"{"type":"input_audio_buffer.speech_stopped"}"#,
                    r#"{"type":"conversation.item.input_audio_transcription.completed","transcript":"Ten \"minutes\""}"#,
                ];
                return match pieces {
                    3 => heard.iter().map(|e| e.to_string()).chain(self.next()).map(|e| frame(0x81, &e)).collect(),
                    4.. => panic!("the microphone is still on"),
                    _ => vec![],
                };
            }
            if kind == "input_audio_buffer.clear" {
                pieces = 0;
            }
            self.asked.borrow_mut().push(text.into());
            if kind == "response.create" { self.next().map(|e| frame(0x81, &e)).collect() } else { vec![] }
        });
        let mut server = Late { server, net: self };
        with.over(&mut server).await
    }
}

/// Also says what was to come later.
struct Late<'a, F> {
    server: Server<F>,
    net: &'a OpenAi,
}

impl<F> ErrorType for Late<'_, F> {
    type Error = Infallible;
}

impl<F> Read for Late<'_, F> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Infallible> {
        while self.server.coming.is_empty() {
            Timer::after(Duration::from_millis(1)).await;
            if self.net.listened.get() {
                self.server.coming.extend(self.net.later.take().iter().map(|e| frame(0x81, e)));
            }
        }
        self.server.read(buf).await
    }
}

impl<F: FnMut(u8, &str) -> Vec<Vec<u8>>> Write for Late<'_, F> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Infallible> {
        self.server.write(buf).await
    }

    async fn flush(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

/// Asks for the answer, and keeps what it gets.
struct Speaker<'a> {
    net: &'a OpenAi,
    asks: &'static [u8],
    got: Vec<u8>,
}

impl ErrorType for Speaker<'_> {
    type Error = Infallible;
}

impl Read for Speaker<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Infallible> {
        let n = self.asks.len();
        buf[..n].copy_from_slice(self.asks);
        self.asks = &[];
        Ok(n)
    }
}

impl Write for Speaker<'_> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Infallible> {
        self.got.extend(buf);
        // That's where the sound starts, after both heads.
        self.net.listened.set(self.got.ends_with(&[1, 2, 3, 4]));
        Ok(buf.len())
    }

    async fn flush(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

impl OpenAi {
    fn new(status: u16, rounds: &[&str]) -> OpenAi {
        OpenAi { status, rounds: RefCell::new(rounds.iter().map(|r| r.to_string()).collect()), asked: Default::default(), later: Default::default(), listened: Cell::new(false), lines: Default::default(), opened: Cell::new(0), attentive: true, sound: Cell::new(0) }
    }

    fn next(&self) -> impl Iterator<Item = String> {
        let round = self.rounds.borrow_mut().pop_front().unwrap();
        round.lines().map(str::to_string).collect::<Vec<_>>().into_iter()
    }
}

fn kinds(asked: &[String]) -> Vec<String> {
    asked.iter().map(|one| json::text(one, "type").unwrap()).collect()
}

fn call(name: &str, with: &str) -> String {
    format!(
        r#"{{"type":"response.created"}}
{{"type":"response.output_item.added","item":{{"type":"message","content":[],"phase":"commentary"}}}}
{{"type":"response.output_audio.delta","delta":"AAAA"}}
{{"type":"response.output_audio_transcript.delta","delta":"Sure, let me do that"}}
{{"type":"response.done","response":{{"status":"completed","output":[{{"type":"function_call","call_id":"c1","name":"{name}","arguments":{}}}]}}}}"#,
        json::quoted(with)
    )
}

fn spoken(text: &str) -> String {
    let sound = base64::encode(&[1, 2, 3, 4]);
    let (first, rest) = text.split_at(text.find(' ').unwrap());
    format!(
        "{{\"type\":\"response.created\"}}\n\
         {{\"type\":\"response.output_item.added\",\"item\":{{\"type\":\"message\",\"content\":[],\"phase\":\"final_answer\"}}}}\n\
         {{\"type\":\"response.output_audio.delta\",\"delta\":\"{sound}\"}}\n\
         {{\"type\":\"response.output_audio_transcript.delta\",\"delta\":\"{first}\"}}\n{{\"type\":\"response.output_audio.delta\",\"delta\":\"{sound}\"}}\n\
         {{\"type\":\"response.output_audio_transcript.delta\",\"delta\":\"{rest}\"}}\n\
         {{\"type\":\"response.done\",\"response\":{{\"status\":\"completed\",\"output\":[{{\"type\":\"message\",\"content\":[]}}]}}}}"
    )
}

static ONE: Mutex<()> = Mutex::new(());

/// What there is on the screen and to say after each hold. All of the knob has
/// one line to the network, so only one can talk at a time.
fn talk(net: &OpenAi, key: Option<&str>, shell: Box<Shell>, holds: usize) -> (Box<Shell>, Vec<(Talk, String, Option<usize>)>, Vec<Order>) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let notes = Notes::default();
    if let Some(key) = key {
        notes.set(Key::Openai, key);
    }
    let (desk, board, town) = (Desk::new(), Board::new(), Town::new());
    town.expect("Tomorrow: Rain".into());
    let others = Others { desk: &desk, board: &board, town: &town };
    let shell = RefCell::new(shell);
    let start = Instant::now();
    let mut ends = Vec::new();
    let interface = async {
        let mut front = Front::new();
        for _ in 0..holds {
            shell.borrow_mut().input(Input::Down { x: 180, y: 180 });
            let mut began = false;
            loop {
                assert!(start.elapsed() < Duration::from_secs(20), "it never ends");
                let mut s = shell.borrow_mut();
                s.tick(start.elapsed().as_millis() as u32);
                front.tick(&mut s, 0);
                let talk = s.services.assistant.talk;
                began |= talk == Talk::Listening;
                if began && matches!(talk, Talk::Done | Talk::Failed) && answer().is_none_or(|a| a.length().is_some()) {
                    // The last of the words are already on their way.
                    front.tick(&mut s, 0);
                    ends.push((talk, s.services.assistant.text.as_str().into(), answer().and_then(|a| a.length())));
                    s.input(Input::Up);
                    // Back to where it was held.
                    s.input(Input::Down { x: 180, y: 180 });
                    s.tick(start.elapsed().as_millis() as u32 + 16);
                    s.input(Input::Up);
                    break;
                }
                drop(s);
                Timer::after(Duration::from_millis(1)).await;
            }
        }
    };
    let mut wanted = Vec::new();
    block_on(async {
        select(interface, run(net, &notes, &Voice, others, || 7)).await;
        while let Either::First(order) = select(ordered(), Timer::after(Duration::from_millis(5))).await {
            wanted.push(order);
        }
    });
    (shell.into_inner(), ends, wanted)
}

#[test]
fn a_command_is_just_done() {
    let net = OpenAi::new(101, &[&call("set_timer", r#"{"seconds":"600"}"#)]);
    let (shell, ends, orders) = talk(&net, Some("k"), home(), 1);
    assert_eq!(ends, [(Talk::Done, "Timer for 10 min".into(), None)]);
    assert!((590..=600).contains(&shell.services.timer.seconds_left()));
    assert_eq!(orders, [Order::Ready]);
    let asked = net.asked.borrow();
    assert_eq!(kinds(&asked), ["input_audio_buffer.clear", "session.update", "conversation.item.create"], "it has nothing to add");
    let about = json::text(&asked[1], "instructions").unwrap();
    assert!(about.contains("It's Wednesday the 30., 14:00") && about.contains("The forecast: Tomorrow: Rain"), "{about}");
}

#[test]
fn a_question_is_answered_aloud_and_the_next_one_knows_of_it() {
    // It tries something first that can't be done, and is told so.
    let net = OpenAi::new(101, &[&call("cancel_timer", "{}"), &spoken("There is none"), &spoken("Still none")]);
    let (_, ends, orders) = talk(&net, Some("k"), home(), 2);
    let length = 44 + 8;
    assert_eq!(ends, [(Talk::Done, "There is none".into(), Some(length)), (Talk::Done, "Still none".into(), Some(length))]);
    assert_eq!(orders, [Order::Ready, Order::Say, Order::Hush, Order::Ready, Order::Say], "it's quiet while they talk");
    let asked = net.asked.borrow();
    assert!(asked[2].contains("function_call_output") && asked[2].contains("No timer is running."));
    assert_eq!(kinds(&asked[3..]), ["response.create", "input_audio_buffer.clear", "session.update"]);
    assert_eq!(net.opened.get(), 1, "OpenAI remembers what was said over the same connection");
}

#[test]
fn a_speaker_starts_on_an_answer_that_is_not_done() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let all = spoken("There is none");
    let (start, rest) = all.split_at(all.find("\n{\"type\":\"response.output_audio_transcript.delta\",\"delta\":\" is").unwrap());
    let (start, second) = start.rsplit_once('\n').unwrap();
    let net = OpenAi::new(101, &[start]);
    net.later.borrow_mut().extend(std::iter::once(second).chain(rest.trim().lines()).map(str::to_string));
    let (notes, desk, board, town) = (Notes::default(), Desk::new(), Board::new(), Town::new());
    notes.set(Key::Openai, "k");
    let others = Others { desk: &desk, board: &board, town: &town };
    let begun = Instant::now();
    let mut speaker = Speaker { net: &net, asks: b"GET /answer.wav HTTP/1.1\r\n\r\n", got: vec![] };
    let mut shell = home();
    let household = async {
        let mut front = Front::new();
        shell.input(Input::Down { x: 180, y: 180 });
        let interface = async {
            loop {
                shell.tick(begun.elapsed().as_millis() as u32);
                front.tick(&mut shell, 0);
                Timer::after(Duration::from_millis(1)).await;
            }
        };
        let play = async {
            assert_eq!((ordered().await, ordered().await), (Order::Ready, Order::Say));
            _ = pages::answer(&mut speaker, |_| Reply::Answer(answer().unwrap())).await;
        };
        assert!(matches!(select(play, interface).await, Either::First(())));
    };
    let went = block_on(select(select(household, run(&net, &notes, &Voice, others, || 7)), Timer::after(Duration::from_secs(10))));
    assert!(matches!(went, Either::First(_)), "it waits for all of it");
    let head = speaker.got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let text = String::from_utf8_lossy(&speaker.got[..head]);
    assert!(text.contains("audio/wav") && !text.contains("Content-Length"), "nobody knows yet: {text}");
    assert_eq!(speaker.got[head + 44..], [1, 2, 3, 4, 1, 2, 3, 4]);
}

/// A knob where someone holds the screen for so long, and talks for longer.
fn hold(net: &OpenAi, before: u64, held: u64, until: impl Fn(Talk) -> bool) -> Talk {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (notes, desk, board, town) = (Notes::default(), Desk::new(), Board::new(), Town::new());
    notes.set(Key::Openai, "k");
    let others = Others { desk: &desk, board: &board, town: &town };
    SPOKEN.store(0, Ordering::Relaxed);
    let mut shell = home();
    let start = Instant::now();
    let household = async {
        let mut front = Front::new();
        let (mut began, mut is_down) = (None, false);
        loop {
            if began.is_none() && !is_down && start.elapsed().as_millis() >= before {
                shell.input(Input::Down { x: 180, y: 180 });
                is_down = true;
            }
            shell.tick(start.elapsed().as_millis() as u32);
            front.tick(&mut shell, 0);
            let talk = shell.services.assistant.talk;
            if talk == Talk::Listening {
                began = began.or(Some(Instant::now()));
            }
            if is_down && began.is_some_and(|b| b.elapsed().as_millis() >= held) {
                shell.input(Input::Up);
                is_down = false;
            }
            if began.is_some() && until(talk) || start.elapsed() > Duration::from_secs(8) {
                return talk;
            }
            Timer::after(Duration::from_millis(1)).await;
        }
    };
    let talk = match block_on(select(household, run(net, &notes, &Voice, others, || 7))) {
        Either::First(talk) => talk,
        Either::Second(never) => never,
    };
    block_on(async { while let Either::First(_) = select(ordered(), Timer::after(Duration::from_millis(5))).await {} });
    talk
}

#[test]
fn there_is_a_connection_before_anyone_asks() {
    let net = OpenAi::new(101, &[&spoken("There is none")]);
    let talk = hold(&net, 50, 10, |talk| {
        assert_eq!(net.opened.get(), 1);
        talk == Talk::Done
    });
    assert_eq!(talk, Talk::Done);
}

#[test]
fn a_connection_that_died_unnoticed_loses_nothing() {
    let net = OpenAi::new(101, &[&spoken("There is none")]);
    net.lines.borrow_mut().push_back(Fate::Dead);
    assert_eq!(hold(&net, 50, 10, |talk| matches!(talk, Talk::Done | Talk::Failed)), Talk::Done);
    assert_eq!(net.opened.get(), 2);
}

#[test]
fn letting_go_is_the_end_of_a_question() {
    let mut net = OpenAi::new(101, &[&spoken("There is none")]);
    net.attentive = false;
    assert_eq!(hold(&net, 0, 1300, |talk| matches!(talk, Talk::Done | Talk::Failed)), Talk::Done);
    let asked = net.asked.borrow();
    assert!(asked[2].contains(r#""turn_detection":null"#), "or it would start over when it notices the silence");
    assert_eq!(kinds(&asked[2..]), ["session.update", "input_audio_buffer.commit", "response.create"]);
    assert_eq!(net.sound.get(), SPOKEN.load(Ordering::Relaxed), "all of it has to get there");
}

#[test]
fn who_lets_go_at_once_still_gets_to_talk() {
    let mut net = OpenAi::new(101, &[]);
    net.attentive = false;
    // That's a while after they let go.
    assert_eq!(hold(&net, 0, 300, |_| net.sound.get() > 8 * RATE), Talk::Listening);
}

#[test]
fn it_says_why_it_can_not() {
    let failed = |net: &OpenAi, key| talk(net, key, home(), 1).1.remove(0).1;
    assert_eq!(failed(&OpenAi::new(101, &[]), None), "Add an OpenAI key on the web");
    assert_eq!(failed(&OpenAi::new(401, &[]), Some("k")), "OpenAI doesn’t take the key");
    let broke = r#"{"type":"response.done","response":{"status":"failed","status_details":{"error":{"code":"insufficient_quota"}},"output":[]}}"#;
    assert_eq!(failed(&OpenAi::new(101, &[broke]), Some("k")), "OpenAI is out of credit");
}
