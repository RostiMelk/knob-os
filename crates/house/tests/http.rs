use embassy_futures::block_on;
use embedded_io_async::{ErrorType, Read, Write};
use house::http::talk;
use house::net::{Ask, Trouble, split};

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

fn ask(says: &str, ask: &Ask) -> (Result<u16, Trouble>, String, String) {
    let mut wire = Wire { says: says.into(), at: 0, heard: vec![] };
    let mut body = vec![];
    let status = block_on(talk(&mut wire, "a.b", "/c", ask, |_, some| {
        body.extend_from_slice(some);
        Ok(())
    }));
    (status, String::from_utf8(body).unwrap(), String::from_utf8(wire.heard).unwrap())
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
