//! What others can get from the knob over HTTP. What's in it is up to `house`.

use alloc::vec;

use embassy_executor::Spawner;
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;
use house::chime;
use house::pages::{Reply, Request, answer};
use house::spotify::Desk;

/// As many speakers can fetch the timer's sound at the same time.
const AT_ONCE: usize = 3;

pub fn start(spawner: Spawner, stack: Stack<'static>, spotify: &'static Desk) {
    for _ in 0..AT_ONCE {
        spawner.spawn(serve(stack, spotify).unwrap());
    }
}

#[embassy_executor::task(pool_size = AT_ONCE)]
async fn serve(stack: Stack<'static>, spotify: &'static Desk) {
    listen(stack, |ask| match stack.config_v4() {
        _ if ask.path == chime::PATH => Reply::Chime,
        Some(us) => spotify.answer(ask, us.address.address()),
        None => Reply::Unknown,
    })
    .await
}

/// Answers whoever comes, one after the other.
pub async fn listen(stack: Stack<'static>, with: impl Fn(&Request) -> Reply) -> ! {
    let (mut rx, mut tx) = (vec![0; 1024], vec![0; 8 * 1024]);
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(Duration::from_secs(20)));
        if socket.accept(80).await.is_ok() {
            _ = answer(&mut socket, &with).await;
            socket.close();
            _ = socket.flush().await;
        }
    }
}
