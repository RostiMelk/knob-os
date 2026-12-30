//! What every way onto a network needs of the radio.

use alloc::string::String;
use alloc::vec::Vec;

use embassy_net::Stack;
use embassy_time::{Duration, with_timeout};
use esp_hal::time::Duration as HalDuration;
use esp_println::println;
use esp_radio::wifi::scan::{AccessPointInfo, ScanConfig, ScanTypeConfig};
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethod, AuthenticationMethodConfig, Config, Password, Ssid, WifiController};
use house::memory::Network;
use house::portal::Found;

pub type Wifi = WifiController<'static>;

pub fn bars(rssi: i32) -> u8 {
    match rssi {
        -60.. => 3,
        -72.. => 2,
        _ => 1,
    }
}

/// What's around, the strongest first, and also those of `hidden` that only
/// answer to their name.
pub async fn stations(wifi: &mut Wifi, hidden: &[Network]) -> Vec<AccessPointInfo> {
    let look = |name: Option<Ssid>| {
        let long = ScanTypeConfig::Active { min: HalDuration::from_millis(100), max: HalDuration::from_millis(300) };
        let all = ScanConfig::default().with_scan_type(long).with_show_hidden(true);
        if let Some(name) = name { all.with_ssid(name) } else { all }
    };
    let mut found = wifi.scan_async(&look(None)).await.unwrap_or_default();
    for network in hidden {
        if !found.iter().any(|a| a.ssid.as_str() == network.name)
            && let Ok(name) = Ssid::try_from(network.name.as_str())
        {
            found.extend(wifi.scan_async(&look(Some(name))).await.unwrap_or_default());
        }
    }
    found.sort_unstable_by_key(|a| -a.signal_strength);
    found
}

/// The names around, the strongest first.
pub async fn networks(wifi: &mut Wifi) -> Vec<Found> {
    let mut found = Vec::<Found>::new();
    for at in stations(wifi, &[]).await {
        let name = at.ssid.as_str();
        if name.is_empty() || found.iter().any(|f| f.name == name) || found.len() == 20 {
            continue;
        }
        let open = at.auth_method.is_none_or(|m| m == AuthenticationMethod::None);
        found.push(Found { name: String::from(name), open, bars: bars(at.signal_strength.into()) });
    }
    found
}

/// Joins a network by its nearest station, if it's among those `around`, and
/// says whether that got the knob an address. `config` can keep a network of
/// our own up beside it, on the same channel: there's only one radio.
pub async fn join(
    wifi: &mut Wifi,
    stack: Stack<'static>,
    network: &Network,
    around: &[AccessPointInfo],
    config: impl Fn(StationConfig, u8) -> Config,
) -> bool {
    let at = around.iter().find(|a| a.ssid.as_str() == network.name);
    let (Some(at), Some(password)) = (at, authentication(&network.password)) else { return false };
    if wifi.is_connected() {
        _ = with_timeout(Duration::from_secs(2), wifi.disconnect_async()).await;
    }
    let station = StationConfig::default()
        .with_ssid(at.ssid.clone())
        .with_bssid(at.bssid)
        .with_channel(at.channel)
        .with_authentication(password);
    if wifi.set_config(&config(station, at.channel)).is_err() {
        return false;
    }
    let joined = with_timeout(Duration::from_secs(15), wifi.connect_async()).await;
    let online = matches!(joined, Ok(Ok(_)))
        && with_timeout(Duration::from_secs(20), stack.wait_config_up()).await.is_ok();
    println!("{}", if online { "online" } else { "couldn't join" });
    if !online {
        _ = with_timeout(Duration::from_secs(2), wifi.disconnect_async()).await;
    }
    online
}

/// `None` if no network could have this password.
fn authentication(password: &str) -> Option<AuthenticationMethodConfig> {
    Some(match password {
        "" => AuthenticationMethodConfig::Open,
        password => AuthenticationMethodConfig::Wpa2Personal(Password::try_from(password).ok()?),
    })
}
