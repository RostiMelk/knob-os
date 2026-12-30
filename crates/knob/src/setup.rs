//! The knob's own network, for a phone to tell it about the real one. What the
//! phone gets to see is in `house::portal`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Ipv4Address, Ipv4Cidr, Runner, Stack, StackResources, StaticConfigV4};
use embassy_time::{Duration, Instant, Timer};
use esp_hal::rng::Rng;
use esp_println::println;
use esp_radio::wifi::ap::{AccessPointConfig, EventInfo};
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config, Interface, Password, Ssid};
use house::link::{Around, News, sought, tell};
use house::memory::{self, Network};
use house::portal::{self, Addresses, Found, Portal, US};
use house::qr;
use shell::{Access, Event, MAX_NETWORKS, Progress, Seek};
use static_cell::StaticCell;

use crate::serve::listen;
use crate::store::Store;
use crate::wifi::{Wifi, bars, join, networks, stations};

static PORTAL: Portal = Portal::new();
/// How many questions phones can have at the same time.
const AT_ONCE: usize = 2;

/// What answers phones. It idles while the knob has no network of its own.
/// Returns the address it goes by.
pub fn start(spawner: Spawner, seed: u64) -> [u8; 6] {
    static RESOURCES: StaticCell<StackResources<6>> = StaticCell::new();
    let mut config = StaticConfigV4 {
        address: Ipv4Cidr::new(US, 24),
        gateway: None,
        dns_servers: Default::default(),
    };
    _ = config.dns_servers.push(US);
    let interface = Interface::access_point();
    let mac = interface.mac_address();
    let (stack, runner) = embassy_net::new(
        interface,
        embassy_net::Config::ipv4_static(config),
        RESOURCES.init(StackResources::new()),
        seed,
    );
    spawner.spawn(packets(runner).unwrap());
    spawner.spawn(names(stack).unwrap());
    spawner.spawn(addresses(stack).unwrap());
    for _ in 0..AT_ONCE {
        spawner.spawn(pages(stack).unwrap());
    }
    mac
}

/// How choosing a network ended.
pub enum End {
    /// Nothing changed.
    Stayed,
    /// On another network, by itself.
    On(String),
    /// Off all networks. There may be a new one to go to.
    Off,
}

/// Keeps saying what's around, until someone chose a network that works, which
/// is learned, or has seen enough. `here` is the one the knob is on.
pub async fn choose(
    wifi: &mut Wifi,
    stack: Stack<'static>,
    store: &Store,
    mac: [u8; 6],
    here: Option<&str>,
) -> End {
    let first = memory::networks(store).is_empty();
    if first {
        tell(Event::Setup(Progress::New)).await;
    }
    let mut here = here.map(String::from);
    // The order stays, or it would change under a finger.
    let mut all = Vec::<Around>::new();
    let mut found = Vec::new();
    loop {
        found = or_before(networks(wifi).await, found);
        let known = memory::networks(store);
        for f in &found {
            let access = match () {
                _ if here.as_deref() == Some(&f.name) => Access::Here,
                _ if known.iter().any(|n| n.name == f.name) => Access::Saved,
                _ if f.open => Access::Open,
                _ => Access::Locked,
            };
            let now = Around { name: f.name.clone(), bars: f.bars, access };
            match all.iter().position(|a| a.name == f.name) {
                Some(i) => all[i] = now,
                None if all.len() < MAX_NETWORKS => all.push(now),
                None => {}
            }
        }
        tell(News::Networks(all.clone())).await;
        let chosen = match select(sought(), Timer::after(Duration::from_secs(8))).await {
            Either::First(Seek::Join(i)) => i.and_then(|i| all.get(i as usize)).cloned(),
            Either::First(Seek::Leave) if here.is_some() => return End::Stayed,
            Either::First(Seek::Leave) => return End::Off,
            Either::First(Seek::Look) | Either::Second(()) => continue,
        };
        let password = match &chosen {
            Some(a) if a.access == Access::Open => Some(String::new()),
            Some(a) => known.iter().find(|n| n.name == a.name).map(|n| n.password.clone()),
            None => None,
        };
        here = None;
        if let (Some(a), Some(password)) = (&chosen, password) {
            let network = Network { name: a.name.clone(), password };
            let around = stations(wifi, core::slice::from_ref(&network)).await;
            if join(wifi, stack, &network, &around, |station, _| Config::Station(station)).await {
                memory::learn(store, network.clone());
                return End::On(network.name);
            }
            tell(Event::Setup(Progress::Refused)).await;
            continue;
        }
        match by_phone(wifi, stack, store, mac, chosen.map(|a| a.name), &found).await {
            Phone::Joined => return End::Off,
            Phone::Leave if !first => return End::Off,
            _ => {}
        }
    }
}

