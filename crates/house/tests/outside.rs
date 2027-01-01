use house::outside::{ahead as forecast, clock, kind, sun, time, weather};
use house::zone::{self, Date, days};
use shell::{Hour, Sky};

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
    assert!(zone::find("Europe/Oslo").is_some());
    for name in ["", "Europe", "Europe/Osl", "Nowhere", "Europe/Oslo 59.92", "\n"] {
        assert_eq!(zone::find(name), None, "{name:?}");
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
    let w = weather(HOURS, 30, at(2026, 12, 29, 23, 30), Some((559, 919))).unwrap();
    assert_eq!((w.sky, w.night), (Sky::Partly, true));
    assert_eq!((w.degrees, w.high, w.low), (-1, 3, -8));
    assert_eq!((w.wind, w.damp), (2, 81));
    assert_eq!((w.starts, w.hours[0]), (0, Hour { sky: Sky::Partly, degrees: -1, rain: 0 }));
    assert_eq!(w.hours[1..3].iter().map(|h| h.degrees).collect::<Vec<_>>(), [-8, 3]);
    assert_eq!(w.hours[23], w.hours[2], "nobody knows that far ahead");
    assert_eq!(weather(HOURS, 65, at(2026, 12, 30, 0, 5), None).unwrap().starts, 0, "it's an hour old");
    assert!(weather("", 0, 0, None).is_none());
    assert!(weather(&HOURS[..300], 0, 0, None).is_none());
}

#[test]
fn every_hour_has_its_own_weather() {
    let hour = |degrees: i32, then: &str| format!(r#"{{"data":{{"instant":{{"details":{{"air_temperature":{degrees}}}}}{then}}}}}"#);
    let of = |name: &str, symbol: &str, mm: f32| format!(r#","{name}":{{"summary":{{"symbol_code":"{symbol}"}},"details":{{"precipitation_amount":{mm}}}}}"#);
    let hours = [hour(4, &of("next_1_hours", "lightrain", 0.3)), hour(2, &of("next_6_hours", "heavysnow", 12.0)), hour(1, "")].join(",");
    let w = weather(&format!(r#"{{"timeseries":[{hours}]}}"#), 23 * 60 + 5, 0, None).unwrap();
    assert_eq!(w.starts, 23);
    let rain = Hour { sky: Sky::Drizzle, degrees: 4, rain: 3 };
    assert_eq!(w.hours[..3], [rain, Hour { sky: Sky::Snow, degrees: 2, rain: 20 }, Hour { sky: Sky::Snow, degrees: 1, rain: 20 }]);
}

#[test]
fn every_kind_of_weather_has_a_name() {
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
    for (symbol, like, night) in kinds {
        assert_eq!(kind(symbol), (like, night), "{symbol}");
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

#[test]
fn the_assistant_knows_what_the_weather_will_be() {
    let hour = |time: &str, degrees: f32, then: &str| {
        format!(r#"{{"time":"2026-12-30T{time}:00:00Z","data":{{"instant":{{"details":{{"air_temperature":{degrees}}}}}{then}}}}}"#)
    };
    let rain = r#","next_1_hours":{"summary":{"symbol_code":"fog"}},"next_6_hours":{"summary":{"symbol_code":"rain"},"details":{"precipitation_amount":4.1}}"#;
    let hours = [hour("15", 3.4, rain), hour("16", 9.0, rain), hour("17", -0.6, rain), hour("23", 9.0, "")].join(",");
    let zone = zone::find("Europe/Oslo").unwrap();
    let told = forecast(&format!(r#"{{"timeseries":[{hours}]}}"#), &zone);
    assert_eq!(told, "Wednesday 16:00 to 22:00: Rain, 3°C, 4.1 mm. Wednesday 18:00 to 00:00: Rain, -1°C, 4.1 mm. ");
    assert_eq!(forecast("busy", &zone), "");
}
