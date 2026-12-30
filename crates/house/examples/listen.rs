//! Shows what the knob would, for the speakers in this home. It only looks:
//! nothing it does can be heard.
//!
//! ```text
//! cargo run -p house --example listen -- [address of a speaker]
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::process::{Command, Stdio};
use std::time::Instant;

use embassy_futures::block_on;
use embassy_time::Duration;
use house::link::News;
use house::net::{Answer, Ask, Net, Trouble};
use house::sonos::Sonos;
use house::{Key, Memory};
use shell::Event;
use shell::assets::STATIONS;

struct Curl;

impl Net for Curl {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        let mut c = Command::new("curl");
        c.args(["-sk", "-m", "8", "-X", ask.method, "-w", "%{stderr}%{http_code}", "--data-binary", "@-", ask.url]);
        for (name, value) in ask.headers {
            c.args(["-H", &format!("{name}: {value}")]);
        }
        let run = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let mut run = run.map_err(|_| Trouble::Unreachable)?;
        run.stdin.take().unwrap().write_all(ask.body).unwrap();
        let out = run.wait_with_output().map_err(|_| Trouble::Unreachable)?;
        let status = String::from_utf8_lossy(&out.stderr).parse().unwrap_or(0);
        if status == 0 { Err(Trouble::Unreachable) } else { Ok(Answer { status, body: out.stdout }) }
    }

    async fn shout(&self, to: SocketAddrV4, text: &[u8], wait: Duration) -> Option<Vec<u8>> {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.set_read_timeout(Some(wait.into())).ok()?;
        socket.send_to(text, to).ok()?;
        let mut buffer = vec![0; 2048];
        let n = socket.recv(&mut buffer).ok()?;
        buffer.truncate(n);
        Some(buffer)
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        Some(Ipv4Addr::LOCALHOST)
    }
}

#[derive(Default)]
struct Notes(RefCell<HashMap<Key, String>>);

impl Memory for Notes {
    fn get(&self, key: Key) -> Option<String> {
        self.0.borrow().get(&key).cloned()
    }

    fn set(&self, key: Key, value: &str) {
        self.0.borrow_mut().insert(key, value.into());
    }
}

fn main() {
    let notes = Notes::default();
    if let Some(ip) = std::env::args().nth(1) {
        notes.set(Key::Speaker, &ip);
    }
    let mut sonos = Sonos::new(&Curl, notes, &|_| None, STATIONS);
    let start = Instant::now();
    while start.elapsed().as_secs() < 5 {
        block_on(sonos.tick(start.elapsed().as_millis() as u64));
        for news in sonos.news() {
            match news {
                News::Rooms(names, bits) => println!("rooms {names:?}, together {bits:#b}"),
                News::Track { source, title, by, .. } => println!("{source:?}: {title} by {by}"),
                News::Plain(Event::State(s)) => println!("{s:?}"),
                News::Plain(Event::Volume(v)) => println!("volume {v}"),
                _ => {}
            }
        }
        if let Some(url) = sonos.wanted() {
            println!("picture {url}");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
