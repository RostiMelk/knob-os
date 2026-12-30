//! What others can get from the knob over HTTP. What's in it is up to `house`.

use alloc::vec;

use embassy_executor::Spawner;
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;
use house::boxed::boxed;
use house::{assistant, chime};
use house::departures::{self, Board};
use house::lights::{self, Door};
use house::photo::{self, Studio};
use house::place::{self, Town};
use house::pages::{Reply, Request, answer};
use house::sounds::Piece;
use house::spotify::Desk;

/// They all fetch the timer's sound at the same time, maybe while one plays
/// a sound for a room.
pub const AT_ONCE: usize = shell::MAX_ROOMS + 1;

/// Who answers phones.
#[derive(Clone, Copy)]
pub struct Pages {
    pub spotify: &'static Desk,
    pub stops: &'static Board,
    pub lights: &'static Door,
    pub photo: &'static Studio,
    pub place: &'static Town,
}

pub fn start(spawner: Spawner, stack: Stack<'static>, pages: Pages) {
    for _ in 0..AT_ONCE {
        spawner.spawn(serve(stack, pages).unwrap());
    }
}

#[embassy_executor::task(pool_size = AT_ONCE)]
async fn serve(stack: Stack<'static>, pages: Pages) {
    listen(stack, |ask| match stack.config_v4() {
        _ if ask.path == chime::PATH => Reply::Chime,
        _ if ask.path == assistant::ANSWER => assistant::answer().map_or(Reply::Unknown, Reply::Answer),
        _ if ask.path == departures::PAGE => pages.stops.answer(ask),
        _ if ask.path == lights::PAGE => pages.lights.answer(ask),
        _ if ask.path == photo::PAGE => pages.photo.answer(ask),
        _ if ask.path == place::PAGE => pages.place.answer(ask),
        _ if let Some(piece) = Piece::parse(ask.path) => Reply::Sound(piece, ask.from.min(piece.length() - 1)),
        Some(us) => pages.spotify.answer(ask, us.address.address()),
        None => Reply::Unknown,
    })
    .await
}

pub async fn listen(stack: Stack<'static>, with: impl Fn(&Request) -> Reply) -> ! {
    let (mut rx, mut tx) = (vec![0; 1024], vec![0; 8 * 1024]);
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(Duration::from_secs(20)));
        if socket.accept(80).await.is_ok() {
            // Boxed, or each of the tasks sets aside memory for it all the time.
            _ = boxed(|| answer(&mut socket, &with)).await;
            socket.close();
            _ = socket.flush().await;
        }
    }
}
