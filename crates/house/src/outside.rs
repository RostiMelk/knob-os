//! The time and the weather. The weather is from MET Norway (CC BY 4.0), which
//! has it for all of the world.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use core::net::SocketAddrV4;

use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use shell::gfx::sky::{Clouds, Glow, Look};
use shell::{Clock, DAYS, Event, Sky, USUAL_DAY, Weather};

use crate::json;
use crate::aside::aside;
use crate::link::{News, tell};
use crate::net::{Ask, Net};
use crate::place::{self, Place, Town};
use crate::zone::{self, Date, Zone};
use crate::{Memory, qr};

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
    let clock = Clock { since_midnight: here.rem_euclid(DAY_MS) as u32, weekday: date.weekday, day: date.day, date: here.div_euclid(DAY_MS) as u32 };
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
    let hours = || json::items(hours);
    let first = hours().next()?;
    let symbol = ["next_1_hours", "next_6_hours", "next_12_hours"].iter().find_map(|n| json::text(json::inside(first, n)?, "symbol_code"))?;
    let (sky, night) = kind(&symbol);
    let warm = || hours().take(24).filter_map(|h| json::number(h, "air_temperature"));
    let degrees = json::number(first, "air_temperature")?;
    let small = |v: f64| round(v).clamp(-99, 99) as i8;
    Some(Weather {
        sky,
        night: night.unwrap_or_else(|| {
            let (rise, set) = sun.unwrap_or(USUAL_DAY);
            !(rise..set).contains(&minute)
        }),
        degrees: small(degrees),
        high: small(warm().fold(degrees, f64::max)),
        low: small(warm().fold(degrees, f64::min)),
        wind: round(json::number(first, "wind_speed").unwrap_or(0.0)).clamp(0, 99) as u8,
        damp: round(json::number(first, "relative_humidity").unwrap_or(0.0)).clamp(0, 100) as u8,
        sun,
        look: None,
    })
}

