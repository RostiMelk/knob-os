//! Wi-Fi, and everything that needs it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use core::net::SocketAddrV4;

use embassy_executor::Spawner;
use embassy_futures::join;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config as NetConfig, IpAddress, IpEndpoint, Runner, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_hal::peripherals::WIFI;
use esp_hal::rng::{Rng, Trng, TrngSource};
use esp_println::println;
use esp_radio::wifi::{Config, ControllerConfig, Interface};
use house::assistant::Others;
use house::boxed::boxed;
use house::departures::Board;
use house::lights::Door;
use house::my_knob::MyKnob;
use house::link::{News, sought, tell};
use house::net::Patient;
use house::memory::networks;
use house::name;
use house::photo::Studio;
use house::place::Town;
use house::sounds::SHELF;
use house::spotify::Desk;
use mbedtls_rs::{Certificate, Tls};
use shell::app::Role;
use shell::{Module, Modules, Seek, Station};
use static_cell::StaticCell;

use crate::ears::Ears;
use crate::power::{self, Gauge};
use crate::setup::{End, choose};
use crate::spare::Other;
use crate::store::Store;
use crate::web::{Line, Spare, Web, roots};
use crate::wifi::{Wifi, bars, join, stations};

/// Where phones leave a photo, and where they say which town it is.
static STUDIO: Studio = Studio::new();
static TOWN: Town = Town::new();

/// And one to get an address, one to look up others, one to be looked up and
/// one for the lamps.
const SOCKETS: usize = house::CONNECTIONS + crate::serve::AT_ONCE + 4;

/// 11 KB, which is a lot on the chip. On its own, so that it doesn't take that
/// much of the stack of something that stays.
#[inline(never)]
fn resources() -> &'static mut StackResources<SOCKETS> {
    Box::leak(Box::new(StackResources::new()))
}

pub fn run(wifi: WIFI<'static>, store: Store, other: Other, modules: Modules, stations: &'static [Station], gauge: Gauge, ears: Ears) -> ! {
    static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();

    // Half of the default buffers: what we stream is a song's cover, not video.
    let config = ControllerConfig::default()
        .with_static_rx_buf_num(6)
        .with_dynamic_rx_buf_num(16)
        .with_dynamic_tx_buf_num(16)
        .with_rx_queue_size(16)
        .with_tx_queue_size(16);
    static DESK: Desk = Desk::new();
    static BOARD: Board = Board::new();
    static DOOR: Door = Door::new();
    let controller = Wifi::new(wifi, config).expect("Wi-Fi starts");
    // SAFETY: the radio is on from here, and its noise makes the numbers random.
    unsafe { TrngSource::increase_entropy_source_counter() };
    static RANDOM: StaticCell<Trng> = StaticCell::new();
    static TLS: StaticCell<Tls<'static>> = StaticCell::new();
    static ROOTS: StaticCell<Certificate<'static>> = StaticCell::new();
    static STORE: StaticCell<Store> = StaticCell::new();
    let tls = TLS.init(Tls::new(RANDOM.init(Trng::try_new().unwrap())).unwrap());
    let store = STORE.init(store);
    static OTHER: StaticCell<Other> = StaticCell::new();
    let other = OTHER.init(other);
    let random = Rng::new();
    let seed = (random.random() as u64) << 32 | random.random() as u64;
    let (stack, runner) =
        embassy_net::new(Interface::station(), NetConfig::dhcpv4(Default::default()), resources(), seed);
    EXECUTOR.init(esp_rtos::embassy::Executor::new()).run(|spawner: Spawner| {
        spawner.spawn(preferences(store, stations).unwrap());
        spawner.spawn(power::watch(gauge).unwrap());
        spawner.spawn(packets(runner).unwrap());
        let mac = crate::setup::start(spawner, seed ^ 1);
        spawner.spawn(connection(controller, stack, store, mac).unwrap());
        static SPARE: StaticCell<Spare> = StaticCell::new();
        let web = Web { stack, tls, roots: ROOTS.init(roots()), spare: SPARE.init(Spare::default()) };
        spawner.spawn(speakers(web, store, &DESK, stations).unwrap());
        spawner.spawn(outside(web, store).unwrap());
        spawner.spawn(playlists(web, store, &DESK).unwrap());
        spawner.spawn(departures(web, store, &BOARD).unwrap());
        spawner.spawn(lights(web, store, &DOOR).unwrap());
        if modules.has(Module::Coffee) {
            spawner.spawn(coffee(web, store).unwrap());
        }
        let name: &str = Box::leak(name::of(mac).into_boxed_str());
        spawner.spawn(small_things(web, store, other, name).unwrap());
        if modules.acting_as(Role::Assistant).is_some() {
            spawner.spawn(assistant(web, store, ears, Others { desk: &DESK, board: &BOARD, town: &TOWN }).unwrap());
        }
        crate::serve::start(spawner, stack, MyKnob { modules, name, spotify: &DESK, stops: &BOARD, lights: &DOOR, photo: &STUDIO, place: &TOWN });
    })
}

