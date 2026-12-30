//! Wi-Fi, and everything that needs it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::{Config as NetConfig, Runner, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_hal::peripherals::WIFI;
use esp_hal::rng::{Rng, Trng, TrngSource};
use esp_hal::time::Duration as HalDuration;
use esp_println::println;
use esp_radio::wifi::scan::{AccessPointInfo, ScanConfig, ScanTypeConfig};
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config, ControllerConfig, Interface, Password, Ssid, WifiController};
use house::link::{News, Wanted, tell, wanted};
use mbedtls_rs::{Certificate, Tls};
use shell::assets::STATIONS;
use static_cell::StaticCell;

use crate::power::{self, Gauge};
use crate::store::{Network, Store};
use crate::setup::{End, choose};
use crate::web::{Web, roots};
use crate::serve::{chime_at, serve};

/// How many connections and the like there can be at once.
const SOCKETS: usize = 18;

pub fn run(wifi: WIFI<'static>, store: Store, gauge: Gauge) -> ! {
    static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();
    static RESOURCES: StaticCell<StackResources<SOCKETS>> = StaticCell::new();

    // Half of the default buffers: what we stream is a song's cover, not video.
    let config = ControllerConfig::default()
        .with_static_rx_buf_num(6)
        .with_dynamic_rx_buf_num(16)
        .with_dynamic_tx_buf_num(16)
        .with_rx_queue_size(16)
        .with_tx_queue_size(16);
    let controller = WifiController::new(wifi, config).expect("Wi-Fi starts");
    // SAFETY: the radio is on from here, and its noise makes the numbers random.
    unsafe { TrngSource::increase_entropy_source_counter() };
    static RANDOM: StaticCell<Trng> = StaticCell::new();
    static TLS: StaticCell<Tls<'static>> = StaticCell::new();
    static ROOTS: StaticCell<Certificate<'static>> = StaticCell::new();
    static STORE: StaticCell<Store> = StaticCell::new();
    let tls = TLS.init(Tls::new(RANDOM.init(Trng::try_new().unwrap())).unwrap());
    let store = STORE.init(store);
    let random = Rng::new();
    let seed = (random.random() as u64) << 32 | random.random() as u64;
    let (stack, runner) =
        embassy_net::new(Interface::station(), NetConfig::dhcpv4(Default::default()), RESOURCES.init(StackResources::new()), seed);
    EXECUTOR.init(esp_rtos::embassy::Executor::new()).run(|spawner: Spawner| {
        spawner.spawn(preferences(store).unwrap());
        spawner.spawn(power::watch(gauge).unwrap());
        spawner.spawn(packets(runner).unwrap());
        let mac = crate::setup::start(spawner, seed ^ 1);
        spawner.spawn(connection(controller, stack, store, mac).unwrap());
        let web = Web { stack, tls, roots: ROOTS.init(roots()) };
        spawner.spawn(speakers(web, store).unwrap());
        spawner.spawn(outside(web, store).unwrap());
        for _ in 0..3 {
            spawner.spawn(serve(stack, 80).unwrap());
        }
        spawner.spawn(serve(stack, house::spotify::PORT).unwrap());
        spawner.spawn(playlists(web, store).unwrap());
    })
}