/// What it's going to be like for two days, six hours at a time, for the
/// assistant.
pub fn ahead(forecast: &str, zone: &Zone) -> String {
    const HOUR: i64 = 3600;
    let mut out = String::new();
    let mut parts = 0;
    for hour in json::items(json::inside(forecast, "timeseries").unwrap_or("[]")) {
        let Some(at) = json::text(hour, "time").and_then(|t| zone::moment(&t)) else { continue };
        let (from, _) = clock(at * 1000, zone);
        let starts = from.since_midnight as i64 / 1000 / HOUR;
        if parts > 0 && starts % 6 != 0 {
            continue;
        }
        let Some(then) = json::inside(hour, "next_6_hours") else { continue };
        let Some((sky, _)) = json::text(then, "symbol_code").map(|s| kind(&s)) else { continue };
        let ends = (starts + 6) % 24;
        let day = DAYS[from.weekday as usize % 7];
        out += &format!(
            "{day} {starts:02}:00 to {ends:02}:00: {sky:?}, {}°C, {} mm. ",
            round(json::number(hour, "air_temperature").unwrap_or(0.0)),
            json::number(then, "precipitation_amount").unwrap_or(0.0)
        );
        parts += 1;
        if parts == 9 {
            break;
        }
    }
    out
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

/// Memory for skies the interface may be looking at. The one before the last is
/// free again: they change hours apart.
#[derive(Default)]
struct Skies {
    places: [Option<Painting>; 2],
    last: usize,
    shows: Option<(Sky, bool, u8)>,
}

/// It's never given back, though it can be painted over.
struct Painting {
    clouds: &'static mut [Clouds; 2],
    glow: &'static mut Glow,
    look: Option<&'static mut Look>,
}

/// SAFETY: nobody may look at it any more by the time it changes.
unsafe fn lend<T>(kept: &mut &'static mut T) -> &'static T {
    unsafe { &*core::ptr::from_ref(&**kept) }
}

impl Painting {
    fn new() -> Painting {
        fn zeros<T>() -> &'static mut T {
            const { assert!(align_of::<T>() <= align_of::<u128>()) };
            // SAFETY: large enough, and clouds and light can be zeros.
            unsafe { &mut *vec![0u128; size_of::<T>().div_ceil(16)].leak().as_mut_ptr().cast() }
        }
        Painting { clouds: zeros(), glow: zeros(), look: None }
    }

    fn paint(&mut self, like: Sky, night: bool, wind: u8) {
        let [far, near] = &mut *self.clouds;
        aside(|| sky::paint(like, night, [far, near], self.glow));
        // SAFETY: see `Skies`.
        let ([far, near], glow) = unsafe { (lend(&mut self.clouds), lend(&mut self.glow)) };
        let look = sky::look(like, night, wind, [far, near], glow);
        match &mut self.look {
            Some(old) => **old = look,
            none => *none = Some(Box::leak(Box::new(look))),
        }
    }
}

impl Skies {
    fn get(&mut self, like: Sky, night: bool, wind: u8) -> Option<&'static Look> {
        // A little more or less wind isn't worth starting over for.
        let wanted = (like, night, wind / 3);
        if self.shows != Some(wanted) {
            self.last ^= 1;
            self.shows = Some(wanted);
            self.places[self.last].get_or_insert_with(Painting::new).paint(like, night, wind);
        }
        let look = self.places[self.last].as_mut()?.look.as_mut()?;
        // SAFETY: as above.
        Some(unsafe { lend(look) })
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

async fn ask_sun(net: &impl Net, (north, east): (f32, f32), date: Date, ahead: i32) -> Option<String> {
    let sign = if ahead < 0 { '-' } else { '+' };
    let minutes = ahead.unsigned_abs() / 60;
    get(net, &format!(
        "{SUN}?lat={north:.2}&lon={east:.2}&date={}-{:02}-{:02}&offset={sign}{:02}:{:02}",
        date.year, date.month, date.day, minutes / 60, minutes % 60
    )).await
}

/// Keeps telling the time, and the weather while it can be had.
pub async fn run(net: &impl Net, memory: &impl Memory, town: &Town) -> ! {
    let mut skies = Skies::default();
    // When this device was started, in ms since 1970, and when that was checked.
    let mut started: Option<(i64, Instant)> = None;
    let mut lead = qr::Lead::new(place::PAGE);
    let mut place = Place::read(memory);
    let mut here = place.zone();
    town.show(&place.name);
    tell(News::Place(place.name.clone())).await;
    let mut sun_of: Option<(Date, Option<(u16, u16)>)> = None;
    let (mut look_at, mut seen_at, mut failed) = (Instant::now(), None::<Instant>, 0);
    loop {
        if let Some(code) = lead.new_one(net) {
            tell(Event::PlaceAt(code)).await;
        }
        let now_at = Place::read(memory);
        if now_at != place {
            (here, place, sun_of, look_at) = (now_at.zone(), now_at, None, Instant::now());
            town.show(&place.name);
            tell(News::Place(place.name.clone())).await;
            // The weather of another town is no weather.
            seen_at = None;
            town.expect(String::new());
            tell(Event::Weather(None)).await;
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
        tell(Event::Time(now)).await;

        if online && Instant::now() >= look_at {
            if sun_of.is_none_or(|(day, _)| day != date) {
                let answer = ask_sun(net, place.at, date, here.ahead(utc / 1000)).await;
                sun_of = answer.map(|a| (date, sun(&a)));
            }
            let (north, east) = place.at;
            let forecast = get(net, &format!("{FORECAST}?lat={north:.2}&lon={east:.2}")).await;
            let minute = (now.since_midnight / 60_000) as u16;
            let found = forecast.as_ref().and_then(|f| weather(f, minute, sun_of.and_then(|s| s.1)));
            if let Some(mut w) = found {
                town.expect(ahead(&forecast.unwrap_or_default(), &here));
                w.look = skies.get(w.sky, w.night, w.wind);
                tell(Event::Weather(Some(w))).await;
                (seen_at, failed) = (Some(Instant::now()), 0);
                look_at = Instant::now() + CHECK_SKY;
            } else {
                failed = (failed + 1).min(5);
                look_at = Instant::now() + Duration::from_secs(30 << failed);
            }
        }
        if seen_at.is_some_and(|t| t.elapsed() > STALE) {
            seen_at = None;
            town.expect(String::new());
            tell(Event::Weather(None)).await;
        }
        // Until the next minute, when it could be another day or summer.
        let left = 60_000 - (zero + Instant::now().as_millis() as i64).rem_euclid(60_000);
        if let Either::First(new) = select(town.moved(), Timer::after(Duration::from_millis(left as u64 + 5))).await {
            new.save(memory);
            // The one it was already, too: they're waiting for an answer.
            tell(News::Place(new.name)).await;
        }
    }
}
