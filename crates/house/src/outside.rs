//! The time and the weather. The weather is from MET Norway (CC BY 4.0), which
//! has it for all of the world.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use core::net::SocketAddrV4;

use embassy_time::{Duration, Instant, Timer};
use shell::gfx::{H, Image, W};
use shell::services::{Clock, Sky, Weather};

use crate::json;
use crate::link::{News, tell};
use crate::net::{Ask, Net};
use crate::zone::{self, Date, Zone};
use crate::Memory;

/// Under which a time zone is remembered.
pub const ZONE: &str = "zone";

const CLOCKS: [&str; 2] = ["time.cloudflare.com", "pool.ntp.org"];
/// They ask to be told who's asking.
const WHO: (&str, &str) = ("User-Agent", "knob-os/0.1");
const FORECAST: &str = "https://api.met.no/weatherapi/locationforecast/2.0/compact";
const SUN: &str = "https://api.met.no/weatherapi/sunrise/3.0/sun";

const DAY_MS: i64 = 86_400_000;
/// A clock on a chip is off by a second or so a day.
const CHECK_CLOCK: Duration = Duration::from_secs(6 * 3600);
const CHECK_SKY: Duration = Duration::from_secs(30 * 60);
/// Weather older than this is no longer the weather.
const STALE: Duration = Duration::from_secs(3 * 3600);

/// Milliseconds since 1970, from what a time server answered.
pub fn time(answer: &[u8]) -> Option<i64> {
    let word = |at: usize| Some(u32::from_be_bytes(answer.get(at..at + 4)?.try_into().ok()?));
    // From a server, and one that knows the time itself.
    if answer.first()? & 7 != 4 || !(1..16).contains(answer.get(1)?) {
        return None;
    }
    let (seconds, part) = (word(40)? as i64, word(44)? as i64);
    // Since 1900, which starts over in 2036.
    let seconds = if seconds < 1 << 31 { seconds + (1 << 32) } else { seconds } - 2_208_988_800;
    (seconds > zone::days(2026, 1, 1) * 86_400).then_some(seconds * 1000 + (part * 1000 >> 32))
}

/// What the clocks in `zone` say.
pub fn clock(utc_ms: i64, zone: &Zone) -> (Clock, Date) {
    let here = utc_ms + zone.ahead(utc_ms.div_euclid(1000)) as i64 * 1000;
    let date = Date::of(here.div_euclid(DAY_MS));
    let clock = Clock { since_midnight: here.rem_euclid(DAY_MS) as u32, weekday: date.weekday, day: date.day, told: 0 };
    (clock, date)
}

/// `clearsky_day`, `heavyrainshowersandthunder_night`, `fog` and so on, and
/// whether that's at night if it says.
pub fn kind(symbol: &str) -> (Sky, Option<bool>) {
    let (name, when) = symbol.split_once('_').unwrap_or((symbol, ""));
    let sky = match name {
        // The most telling part first: a thunderstorm is one before it's rain.
        n if n.contains("thunder") => Sky::Thunder,
        n if n.contains("sleet") => Sky::Sleet,
        n if n.contains("snowshowers") => Sky::SnowShowers,
        n if n.contains("snow") => Sky::Snow,
        n if n.contains("rainshowers") => Sky::Showers,
        "lightrain" => Sky::Drizzle,
        n if n.contains("rain") => Sky::Rain,
        "fog" => Sky::Fog,
        "partlycloudy" => Sky::Partly,
        "cloudy" => Sky::Cloudy,
        "fair" => Sky::Fair,
        _ => Sky::Clear,
    };
    (sky, (!when.is_empty()).then_some(when != "day"))
}

