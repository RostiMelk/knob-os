//! The knob's own network, for a phone to tell it about the real one. What the
//! phone gets to see is in `house::portal`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::tcp::TcpSocket;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Ipv4Address, Ipv4Cidr, Runner, Stack, StackResources, StaticConfigV4};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embedded_io_async::Write;
use esp_hal::rng::Rng;
use esp_println::println;
use esp_radio::wifi::ap::{AccessPointConfig, EventInfo};
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config, Interface, Password, Ssid, WifiController};
use house::link::{Around, News, Wanted, tell, wanted};
use house::Memory;
use house::outside::ZONE;
use house::portal::{self, Addresses, Found, Portal, State, US};
use shell::{Access, MAX_NETWORKS, Progress};
use static_cell::StaticCell;

use crate::net::{authentication, bars, station, stations};
use crate::serve::{Request, read};
use crate::store::{Network, Store};

static PORTAL: Mutex<CriticalSectionRawMutex, RefCell<Portal>> = Mutex::new(RefCell::new(Portal::new()));
static CHOSEN: Channel<CriticalSectionRawMutex, Network, 1> = Channel::new();

fn portal<R>(f: impl FnOnce(&mut Portal) -> R) -> R {
    PORTAL.lock(|p| f(&mut p.borrow_mut()))
}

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
    for _ in 0..2 {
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
    wifi: &mut WifiController<'static>,
    stack: Stack<'static>,
    store: &Store,
    mac: [u8; 6],
    here: Option<&str>,
) -> End {
    let first = store.networks().is_empty();
    if first {
        tell(News::Setup(Progress::New)).await;
    }
    let mut here = here.map(String::from);
    // The order stays, or it would change under a finger.
    let mut all = Vec::<Around>::new();
    let mut found = Vec::new();
    loop {
        found = or_before(networks(wifi).await, found);
        let known = store.networks();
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
        let i = match select(wanted(), Timer::after(Duration::from_secs(8))).await {
            Either::First(Wanted::Join(i)) => i,
            Either::First(Wanted::Leave) if here.is_some() => return End::Stayed,
            Either::First(Wanted::Leave) => return End::Off,
            _ => continue,
        };
        let chosen = all.get(i).cloned();
        let password = match &chosen {
            Some(a) if a.access == Access::Open => Some(String::new()),
            Some(a) => known.iter().find(|n| n.name == a.name).map(|n| n.password.clone()),
            None => None,
        };
        here = None;
        if let (Some(a), Some(password)) = (&chosen, password) {
            let network = Network { name: a.name.clone(), password };
            if join(wifi, stack, &network, |sta, _| Config::Station(sta)).await {
                store.learn(&network.name, &network.password);
                return End::On(network.name);
            }
            tell(News::Setup(Progress::Refused)).await;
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
    wifi: &mut WifiController<'static>,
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
    let code = Box::leak(Box::new(portal::code(&name, &key)));
    portal(|p| *p = Portal { networks: found.to_vec(), state: State::Waiting, chosen: Some(chosen.unwrap_or_default()), zone: None });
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
    while CHOSEN.try_receive().is_ok() {}
    tell(News::Welcome { code, name: name.clone(), key: key.clone() }).await;
    let end = loop {
        match select3(wifi.wait_for_access_point_connected_event_async(), CHOSEN.receive(), wanted()).await {
            Either3::First(Ok(EventInfo::Connected(_))) => {
                println!("a phone joined");
                tell(News::Setup(Progress::Phone)).await;
            }
            Either3::First(_) => {}
            Either3::Second(network) => {
                tell(News::Setup(Progress::Joining)).await;
                // Our own network stays up meanwhile, on the same channel:
                // there's only one radio.
                if join(wifi, stack, &network, |sta, channel| Config::AccessPointStation(sta, own(channel))).await {
                    // Clocks where the phone is are clocks where the knob is.
                    let zone = portal(|p| {
                        p.state = State::Online;
                        p.zone.take()
                    });
                    if let Some(zone) = zone {
                        store.set(ZONE, &zone);
                    }
                    store.learn(&network.name, &network.password);
                    tell(News::Wifi { name: network.name, bars: 3 }).await;
                    // For the page to hear about it.
                    Timer::after(Duration::from_secs(4)).await;
                    break Phone::Joined;
                }
                portal(|p| p.state = State::Refused);
                tell(News::Setup(Progress::Refused)).await;
            }
            Either3::Third(Wanted::Leave) => break Phone::Leave,
            Either3::Third(_) => break Phone::Back,
        }
    };
    _ = wifi.set_config(&Config::Station(StationConfig::default()));
    end
}

async fn join(
    wifi: &mut WifiController<'static>,
    stack: Stack<'static>,
    network: &Network,
    config: impl Fn(StationConfig, u8) -> Config,
) -> bool {
    let at = stations(wifi, core::slice::from_ref(network)).await.into_iter().find(|a| a.ssid.as_str() == network.name);
    let (Some(at), Some(password)) = (at, authentication(&network.password)) else { return false };
    if wifi.is_connected() {
        _ = with_timeout(Duration::from_secs(2), wifi.disconnect_async()).await;
    }
    if wifi.set_config(&config(station(&at, password), at.channel)).is_err() {
        return false;
    }
    let joined = with_timeout(Duration::from_secs(15), wifi.connect_async()).await;
    let online = matches!(joined, Ok(Ok(_)))
        && with_timeout(Duration::from_secs(12), stack.wait_config_up()).await.is_ok();
    println!("{}", if online { "joined another network" } else { "couldn't join" });
    if !online {
        _ = with_timeout(Duration::from_secs(2), wifi.disconnect_async()).await;
    }
    online
}

async fn networks(wifi: &mut WifiController<'static>) -> Vec<Found> {
    let mut found = Vec::<Found>::new();
    for at in stations(wifi, &[]).await {
        let name = at.ssid.as_str();
        if name.is_empty() || found.iter().any(|f| f.name == name) || found.len() == 20 {
            continue;
        }
        let open = at.auth_method.is_none_or(|m| m == esp_radio::wifi::AuthenticationMethod::None);
        found.push(Found { name: String::from(name), open, bars: bars(at.signal_strength.into()) });
    }
    found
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

#[embassy_executor::task(pool_size = 2)]
async fn pages(stack: Stack<'static>) {
    let (mut rx, mut tx) = (vec![0; 1536], vec![0; 4096]);
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(Duration::from_secs(8)));
        if socket.accept(80).await.is_ok() {
            _ = page(&mut socket).await;
            socket.close();
            _ = socket.flush().await;
        }
    }
}

async fn page(socket: &mut TcpSocket<'_>) -> Result<(), embassy_net::tcp::Error> {
    let mut buf = Vec::new();
    let Some(Request { method, path, body }) = read(socket, &mut buf).await? else { return Ok(()) };
    let (answer, chosen) = portal(|p| p.answer(method, path, body));
    if let Some((name, password)) = chosen {
        _ = CHOSEN.try_send(Network { name, password });
    }
    socket.write_all(answer.head().as_bytes()).await?;
    socket.write_all(answer.body.as_bytes()).await
}
