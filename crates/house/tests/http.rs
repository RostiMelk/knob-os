use embassy_futures::block_on;
use embedded_io_async::{ErrorType, Read, Write};
use house::http::talk;
use house::net::{Ask, Trouble, split};
use house::pages::{Reply, answer};
use house::chime;
use house::sounds::{Piece, address};
use shell::Module;

/// Answers with a script, a few bytes at a time.
struct Wire {
    says: Vec<u8>,
    at: usize,
    heard: Vec<u8>,
}

impl ErrorType for Wire {
    type Error = core::convert::Infallible;
}

impl Read for Wire {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let n = buf.len().min(7).min(self.says.len() - self.at);
        buf[..n].copy_from_slice(&self.says[self.at..][..n]);
        self.at += n;
        Ok(n)
    }
}

impl Write for Wire {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        self.heard.extend(buf);
        Ok(buf.len())
    }

    async fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn wire(says: &str) -> Wire {
    Wire { says: says.into(), at: 0, heard: vec![] }
}

fn ask(says: &str, ask: &Ask) -> (Result<u16, Trouble>, String, String) {
    let mut wire = wire(says);
    let answer = block_on(talk(&mut wire, "a.b", "/c", ask));
    let body = answer.as_ref().map(|a| a.text().into()).unwrap_or_default();
    (answer.map(|a| a.status), body, String::from_utf8(wire.heard).unwrap())
}

#[test]
fn reads_every_kind_of_body() {
    let get = Ask::get("");
    let of = |says| {
        let (status, body, _) = ask(says, &get);
        (status, body)
    };
    assert_eq!(of("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello and more"), (Ok(200), "hello".into()));
    let chunks = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n\
        5\r\nhello\r\n10;x=y\r\n, this is longer\r\n0\r\n\r\n";
    assert_eq!(of(chunks), (Ok(200), "hello, this is longer".into()));
    assert_eq!(of("HTTP/1.0 404 Not here\r\n\r\ngone"), (Ok(404), "gone".into()));
    assert_eq!(of("HTTP/1.1 204 No Content\r\n\r\n").0, Ok(204));
}

#[test]
fn a_cut_off_answer_is_no_answer() {
    let get = Ask::get("");
    for says in ["", "HTTP/1.1 200 OK\r\nContent-Le", "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nshort", "SSH-2.0\r\n"] {
        assert_eq!(ask(says, &get).0, Err(Trouble::Garbled), "{says:?}");
    }
}

#[test]
fn an_answer_that_is_too_long_is_none() {
    let little = Ask { limit: 4, ..Ask::get("") };
    for says in ["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", "HTTP/1.0 200 OK\r\n\r\nhello"] {
        assert_eq!(ask(says, &little).0, Err(Trouble::TooLong));
    }
}

#[test]
fn asks_in_full() {
    let post = Ask { method: "POST", headers: &[("X", "y")], body: b"body", ..Ask::get("") };
    let heard = ask("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", &post).2;
    assert_eq!(heard, "POST /c HTTP/1.1\r\nHost: a.b\r\nConnection: close\r\nX: y\r\nContent-Length: 4\r\n\r\nbody");
}

#[test]
fn takes_addresses_apart() {
    assert_eq!(split("http://a.b:80/c?d=http://e"), Some(("http", "a.b", 80, "/c?d=http://e")));
    assert_eq!(split("https://a.b"), Some(("https", "a.b", 0, "/")));
    assert_eq!(split("a.b/c"), None);
}

#[test]
fn a_browser_is_understood_and_answered() {
    let mut wire = wire("POST /a?b=c HTTP/1.1\r\nHost: x\r\ncontent-length: 11\r\n\r\nname=b%C3%A5 and more");
    _ = block_on(answer(&mut wire, |r| {
        assert_eq!((r.method, r.path, r.query, r.body), ("POST", "/a", "b=c", "name=b%C3%A"));
        Reply::Json("{}".into())
    }));
    let heard = String::from_utf8(wire.heard).unwrap();
    assert!(heard.starts_with("HTTP/1.1 200 OK\r\n") && heard.contains("Content-Length: 2\r\n") && heard.ends_with("\r\n\r\n{}"));
}

