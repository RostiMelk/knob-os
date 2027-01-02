//! What others get from the knob over HTTP: phones their pages, and speakers
//! the timer's sound.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use embedded_io_async::{Read, Write};

use shell::{Module, Watch};

use crate::assistant::Speech;
use crate::chime;
use crate::sounds::{FRAME, Piece, SHELF};

/// How every page for phones starts, so that they look alike.
const HEAD: &str = include_str!("../baked/head.html");

/// What pages need besides, packed, and what it is. It has another address
/// whenever it changes, so phones can keep it.
const FILES: [(&str, &str, &[u8]); 5] = [
    ("/style.css", "text/css", include_bytes!("../baked/style.css.gz")),
    ("/photo.js", "text/javascript", include_bytes!("../baked/photo.js.gz")),
    ("/icon.png", "image/png", include_bytes!("../baked/icon.png.gz")),
    ("/app.json", "application/manifest+json", include_bytes!("../baked/app.json.gz")),
    (START, "text/html; charset=utf-8", include_bytes!("../baked/start.html.gz")),
];
/// Each app's picture, and where it is, in the same way.
const ICONS: [(&str, &[u8]); Module::ALL.len()] = include!("../baked/apps.rs");

/// The clocks as they look on the knob, in the order of `Watch::ALL`, and the
/// color of the light each gives off.
const FACES: [(&str, &str, &[u8]); Watch::ALL.len() - 1] = include!("../baked/faces.rs");

/// Where a picture of it is, and the color. There's none of a photo here.
pub fn face(watch: Watch) -> Option<(&'static str, &'static str)> {
    FACES.get(watch as usize).map(|face| (face.0, face.1))
}

pub fn icon(app: Module) -> &'static str {
    ICONS[app as usize].0
}

/// What opens from a phone's home screen. Phones keep it, so that it can say
/// that the knob is out of reach, and otherwise it leads to My Knob.
pub const START: &str = "/start";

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
    /// The one behind the clock.
    Photo(Arc<[u8]>),
    /// Packed, by its kind.
    File(&'static str, &'static [u8]),
    /// From that byte on.
    Sound(Piece, usize),
    /// The assistant's, as a WAV.
    Answer(Speech),
    Unknown,
}

/// A page, from its title on.
pub fn page(rest: &str) -> Cow<'static, str> {
    [HEAD, rest].concat().into()
}

/// Stands for the color the knob gives off, which only My Knob knows.
pub const LIGHT: &str = "{lit}";

/// One of My Knob's, with a bar that says which and leads back to all of it.
pub fn part(rest: &str) -> Cow<'static, str> {
    let (title, rest) = rest.split_once("</title>").unwrap_or(("", rest));
    // One that comes back to itself doesn't move aside for itself.
    page(&format!(
        "{title}</title><script>onpagereveal=e=>{{if(document.referrer.split('?')[0]===location.href.split('?')[0])e.viewTransition?.skipTransition()}}</script>\
         <style>body{{--light:{LIGHT}}}</style><header><a class=\"back\" href=\"/\">My Knob</a><h1>{}</h1></header>{rest}",
        title.rsplit("<title>").next().unwrap_or_default()
    ))
}

/// One where people search. What they find, their phone looks up.
pub fn searching(rest: &str) -> Cow<'static, str> {
    part(&rest.replace("{search}", include_str!("../pages/search.js")))
}