/// A look around that found nothing says more about the look.
fn or_before(now: Vec<Found>, before: Vec<Found>) -> Vec<Found> {
    if now.is_empty() { before } else { now }
}

enum Phone {
    Joined,
    /// Back to the list.
    Back,
    Leave,
}

/// Puts up a network for a phone to join, and waits for the password it types.
async fn by_phone(
    wifi: &mut Wifi,
    stack: Stack<'static>,
    store: &Store,
    mac: [u8; 6],
    chosen: Option<String>,
    found: &[Found],
) -> Phone {
    let random = Rng::new();
    let (name, key) = portal::own(mac, || random.random());
    // Leaked: the interface keeps it for as long as it likes. It's a few
    // hundred bytes, and only for someone standing at the knob.
    let code = Box::leak(Box::new(qr::network(&name, &key)));
    PORTAL.open(found.to_vec(), chosen.unwrap_or_default());
    let own = |channel| {
        AccessPointConfig::default()
            .with_ssid(Ssid::try_from(name.as_str()).unwrap())
            .with_authentication(AuthenticationMethodConfig::Wpa2Personal(Password::try_from(key.as_str()).unwrap()))
            .with_max_connections(3)
            .with_channel(channel)
    };
    if let Err(e) = wifi.set_config(&Config::AccessPointStation(StationConfig::default(), own(1))) {
        println!("no network of our own: {e:?}");
        return Phone::Back;
    }
    tell(News::Welcome { code, name: name.clone(), key: key.clone() }).await;
    let end = loop {
        match select3(wifi.wait_for_access_point_connected_event_async(), PORTAL.typed(), sought()).await {
            Either3::First(Ok(EventInfo::Connected(_))) => {
                println!("a phone joined");
                tell(Event::Setup(Progress::Phone)).await;
            }
            Either3::First(_) => {}
            Either3::Second(network) => {
                tell(Event::Setup(Progress::Joining)).await;
                let around = stations(wifi, core::slice::from_ref(&network)).await;
                let both = |station, channel| Config::AccessPointStation(station, own(channel));
                if join(wifi, stack, &network, &around, both).await {
                    tell(News::Wifi { name: network.name.clone(), bars: wifi.rssi().map_or(1, bars) }).await;
                    PORTAL.joined(store, network).await;
                    // For the page to hear about it.
                    Timer::after(Duration::from_secs(4)).await;
                    break Phone::Joined;
                }
                PORTAL.refused().await;
            }
            Either3::Third(Seek::Leave) => break Phone::Leave,
            Either3::Third(_) => break Phone::Back,
        }
    };
    _ = wifi.set_config(&Config::Station(StationConfig::default()));
    end
}

#[embassy_executor::task]
async fn packets(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

#[embassy_executor::task]
async fn names(stack: Stack<'static>) {
    let (mut rx, mut tx) = (vec![0; 1024], vec![0; 1024]);
    let (mut rx_meta, mut tx_meta) = ([PacketMetadata::EMPTY; 4], [PacketMetadata::EMPTY; 4]);
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx, &mut tx_meta, &mut tx);
    socket.bind(53).unwrap();
    let mut buf = [0; 512];
    loop {
        if let Ok((n, from)) = socket.recv_from(&mut buf).await
            && let Some(answer) = portal::resolve(&buf[..n])
        {
            _ = socket.send_to(&answer, from).await;
        }
    }
}

#[embassy_executor::task]
async fn addresses(stack: Stack<'static>) {
    let (mut rx, mut tx) = (vec![0; 1536], vec![0; 1536]);
    let (mut rx_meta, mut tx_meta) = ([PacketMetadata::EMPTY; 4], [PacketMetadata::EMPTY; 4]);
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx, &mut tx_meta, &mut tx);
    socket.bind(67).unwrap();
    let mut addresses = Addresses::new(|| Instant::now().as_secs());
    let mut buf = vec![0; 1024];
    loop {
        if let Ok((n, _)) = socket.recv_from(&mut buf).await
            && let Some(answer) = addresses.answer(&buf[..n])
        {
            _ = socket.send_to(&answer, (Ipv4Address::BROADCAST, 68)).await;
        }
    }
}

#[embassy_executor::task(pool_size = AT_ONCE)]
async fn pages(stack: Stack<'static>) {
    listen(stack, |ask| PORTAL.answer(ask)).await
}
