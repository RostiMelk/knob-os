//! What others can get from the knob: speakers, the timer's sound, and phones,
//! the way to Spotify.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;
use embedded_io_async::Write;
use house::{chime, spotify};

const CHIME: &str = "/timer.wav";

pub fn chime_at(ours: Ipv4Addr) -> String {
    format!("http://{ours}{CHIME}")
}

/// Several of these run beside each other, one for each speaker that wants it
/// at the same time.
#[embassy_executor::task(pool_size = 4)]
pub async fn serve(stack: Stack<'static>, port: u16) {
    let (mut rx, mut tx) = (vec![0; 1024], vec![0; 8 * 1024]);
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(Duration::from_secs(20)));
        if socket.accept(port).await.is_ok() {
            _ = answer(&mut socket, stack.config_v4().map(|c| c.address.address())).await;
            socket.close();
            _ = socket.flush().await;
        }
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub body: &'a str,
}

/// Reads what's asked. `None` if it hangs up first, or never comes to an end.
pub async fn read<'a>(
    socket: &mut TcpSocket<'_>,
    buf: &'a mut Vec<u8>,
) -> Result<Option<Request<'a>>, embassy_net::tcp::Error> {
    // Browsers say a lot about themselves.
    buf.resize(4096, 0);
    let mut n = 0;
    let head = loop {
        match socket.read(&mut buf[n..]).await? {
            0 => return Ok(None),
            more => n += more,
        }
        if let Some(end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let text = core::str::from_utf8(&buf[..head]).unwrap_or("");
    let length = text
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let end = head.saturating_add(length).min(buf.len());
    while n < end {
        match socket.read(&mut buf[n..end]).await? {
            0 => return Ok(None),
            more => n += more,
        }
    }
    let text = core::str::from_utf8(&buf[..end]).unwrap_or("");
    let mut words = text.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    Ok(Some(Request { method, path, body: text.get(head..).unwrap_or("") }))
}

async fn answer(socket: &mut TcpSocket<'_>, us: Option<Ipv4Addr>) -> Result<(), embassy_net::tcp::Error> {
    let mut buf = Vec::new();
    let Some(Request { method, path, body }) = read(socket, &mut buf).await? else { return Ok(()) };
    if let Some(us) = us
        && let Some(page) = spotify::answer(method, path, body, us)
    {
        socket.write_all(page.head().as_bytes()).await?;
        return socket.write_all(page.body.as_bytes()).await;
    }
    if path != CHIME {
        return socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
    let length = chime::LENGTH;
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    );
    socket.write_all(head.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(());
    }
    socket.write_all(&chime::head()).await?;
    let round = chime::round();
    for _ in 0..chime::ROUNDS {
        socket.write_all(&round).await?;
    }
    Ok(())
}