#[embassy_executor::task]
async fn packets(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

#[embassy_executor::task]
async fn preferences(store: &'static Store, stations: &'static [Station]) {
    house::preferences::run(store, stations).await
}

// These keep a lot while they wait. Boxed, that isn't on the chip, where every
// byte of it would be one less for the stack.

#[embassy_executor::task]
async fn speakers(web: Web, store: &'static Store, desk: &'static Desk, stations: &'static [Station]) {
    boxed(|| house::speakers::run(&web, store, desk, stations)).await
}

#[embassy_executor::task]
async fn outside(web: Web, store: &'static Store) {
    let web = Patient(&web);
    boxed(|| house::outside::run(&web, store, &TOWN)).await
}

#[embassy_executor::task]
async fn playlists(web: Web, store: &'static Store, desk: &'static Desk) {
    let web = Patient(&web);
    boxed(|| house::spotify::run(&web, store, desk, || Rng::new().random())).await
}

#[embassy_executor::task]
async fn departures(web: Web, store: &'static Store, board: &'static Board) {
    let web = Patient(&web);
    boxed(|| house::departures::run(&web, store, board)).await
}

#[embassy_executor::task]
async fn coffee(web: Web, store: &'static Store) {
    let web = Patient(&web);
    boxed(|| house::coffee::run(&web, store, || Rng::new().random())).await
}

#[embassy_executor::task]
async fn lights(web: Web, store: &'static Store, door: &'static Door) {
    let line = Line::new(web.stack);
    boxed(|| house::lights::run(&web, &line, store, door, || Rng::new().random())).await
}

/// None has much to do, and a task of its own takes from the stack.
#[embassy_executor::task]
async fn small_things(web: Web, store: &'static Store, other: &'static Other, name: &'static str) {
    let all = || async move {
        let patient = Patient(&web);
        let updates = house::update::run(&patient, store, other);
        let pages = join::join(house::my_knob::run(&patient), called(web.stack, name));
        join::join4(house::photo::run(store, &STUDIO), house::sounds::run(&web, &SHELF), pages, updates).await.0
    };
    boxed(all).await
}

/// Answers to its name, on every network it gets on.
async fn called(stack: Stack<'static>, name: &str) -> ! {
    let (mut rx, mut tx) = (vec![0; 2048], vec![0; 512]);
    let (mut rx_about, mut tx_about) = ([PacketMetadata::EMPTY; 8], [PacketMetadata::EMPTY; 2]);
    let mut socket = UdpSocket::new(stack, &mut rx_about, &mut rx, &mut tx_about, &mut tx);
    socket.bind(name::EVERYONE.port()).unwrap();
    let mut asked = vec![0; 1500];
    loop {
        stack.wait_config_up().await;
        let Some(us) = stack.config_v4().map(|c| c.address.address()) else { continue };
        // Joined again each time, as the network has to hear that.
        _ = stack.leave_multicast_group(*name::EVERYONE.ip());
        _ = stack.join_multicast_group(*name::EVERYONE.ip());
        _ = socket.send_to(&name::tell(name, us), name::EVERYONE).await;
        let answers = async {
            loop {
                if let Ok((n, from)) = socket.recv_from(&mut asked).await
                    && let IpEndpoint { addr: IpAddress::Ipv4(at), port } = from.endpoint
                    && let Some((answer, to)) = name::resolve(&asked[..n], SocketAddrV4::new(at, port), name, us)
                {
                    _ = socket.send_to(&answer, to).await;
                }
            }
        };
        select(answers, stack.wait_config_down()).await;
    }
}

#[embassy_executor::task]
async fn assistant(web: Web, store: &'static Store, ears: Ears, others: Others<'static>) {
    boxed(|| house::assistant::run(&web, store, &ears, others, || Rng::new().random())).await
}

fn wait_s(tries: u32) -> u64 {
    [1, 2, 5, 10, 30][(tries as usize).min(4)]
}

/// Finds a network it knows, and goes back to it whenever it's lost.
#[embassy_executor::task]
async fn connection(mut wifi: Wifi, stack: Stack<'static>, store: &'static Store, mac: [u8; 6]) {
    println!("knows {} networks", networks(store).len());
    let mut tries = 0;
    loop {
        let mut here = known(&mut wifi, stack, store).await;
        if here.is_none() {
            let new = networks(store).is_empty();
            if tries == 0 && !new {
                tell(News::Wifi { name: String::new(), bars: 0 }).await;
            }
            tries += 1;
            let later = Timer::after(Duration::from_secs(wait_s(tries - 1)));
            if new || matches!(select(sought(), later).await, Either::First(_)) {
                here = match choose(&mut wifi, stack, store, mac, None).await {
                    End::On(name) => Some(name),
                    End::Stayed | End::Off => None,
                };
            }
        }
        while let Some(name) = here {
            tries = 0;
            crate::room::tell();
            here = stay(&mut wifi, stack, store, mac, name).await;
        }
    }
}

/// Joins the one that was used last, of those that are here.
async fn known(wifi: &mut Wifi, stack: Stack<'static>, store: &Store) -> Option<String> {
    let all = networks(store);
    if all.is_empty() {
        return None;
    }
    let around = stations(wifi, &all).await;
    println!("{} stations around", around.len());
    for network in all {
        if join(wifi, stack, &network, &around, |station, _| Config::Station(station)).await {
            return Some(network.name);
        }
    }
    None
}

/// Tells how it's doing until it's off this network, and which one it's on
/// then, if any.
async fn stay(wifi: &mut Wifi, stack: Stack<'static>, store: &Store, mac: [u8; 6], name: String) -> Option<String> {
    let mut shown = 0;
    loop {
        let now = wifi.rssi().map_or(1, bars);
        if now != shown {
            shown = now;
            tell(News::Wifi { name: name.clone(), bars: now }).await;
        }
        match select3(wifi.wait_for_disconnect_async(), sought(), Timer::after(Duration::from_secs(10))).await {
            Either3::First(_) => {
                println!("lost the network");
                tell(News::Wifi { name, bars: 0 }).await;
                return None;
            }
            Either3::Second(Seek::Look) => match choose(wifi, stack, store, mac, Some(&name)).await {
                End::Stayed => {}
                End::On(name) => return Some(name),
                End::Off => return None,
            },
            _ => {}
        }
    }
}
