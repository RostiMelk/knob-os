//! What others can get from the knob over HTTP. What's in it is up to `house`.

use alloc::boxed::Box;
use alloc::vec;

use embassy_executor::Spawner;
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;
use house::chime;
use house::departures::{self, Board};
use house::pages::{Reply, Request, answer};
use house::sounds::Piece;
use house::spotify::Desk;

/// They all fetch the timer's sound at the same time, maybe while one plays
/// something to sleep to.
pub const AT_ONCE: usize = shell::MAX_ROOMS + 1;

pub fn start(spawner: Spawner, stack: Stack<'static>, spotify: &'static Desk, stops: &'static Board) {
    for _ in 0..AT_ONCE {
        spawner.spawn(serve(stack, spotify, stops).unwrap());
    }
}

#[embassy_executor::task(pool_size = AT_ONCE)]
async fn serve(stack: Stack<'static>, spotify: &'static Desk, stops: &'static Board) {
    listen(stack, |ask| match stack.config_v4() {
        _ if ask.path == chime::PATH => Reply::Chime,
        _ if ask.path == departures::PAGE => stops.answer(ask),
        _ if let Some(piece) = Piece::parse(ask.path) => Reply::Sound(piece, ask.from.min(piece.length() - 1)),
        Some(us) => spotify.answer(ask, us.address.address()),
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
            _ = Box::pin(answer(&mut socket, &with)).await;
            socket.close();
            _ = socket.flush().await;
        }
    }
}
