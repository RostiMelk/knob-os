use house::outside::{clock, kind, sun, time, weather};
use house::zone::{self, Date, days};
use shell::services::Sky;

fn at(year: i32, month: u8, day: u8, hour: i64, minute: i64) -> i64 {
    days(year, month, day) * 86_400 + hour * 3600 + minute * 60
}

fn ahead(name: &str, utc: i64) -> i32 {
    zone::find(name).unwrap().ahead(utc)
}

#[test]
fn days_have_dates() {
    for n in -200_000..200_000 {
        let d = Date::of(n);
        assert_eq!(days(d.year, d.month, d.day), n);
    }
    assert_eq!(Date::of(days(2026, 12, 30)), Date { year: 2026, month: 12, day: 30, weekday: 2 });
    assert_eq!(Date::of(days(2028, 2, 29)).weekday, 1);
}

#[test]
fn clocks_change_when_they_do() {
    let spring = at(2026, 3, 29, 1, 0);
    assert_eq!((ahead("Europe/Oslo", spring - 1), ahead("Europe/Oslo", spring)), (3600, 7200));
    let autumn = at(2026, 10, 25, 1, 0);
    assert_eq!((ahead("Europe/Oslo", autumn - 1), ahead("Europe/Oslo", autumn)), (7200, 3600));
    let spring = at(2026, 3, 8, 7, 0);
    assert_eq!((ahead("America/New_York", spring - 1), ahead("America/New_York", spring)), (-18_000, -14_400));
    // Summer over New Year.
    assert_eq!(ahead("Australia/Sydney", at(2026, 1, 1, 0, 0)), 11 * 3600);
    assert_eq!(ahead("Australia/Sydney", at(2026, 7, 1, 0, 0)), 10 * 3600);
    // No summer, and an old name.
    assert_eq!(ahead("Asia/Calcutta", 0), 19_800);
    assert_eq!(ahead("Asia/Kathmandu", 0), 20_700);
}

#[test]
fn only_real_places_are_known() {
    assert_eq!(zone::known("Europe/Oslo").as_deref(), Some("Europe/Oslo"));
    for name in ["", "Europe", "Europe/Osl", "Nowhere", "Europe/Oslo 59.92", "\n"] {
        assert_eq!(zone::known(name), None, "{name:?}");
    }
}

#[test]
fn a_time_server_is_understood() {
    let mut answer = [0; 48];
    (answer[0], answer[1]) = (0x24, 3);
    let seconds = at(2026, 12, 30, 12, 9) + 36;
    answer[40..44].copy_from_slice(&((seconds + 2_208_988_800) as u32).to_be_bytes());
    answer[44] = 0x80;
    let now = time(&answer).unwrap();
    assert_eq!(now, seconds * 1000 + 500);
    let (clock, date) = clock(now, &zone::find("Europe/Oslo").unwrap());
    assert_eq!(clock.since_midnight, ((13 * 60 + 9) * 60 + 36) * 1000 + 500);
    assert_eq!((clock.weekday, clock.day, date.month), (2, 30, 12));
    // It doesn't know the time itself, or it's no server.
    answer[1] = 0;
    assert_eq!(time(&answer), None);
    assert_eq!(time(&[0x24, 1]), None);
    assert_eq!(time(&[]), None);
}

const HOURS: &str = r#"{"type":"Feature","properties":{"meta":{"units":{"air_temperature":"celsius"}},"timeseries":[
{"time":"2026-12-29T23:00:00Z","data":{"instant":{"details":{"air_temperature":-1.1,"relative_humidity":81.3,"wind_speed":1.6}},"next_12_hours":{"summary":{"symbol_code":"clearsky_day"},"details":{}},"next_1_hours":{"summary":{"symbol_code":"partlycloudy_night"},"details":{"precipitation_amount":0.0}}}},
{"time":"2026-12-30T00:00:00Z","data":{"instant":{"details":{"air_temperature":-7.5,"relative_humidity":82.7,"wind_speed":1.5}}}},
{"time":"2026-12-30T01:00:00Z","data":{"instant":{"details":{"air_temperature":3.4,"relative_humidity":83.1,"wind_speed":1.3}}}}]}}"#;

#[test]
fn a_forecast_is_understood() {
    let w = weather(HOURS, 30, Some((559, 919))).unwrap();
    assert_eq!((w.sky, w.night), (Sky::Partly, true));
    assert_eq!((w.degrees, w.high, w.low), (-1, 3, -8));
    assert_eq!((w.wind, w.damp), (2, 81));
    assert!(weather("", 0, None).is_none());
    assert!(weather(&HOURS[..300], 0, None).is_none());
}

#[test]
fn every_kind_of_weather_has_a_picture() {
    let kinds = [
        ("clearsky_day", Sky::Clear, Some(false)),
        ("fair_polartwilight", Sky::Fair, Some(true)),
        ("fog", Sky::Fog, None),
        ("lightrain", Sky::Drizzle, None),
        ("lightrainshowers_day", Sky::Showers, Some(false)),
        ("heavyrainshowersandthunder_night", Sky::Thunder, Some(true)),
        ("lightssnowshowersandthunder_day", Sky::Thunder, Some(false)),
        ("heavysleetshowers_day", Sky::Sleet, Some(false)),
        ("heavysnow", Sky::Snow, None),
        ("partlycloudy_day", Sky::Partly, Some(false)),
    ];
    let mut px = vec![0; house::sky::PIXELS];
    for (symbol, sky, night) in kinds {
        assert_eq!(kind(symbol), (sky, night), "{symbol}");
        for night in [false, true] {
            assert!(house::sky::paint(house::sky::picture(sky, night), &mut px).is_some());
        }
    }
}

#[test]
fn the_sun_may_stay_away() {
    let day = r#"{"properties":{"body":"Sun","sunrise":{"time":"2026-12-30T09:19+01:00","azimuth":139.44},"sunset":{"time":"2026-12-30T15:19+01:00","azimuth":220.62}}}"#;
    assert_eq!(sun(day), Some((559, 919)));
    let dark = r#"{"properties":{"body":"Sun","sunrise":{"time":null,"azimuth":null},"sunset":{"time":null,"azimuth":null}}}"#;
    assert_eq!(sun(dark), None);
    assert_eq!(sun("busy"), None);
}
