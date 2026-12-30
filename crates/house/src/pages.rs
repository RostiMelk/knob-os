//! What others get from the knob over HTTP: phones their pages, and speakers
//! the timer's sound.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_io_async::{Read, Write};

use crate::chime;
use crate::sounds::Piece;

/// How every page for phones starts, so that they look alike.
const HEAD: &str = include_str!("../baked/head.html");

/// Browsers say a lot about themselves.
const MOST: usize = 4096;
/// Of what they send after that.
const MOST_SENT: usize = crate::photo::MOST;

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    /// What's after the `?`.
    pub query: &'a str,
    pub body: &'a str,
    /// The same, if it isn't text.
    pub bytes: &'a [u8],
    /// The byte they want it from. Speakers ask for the rest of a file.
    pub from: usize,
}

#[derive(PartialEq, Debug)]
pub enum Reply {
    Page(Cow<'static, str>),
    Json(String),
    /// They asked for something that can't be. The page says what.
    Bad(Cow<'static, str>),
    /// Look there instead.
    See(String),
    /// Also there, for now: phones ask for some page of their own and expect a
    /// certain answer. This isn't it, so they show the one it leads to.
    Elsewhere(String),
    Chime,
    /// From that byte on.
    Sound(Piece, usize),
    Unknown,
}

/// A page, from its title on.
pub fn page(rest: &str) -> Cow<'static, str> {
    [HEAD, rest].concat().into()
}

pub fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl Reply {
    pub fn head(&self) -> String {
        const HTML: &str = "text/html; charset=utf-8";
        let (status, kind, length, to) = match self {
            Reply::Page(text) => ("200 OK", HTML, text.len(), None),
            Reply::Json(text) => ("200 OK", "application/json", text.len(), None),
            Reply::Bad(text) => ("400 Bad Request", HTML, text.len(), None),
            Reply::See(to) => ("303 See Other", HTML, 0, Some(to)),
            Reply::Elsewhere(to) => ("302 Found", HTML, 0, Some(to)),
            Reply::Chime => ("200 OK", "audio/wav", chime::LENGTH, None),
            Reply::Sound(piece, 0) => ("200 OK", "audio/wav", piece.length(), None),
            Reply::Sound(piece, from) => ("206 Partial Content", "audio/wav", piece.length() - from, None),
            Reply::Unknown => ("404 Not Found", HTML, 0, None),
        };
        let to = match self {
            Reply::Sound(piece, from @ 1..) => {
                let of = piece.length();
                format!("Content-Range: bytes {from}-{}/{of}\r\n", of - 1)
            }
            Reply::Sound(..) => "Accept-Ranges: bytes\r\n".into(),
            _ => to.map(|to| format!("Location: {to}\r\n")).unwrap_or_default(),
        };
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n{to}Cache-Control: no-store\r\nConnection: close\r\n\r\n"
        )
    }
}

/// Reads one question from a connection and answers it, unless they hang up or
/// never come to an end.
pub async fn answer<T: Read + Write>(io: &mut T, with: impl FnOnce(&Request) -> Reply) -> Result<(), T::Error> {
    let mut buf = alloc::vec![0; MOST];
    let Some(request) = read(io, &mut buf).await? else { return Ok(()) };
    let reply = with(&request);
    io.write_all(reply.head().as_bytes()).await?;
    if request.method != "HEAD" {
        match &reply {
            Reply::Page(text) | Reply::Bad(text) => io.write_all(text.as_bytes()).await?,
            Reply::Json(text) => io.write_all(text.as_bytes()).await?,
            Reply::Chime => {
                io.write_all(&chime::head()).await?;
                let round = chime::round();
                for _ in 0..chime::ROUNDS {
                    io.write_all(&round).await?;
                }
            }
            Reply::Sound(piece, from) => {
                let head = piece.head();
                let ahead = head.get(*from..).unwrap_or_default();
                io.write_all(ahead).await?;
                let mut play = Box::new(piece.from(*from));
                let mut some = alloc::vec![0; 1024];
                // It could be from the middle of a sample.
                let mut skip = if ahead.is_empty() { from & 1 } else { 0 };
                loop {
                    match play.fill(&mut some) {
                        0 => break,
                        n => io.write_all(&some[core::mem::take(&mut skip)..n]).await?,
                    }
                }
            }
            Reply::See(_) | Reply::Elsewhere(_) | Reply::Unknown => {}
        }
    }
    io.flush().await
}

async fn read<'a, T: Read>(io: &mut T, buf: &'a mut Vec<u8>) -> Result<Option<Request<'a>>, T::Error> {
    let mut n = 0;
    let head = loop {
        match io.read(&mut buf[n..]).await? {
            0 => return Ok(None),
            more => n += more,
        }
        if let Some(end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let text = core::str::from_utf8(&buf[..head]).unwrap_or("");
    let header = |wanted: &str| {
        let mut all = text.lines().filter_map(|l| l.split_once(':'));
        all.find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, v)| v.trim())
    };
    let length = header("content-length").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    // `bytes=1000-`
    let from = header("range").and_then(|v| v.strip_prefix("bytes=")?.split('-').next()?.parse().ok()).unwrap_or(0);
    let end = head + length.min(MOST_SENT);
    if end > buf.len() {
        buf.resize(end, 0);
    }
    while n < end {
        match io.read(&mut buf[n..end]).await? {
            0 => return Ok(None),
            more => n += more,
        }
    }
    let (head, bytes) = buf[..end].split_at(head);
    let text = core::str::from_utf8(head).unwrap_or("");
    let mut words = text.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    Ok(Some(Request { method, path, query, body: core::str::from_utf8(bytes).unwrap_or(""), bytes, from }))
}