pub fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl Reply {
    pub fn head(&self) -> String {
        const HTML: &str = "text/html; charset=utf-8";
        const UNKNOWN: usize = usize::MAX;
        let (status, kind, length, to) = match self {
            Reply::Page(text) => ("200 OK", HTML, text.len(), None),
            Reply::Json(text) => ("200 OK", "application/json", text.len(), None),
            Reply::Bad(text) => ("400 Bad Request", HTML, text.len(), None),
            Reply::See(to) => ("303 See Other", HTML, 0, Some(to)),
            Reply::Elsewhere(to) => ("302 Found", HTML, 0, Some(to)),
            Reply::Chime => ("200 OK", "audio/wav", chime::LENGTH, None),
            Reply::Photo(jpeg) => ("200 OK", "image/jpeg", jpeg.len(), None),
            Reply::File(kind, packed) => ("200 OK", *kind, packed.len(), None),
            Reply::Sound(piece, 0) => ("200 OK", "audio/mpeg", piece.length(), None),
            Reply::Sound(piece, from) => ("206 Partial Content", "audio/mpeg", piece.length() - from, None),
            Reply::Answer(speech) => ("200 OK", "audio/wav", speech.length().unwrap_or(UNKNOWN), None),
            Reply::Unknown => ("404 Not Found", HTML, 0, None),
        };
        let to = match self {
            Reply::Sound(piece, from @ 1..) => {
                let of = piece.length();
                format!("Content-Range: bytes {from}-{}/{of}\r\n", of - 1)
            }
            Reply::File(..) => "Content-Encoding: gzip\r\n".into(),
            Reply::Sound(..) => "Accept-Ranges: bytes\r\n".into(),
            _ => to.map(|to| format!("Location: {to}\r\n")).unwrap_or_default(),
        };
        // Without one it's until the connection closes. Speakers take that for a
        // WAV, though not for an MP3.
        let length = if length == UNKNOWN { String::new() } else { format!("Content-Length: {length}\r\n") };
        let keep = match self {
            Reply::File(..) | Reply::Photo(_) => "max-age=31536000, immutable",
            _ => "no-store",
        };
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{length}{to}Cache-Control: {keep}\r\nConnection: close\r\n\r\n"
        )
    }
}

fn file(path: &str) -> Option<Reply> {
    let at_path = |at: &str| at.split('?').next() == Some(path);
    let face = || FACES.iter().find(|face| at_path(face.0)).map(|(.., packed)| Reply::File("image/avif", packed));
    let icon = || ICONS.iter().find(|(at, _)| at_path(at)).map(|(_, packed)| Reply::File("image/svg+xml", packed));
    FILES.iter().find(|file| file.0 == path).map(|(_, kind, packed)| Reply::File(kind, packed)).or_else(icon).or_else(face)
}

/// Reads one question from a connection and answers it, unless they hang up or
/// never come to an end.
pub async fn answer<T: Read + Write>(io: &mut T, with: impl FnOnce(&Request) -> Reply) -> Result<(), T::Error> {
    let mut buf = alloc::vec![0; MOST];
    let Some(request) = read(io, &mut buf).await? else { return Ok(()) };
    let reply = file(request.path).unwrap_or_else(|| with(&request));
    io.write_all(reply.head().as_bytes()).await?;
    if request.method != "HEAD" {
        match &reply {
            Reply::Page(text) | Reply::Bad(text) => io.write_all(text.as_bytes()).await?,
            Reply::Json(text) => io.write_all(text.as_bytes()).await?,
            Reply::Answer(speech) => {
                io.write_all(&speech.head()).await?;
                io.flush().await?;
                let mut i = 0;
                while let Some(piece) = speech.piece(i).await {
                    io.write_all(&piece).await?;
                    io.flush().await?;
                    i += 1;
                }
            }
            Reply::Chime => {
                io.write_all(&chime::head()).await?;
                let round = chime::round();
                for _ in 0..chime::ROUNDS {
                    io.write_all(&round).await?;
                }
            }
            Reply::Photo(jpeg) => io.write_all(jpeg).await?,
            Reply::File(_, packed) => io.write_all(packed).await?,
            Reply::Sound(piece, from) => {
                let mut play = SHELF.play(*piece, *from);
                let mut frame = Box::new([0; FRAME]);
                while let Some(skip) = play.next(&mut frame).await {
                    io.write_all(&frame[skip..]).await?;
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
