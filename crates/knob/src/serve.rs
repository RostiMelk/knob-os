//! What others can get from the knob over HTTP. What's in it is up to `house`.

use alloc::vec;

use embassy_executor::Spawner;
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;
use house::boxed::boxed;
use house::{assistant, chime};
use house::my_knob::MyKnob;
use house::pages::{Reply, Request, answer};
use house::sounds::Piece;

/// They all fetch the timer's sound at the same time, maybe while one plays
/// a sound for a room.
pub const AT_ONCE: usize = shell::MAX_ROOMS + 1;

pub fn start(spawner: Spawner, stack: Stack<'static>, pages: MyKnob<'static>) {
    for _ in 0..AT_ONCE {
        spawner.spawn(serve(stack, pages).unwrap());
    }
}

#[embassy_executor::task(pool_size = AT_ONCE)]
async fn serve(stack: Stack<'static>, pages: MyKnob<'static>) {
    listen(stack, |ask| match stack.config_v4() {
        _ if ask.path == chime::PATH => Reply::Chime,
        _ if ask.path == assistant::ANSWER => assistant::answer().map_or(Reply::Unknown, Reply::Answer),
        _ if let Some(piece) = Piece::parse(ask.path) => Reply::Sound(piece, ask.from.min(piece.length() - 1)),
        Some(us) => pages.answer(ask, us.address.address()),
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