#[embassy_executor::task]
async fn packets(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

#[embassy_executor::task]
async fn preferences(store: &'static Store) {
    house::preferences::run(store).await
}

// These keep a lot while they wait. Boxed, that isn't on the chip, where every
// byte of it would be one less for the stack.

#[embassy_executor::task]
async fn speakers(web: Web, store: &'static Store) {
    Box::pin(house::sonos::run(&web, store, &STATIONS, chime_at)).await
}

#[embassy_executor::task]
async fn outside(web: Web, store: &'static Store) {
    Box::pin(house::outside::run(&web, store)).await
}

#[embassy_executor::task]
async fn playlists(web: Web, store: &'static Store) {
    Box::pin(house::spotify::run(&web, store, || Rng::new().random())).await
}

pub fn bars(rssi: i32) -> u8 {
    match rssi {
        -60.. => 3,
        -72.. => 2,
        _ => 1,
    }
}

fn wait_s(tries: u32) -> u64 {
    [1, 2, 5, 10, 30][(tries as usize).min(4)]
}

/// Finds a network it knows, and goes back to it whenever it's lost.
#[embassy_executor::task]
async fn connection(mut wifi: WifiController<'static>, stack: Stack<'static>, store: &'static Store, mac: [u8; 6]) {
    println!("knows {} networks", store.networks().len());
    let mut tries = 0;
    let mut here = None;
    loop {
        let known = store.networks();
        if here.is_none() && !known.is_empty() {
            here = join(&mut wifi, &known).await;
        }
        let Some(name) = here.take() else {
            if tries == 0 && !known.is_empty() {
                tell(News::Wifi { name: String::new(), bars: 0 }).await;
            }
            tries += 1;
            let asked = known.is_empty()
                || matches!(select(wanted(), Timer::after(Duration::from_secs(wait_s(tries - 1)))).await, Either::First(_));
            if asked && let End::On(name) = choose(&mut wifi, stack, store, mac, None).await {
                here = Some(name);
            }
            continue;
        };
        if embassy_time::with_timeout(Duration::from_secs(20), stack.wait_config_up()).await.is_err() {
            println!("no address");
            _ = wifi.disconnect_async().await;
            tries += 1;
            continue;
        }
        tries = 0;
        println!("online");
        crate::room::tell();
        let mut shown = 0;
        loop {
            let now = wifi.rssi().map_or(1, bars);
            if now != shown {
                shown = now;
                tell(News::Wifi { name: name.clone(), bars: now }).await;
            }
            match select3(wifi.wait_for_disconnect_async(), wanted(), Timer::after(Duration::from_secs(10))).await {
                Either3::First(_) => {
                    println!("lost the network");
                    break tell(News::Wifi { name, bars: 0 }).await;
                }
                Either3::Second(Wanted::Look) => match choose(&mut wifi, stack, store, mac, Some(&name)).await {
                    End::Stayed => {}
                    End::On(name) => break here = Some(name),
                    End::Off => break,
                },
                _ => {}
            }
        }
    }
}

/// What's around, the strongest first.
pub async fn stations(wifi: &mut WifiController<'static>, networks: &[Network]) -> Vec<AccessPointInfo> {
    let look = |name: Option<Ssid>| {
        let long = ScanTypeConfig::Active { min: HalDuration::from_millis(100), max: HalDuration::from_millis(300) };
        let all = ScanConfig::default().with_scan_type(long).with_show_hidden(true);
        if let Some(name) = name { all.with_ssid(name) } else { all }
    };
    let mut found = wifi.scan_async(&look(None)).await.unwrap_or_default();
    // A hidden one only answers to its name.
    for network in networks {
        if !found.iter().any(|a| a.ssid.as_str() == network.name)
            && let Ok(name) = Ssid::try_from(network.name.as_str())
        {
            found.extend(wifi.scan_async(&look(Some(name))).await.unwrap_or_default());
        }
    }
    found.sort_unstable_by_key(|a| -a.signal_strength);
    found
}

/// `None` if no network could have this password.
pub fn authentication(password: &str) -> Option<AuthenticationMethodConfig> {
    Some(match password {
        "" => AuthenticationMethodConfig::Open,
        password => AuthenticationMethodConfig::Wpa2Personal(Password::try_from(password).ok()?),
    })
}

pub fn station(at: &AccessPointInfo, password: AuthenticationMethodConfig) -> StationConfig {
    StationConfig::default()
        .with_ssid(at.ssid.clone())
        .with_bssid(at.bssid)
        .with_channel(at.channel)
        .with_authentication(password)
}

/// Joins the one that was used last, of those that are here, by its nearest
/// station.
async fn join(wifi: &mut WifiController<'static>, networks: &[Network]) -> Option<String> {
    let found = stations(wifi, networks).await;
    println!("{} stations around", found.len());
    for network in networks {
        let Some(at) = found.iter().find(|a| a.ssid.as_str() == network.name) else { continue };
        let Some(password) = authentication(&network.password) else { continue };
        if wifi.set_config(&Config::Station(station(at, password))).is_ok() && wifi.connect_async().await.is_ok() {
            return Some(network.name.clone());
        }
        println!("couldn't join");
    }
    None
}