#[test]
fn someone_who_hangs_up_gets_nothing() {
    for says in ["", "GET / HT", "POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nshort"] {
        let mut wire = wire(says);
        _ = block_on(answer(&mut wire, |_| panic!("they never asked")));
        assert!(wire.heard.is_empty());
    }
}

#[test]
fn speakers_get_as_much_sound_as_they_were_told() {
    let of = |method: &str| {
        let mut wire = wire(&format!("{method} /timer.wav HTTP/1.1\r\n\r\n"));
        _ = block_on(answer(&mut wire, |_| Reply::Chime));
        let head = wire.heard.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(String::from_utf8_lossy(&wire.heard[..head]).contains(&format!("Content-Length: {}\r\n", chime::LENGTH)));
        wire.heard.len() - head
    };
    assert_eq!((of("HEAD"), of("GET")), (0, chime::LENGTH));
}

#[test]
fn a_page_finds_its_style() {
    let page = house::pages::page("");
    let at = page.split_once("href=\"").unwrap().1.split_once('"').unwrap().0;
    let mut wire = wire(&format!("GET {at} HTTP/1.1\r\n\r\n"));
    _ = block_on(answer(&mut wire, |_| panic!("everyone gets it")));
    let heard = String::from_utf8_lossy(&wire.heard);
    assert!(heard.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/css") && heard.contains("Content-Encoding: gzip\r\n"));
}

#[test]
fn an_icon_is_a_picture_browsers_know() {
    let mut wire = wire("GET /icon/lights HTTP/1.1\r\n\r\n");
    _ = block_on(answer(&mut wire, |_| Reply::Icon(Module::Lights)));
    let at = wire.heard.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let (head, bmp) = wire.heard.split_at(at);
    let px = Module::Lights.icon().px;
    assert!(String::from_utf8_lossy(head).contains(&format!("Content-Length: {}\r\n", bmp.len())));
    assert_eq!((&bmp[..2], bmp.len()), (&b"BM"[..], 66 + px.len() * 2));
    assert_eq!(bmp[66..68], px[0].to_le_bytes());
}

#[test]
fn a_speaker_can_ask_for_the_rest_of_a_sound() {
    let piece = Piece::parse(&address([10, 0, 0, 2].into(), shell::Sound::Rain, 1)).unwrap();
    let of = |range: &str| {
        let mut wire = wire(&format!("HEAD /ambiance/rain-1.mp3 HTTP/1.1\r\n{range}\r\n"));
        _ = block_on(answer(&mut wire, |r| Reply::Sound(piece, r.from)));
        String::from_utf8(wire.heard).unwrap()
    };
    let head = of("");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains(&format!("Content-Length: {}\r\n", piece.length())));
    let head = of("Range: bytes=1001-\r\n");
    assert!(head.starts_with("HTTP/1.1 206 ") && head.contains(&format!("Content-Length: {}\r\n", piece.length() - 1001)));
    assert!(head.contains(&format!("Content-Range: bytes 1001-{}/{}\r\n", piece.length() - 1, piece.length())));
}

#[test]
fn what_is_long_can_be_had_as_it_comes() {
    let got = std::cell::RefCell::new((0, String::new()));
    let arrived = |status: u16, some: &[u8]| {
        let mut got = got.borrow_mut();
        got.0 = status;
        got.1.push_str(core::str::from_utf8(some).unwrap());
    };
    let get = Ask { limit: 4, arrived: Some(&arrived), ..Ask::get("") };
    let (status, body, _) = ask("HTTP/1.1 206 Partial Content\r\nContent-Length: 21\r\n\r\nhello, this is longer", &get);
    assert_eq!((status, body.as_str()), (Ok(206), ""));
    assert_eq!(got.into_inner(), (206, "hello, this is longer".into()));
}