fn round(v: f64) -> i32 {
    (if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i32
}

/// The first hour of a forecast, and how warm and cold the day after it gets.
pub fn weather(forecast: &str, minute: u16, sun: Option<(u16, u16)>) -> Option<Weather> {
    let hours = json::inside(forecast, "timeseries")?;
    let hours = || hours.split("{\"time\":").skip(1);
    let first = hours().next()?;
    let symbol = ["next_1_hours", "next_6_hours", "next_12_hours"].iter().find_map(|n| json::text(json::inside(first, n)?, "symbol_code"))?;
    let (sky, night) = kind(&symbol);
    let warm = || hours().take(24).filter_map(|h| json::number(h, "air_temperature"));
    let degrees = json::number(first, "air_temperature")?;
    let small = |v: f64| round(v).clamp(-99, 99) as i8;
    Some(Weather {
        sky,
        night: night.unwrap_or_else(|| sun.map_or(!(6 * 60..21 * 60).contains(&minute), |(rise, set)| !(rise..set).contains(&minute))),
        degrees: small(degrees),
        high: small(warm().fold(degrees, f64::max)),
        low: small(warm().fold(degrees, f64::min)),
        wind: round(json::number(first, "wind_speed").unwrap_or(0.0)).clamp(0, 99) as u8,
        damp: round(json::number(first, "relative_humidity").unwrap_or(0.0)).clamp(0, 100) as u8,
        sun,
        image: None,
        shade: 0,
    })
}

/// When it rises and sets, in minutes since midnight, if it does both.
pub fn sun(answer: &str) -> Option<(u16, u16)> {
    let of = |name| {
        let time = json::text(json::inside(answer, name)?, "time")?;
        let (hour, rest) = time.split_once('T')?.1.split_once(':')?;
        Some(hour.parse::<u16>().ok()? * 60 + rest.get(..2)?.parse::<u16>().ok()?)
    };
    Some((of("sunrise")?, of("sunset")?)).filter(|(rise, set)| rise < set)
}

/// Several kinds of weather share one.
pub fn picture(like: Sky, night: bool) -> &'static [u8] {
    match (like, night) {
        (Sky::Clear | Sky::Fair, false) => sky::CLEAR_DAY,
        (Sky::Clear | Sky::Fair, true) => sky::CLEAR_NIGHT,
        (Sky::Partly, false) => sky::PARTLY_DAY,
        (Sky::Cloudy, false) => sky::CLOUDY_DAY,
        (Sky::Partly | Sky::Cloudy, true) => sky::CLOUDY_NIGHT,
        (Sky::Fog, _) => sky::FOG,
        (Sky::Drizzle | Sky::Rain | Sky::Showers, false) => sky::RAIN_DAY,
        (Sky::Drizzle | Sky::Rain | Sky::Showers, true) => sky::RAIN_NIGHT,
        (Sky::Thunder, _) => sky::THUNDER,
        (Sky::Snow | Sky::SnowShowers | Sky::Sleet, false) => sky::SNOW_DAY,
        (Sky::Snow | Sky::SnowShowers | Sky::Sleet, true) => sky::SNOW_NIGHT,
    }
}

