//! Asks the assistant something that's in a file, as the knob would, and shows
//! what the knob would. Nothing can be heard. The recording has 24,000 samples a
//! second of 16 bits, and nothing else. Stops to leave from can come after it.
//!
//! ```text
//! cargo run -p house --example ask -- key.txt question.pcm NSR:StopPlace:58366=Jernbanetorget
//! ```

use std::cell::RefCell;
use std::convert::Infallible;
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use embassy_futures::block_on;
use embassy_futures::select::select;
use embassy_time::{Duration, Timer};
use embedded_io_async::{ErrorType, Read, Write};
use house::assistant::{Ears, Others, RATE, answer, run};
use house::departures::{Board, PAGE};
use house::link::Front;
use house::net::{Answer, Ask, Conversation, Net, Trouble};
use house::pages::Request;
use house::place::Town;
use house::spotify::Desk;
use house::{Key, Memory};
use shell::knob::Host;
use shell::services::Talk;
use shell::{Clock, Event, Input, Modules, Shell};

/// `openssl` does what `mbedtls` does on the knob.
struct Tunnel {
    to: ChildStdin,
    from: Receiver<Vec<u8>>,
    here: Vec<u8>,
}

impl ErrorType for Tunnel {
    type Error = Infallible;
}

impl Read for Tunnel {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Infallible> {
        while self.here.is_empty() {
            match self.from.try_recv() {
                Ok(some) => self.here = some,
                Err(TryRecvError::Empty) => Timer::after(Duration::from_millis(5)).await,
                Err(TryRecvError::Disconnected) => return Ok(0),
            }
        }
        let n = self.here.len().min(buf.len());
        buf[..n].copy_from_slice(&self.here[..n]);
        self.here.drain(..n);
        Ok(n)
    }
}

impl Write for Tunnel {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Infallible> {
        self.to.write_all(buf).unwrap();
        Ok(buf.len())
    }

    async fn flush(&mut self) -> Result<(), Infallible> {
        self.to.flush().unwrap();
        Ok(())
    }
}

struct Web;

impl Net for Web {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let mut run = Command::new("curl");
        run.args(["-sf", "-m", "12", "-X", ask.method, ask.url, "--data-binary", str::from_utf8(ask.body).unwrap()]);
        for (name, value) in ask.headers {
            run.args(["-H", &format!("{name}: {value}")]);
        }
        let came = run.output().unwrap();
        if came.status.success() { Ok(Answer { status: 200, body: came.stdout }) } else { Err(Trouble::Unreachable) }
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    async fn stay(&self, host: &str, with: &mut impl Conversation) -> Result<(), Trouble> {
        let to = format!("{host}:443");
        let mut run = Command::new("openssl")
            .args(["s_client", "-quiet", "-verify_return_error", "-servername", host, "-connect", &to])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut out = run.stdout.take().unwrap();
        let (send, from) = channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 16 * 1024];
            while let Ok(n @ 1..) = out.read(&mut buffer) {
                if send.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let came = with.over(&mut Tunnel { to: run.stdin.take().unwrap(), from, here: Vec::new() }).await;
        _ = run.kill();
        came
    }

    fn address(&self) -> Option<Ipv4Addr> {
        Some(Ipv4Addr::LOCALHOST)
    }
}

/// Hears the recording, and then silence.
struct Tape(Vec<i16>);

impl Ears for Tape {
    async fn listen(&self, mut hear: impl FnMut(&[i16])) {
        let mut next = embassy_time::Instant::now();
        for piece in self.0.chunks(RATE / 40).chain(std::iter::repeat(&[0; RATE / 40][..])) {
            hear(piece);
            next += Duration::from_millis(25);
            Timer::at(next).await;
        }
    }
}

struct Notes(String);

impl Memory for Notes {
    fn get(&self, key: Key) -> Option<String> {
        (key == Key::Openai).then(|| self.0.clone())
    }

    fn set(&self, _: Key, _: &str) {}
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let key = std::fs::read_to_string(&args[0]).unwrap();
    let tape = std::fs::read(&args[1]).unwrap();
    let tape = Tape(tape.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect());
    let long = tape.0.len() as f32 / RATE as f32;

    let mut shell = Box::new(Shell::new(Modules::ALL));
    shell.event(Event::Wifi { name: "Home", bars: 3 });
    shell.event(Event::Place("Oslo"));
    // Buses leave now.
    let now = Command::new("date").args(["+%H %M %u %d"]).output().unwrap().stdout;
    let now: Vec<u32> = str::from_utf8(&now).unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect();
    let since_midnight = (now[0] * 60 + now[1]) * 60_000;
    shell.event(Event::Time(Clock { since_midnight, weekday: now[2] as u8 - 1, day: now[3] as u8, date: 20817 }));
    // With no speaker of its own it would only write.
    shell.event(Event::Rooms(&["Kitchen", "Office"], 1));
    shell.event(Event::Home(Some(0)));
    let shell = RefCell::new(shell);
    let start = Instant::now();
    let at = || format!("{:5.2} s", start.elapsed().as_secs_f32() - long);
    let (desk, board, town) = (Desk::new(), Board::new(), Town::new());
    town.expect("Wednesday 14:00 to 20:00: Cloudy, 3°C, 0 mm. Wednesday 18:00 to 00:00: Rain, 2°C, 4.1 mm.".into());
    for stop in &args[2..] {
        let (id, name) = stop.split_once('=').unwrap();
        let body = format!("id={id}&name={name}");
        board.answer(&Request { method: "POST", path: PAGE, query: "", body: &body, bytes: body.as_bytes(), from: 0 });
    }
    let interface = async {
        let mut front = Front::new();
        let mut before = (Talk::Idle, String::new());
        let mut since = Instant::now();
        shell.borrow_mut().input(Input::Down { x: 180, y: 180 });
        loop {
            let mut shell = shell.borrow_mut();
            shell.tick(start.elapsed().as_millis() as u32);
            front.tick(&mut shell, 0);
            let now = (shell.services.assistant.talk, shell.services.assistant.text.as_str().to_string());
            if now != before {
                println!("{} {:?} {}", at(), now.0, now.1);
                before = now;
                since = Instant::now();
            }
            // It could go on.
            if matches!(before.0, Talk::Done | Talk::Failed) && since.elapsed().as_secs() >= 2 {
                let spoken = answer().and_then(|s| s.length()).map_or(0.0, |length| (length - 44) as f32 / 2.0 / RATE as f32);
                println!("{spoken:.1} s of it to say; the timer has {} s; {:?} {}", shell.services.timer.seconds_left(), shell.services.playback.state, shell.services.playback.title.as_str());
                break;
            }
            drop(shell);
            Timer::after(Duration::from_millis(16)).await;
        }
    };
    let assistant = run(&Web, Notes(key.trim().into()), &tape, Others { desk: &desk, board: &board, town: &town }, || start.elapsed().subsec_nanos());
    block_on(select(interface, assistant));
}