/// Pictures the interface may be looking at. The one before the last is free
/// again: they change hours apart.
#[derive(Default)]
struct Pictures {
    places: [Option<&'static mut [u16]>; 2],
    last: usize,
    shows: Option<&'static [u8]>,
}

impl Pictures {
    fn get(&mut self, like: Sky, night: bool) -> Option<Image> {
        let jpeg = picture(like, night);
        if !self.shows.is_some_and(|s| core::ptr::eq(s, jpeg)) {
            self.last ^= 1;
            self.shows = None;
            let px = self.places[self.last].get_or_insert_with(|| Box::leak(vec![0; sky::PIXELS].into_boxed_slice()));
            sky::paint(jpeg, px)?;
            self.shows = Some(jpeg);
        }
        let px = self.places[self.last].as_deref()?;
        // SAFETY: the same memory, and it's never given back.
        let px = unsafe { core::slice::from_raw_parts(px.as_ptr().cast::<u8>(), px.len() * 2) };
        Some(Image::new(W as u16, H as u16, px))
    }
}

async fn ask_time(net: &impl Net) -> Option<i64> {
    let mut ask = [0; 48];
    // Version 4, from a client.
    ask[0] = 0x23;
    for name in CLOCKS {
        let Some(at) = net.find(name).await else { continue };
        let asked = Instant::now();
        let Some(answer) = net.shout(SocketAddrV4::new(at, 123), &ask, Duration::from_secs(2)).await else { continue };
        if let Some(now) = time(&answer) {
            // Half of the way there and back.
            return Some(now + asked.elapsed().as_millis() as i64 / 2);
        }
    }
    None
}

async fn get(net: &impl Net, url: &str) -> Option<String> {
    let answer = net.fetch(&Ask { headers: &[WHO], limit: 96 * 1024, wait: Duration::from_secs(20), ..Ask::get(url) }).await.ok()?;
    if !answer.ok() {
        return None;
    }
    String::from_utf8(answer.body).ok()
}

async fn ask_sun(net: &impl Net, zone: &Zone, date: Date, ahead: i32) -> Option<String> {
    let (north, east) = zone.place;
    let sign = if ahead < 0 { '-' } else { '+' };
    let minutes = ahead.unsigned_abs() / 60;
    get(net, &format!(
        "{SUN}?lat={north:.2}&lon={east:.2}&date={}-{:02}-{:02}&offset={sign}{:02}:{:02}",
        date.year, date.month, date.day, minutes / 60, minutes % 60
    )).await
}

/// Keeps telling the time, and the weather while it can be had.
pub async fn run(net: &impl Net, memory: &impl Memory) -> ! {
    let mut pictures = Pictures::default();
    // When this device was started, in ms since 1970, and when that was checked.
    let mut started: Option<(i64, Instant)> = None;
    let mut place = String::new();
    let mut here = zone::find(zone::HOME).expect("it's in the list");
    let mut sun_of: Option<(Date, Option<(u16, u16)>)> = None;
    let (mut look_at, mut seen_at, mut failed) = (Instant::now(), None::<Instant>, 0);
    loop {
        let name = memory.get(ZONE).unwrap_or_else(|| zone::HOME.into());
        if name != place {
            here = zone::find(&name).unwrap_or(here);
            (place, sun_of, look_at) = (name, None, Instant::now());
        }
        let online = net.address().is_some();
        if online && started.is_none_or(|(_, checked)| checked.elapsed() > CHECK_CLOCK) {
            let now = ask_time(net).await;
            // Without an answer the old one still goes, for a while.
            started = now.map(|t| (t - Instant::now().as_millis() as i64, Instant::now())).or(started);
        }
        let Some((zero, _)) = started else {
            Timer::after(Duration::from_secs(2)).await;
            continue;
        };
        let utc = zero + Instant::now().as_millis() as i64;
        let (now, date) = clock(utc, &here);
        tell(News::Time(now)).await;

        if online && Instant::now() >= look_at {
            if sun_of.is_none_or(|(day, _)| day != date) {
                let answer = ask_sun(net, &here, date, here.ahead(utc / 1000)).await;
                sun_of = answer.map(|a| (date, sun(&a)));
            }
            let (north, east) = here.place;
            let forecast = get(net, &format!("{FORECAST}?lat={north:.2}&lon={east:.2}")).await;
            let minute = (now.since_midnight / 60_000) as u16;
            let found = forecast.and_then(|f| weather(&f, minute, sun_of.and_then(|s| s.1)));
            if let Some(mut w) = found {
                w.image = pictures.get(w.sky, w.night);
                tell(News::Weather(Some(w))).await;
                (seen_at, failed) = (Some(Instant::now()), 0);
                look_at = Instant::now() + CHECK_SKY;
            } else {
                failed = (failed + 1).min(5);
                look_at = Instant::now() + Duration::from_secs(30 << failed);
            }
        }
        if seen_at.is_some_and(|t| t.elapsed() > STALE) {
            seen_at = None;
            tell(News::Weather(None)).await;
        }
        // Until the next minute, when it could be another day or summer.
        let left = 60_000 - (zero + Instant::now().as_millis() as i64).rem_euclid(60_000);
        Timer::after(Duration::from_millis(left as u64 + 5)).await;
    }
}
