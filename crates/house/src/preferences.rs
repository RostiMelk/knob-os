//! Keeps how they like the knob.

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use embassy_time::{Duration, with_timeout};
use shell::alarms::{Alarm, Days, Set};
use shell::{Event, Module, Preferences, Station, Watch, lineup};

use crate::link::{preferred, tell};
use crate::{Key, Memory};

/// Saving holds up everything for a moment, so it waits for the hand to rest.
const REST: Duration = Duration::from_secs(2);

pub fn read(memory: &impl Memory, stations: &[Station]) -> Preferences {
    let usual = Preferences::DEFAULT;
    let number = |key, within: RangeInclusive<u8>, usual| {
        memory.get(key).and_then(|v| v.parse().ok()).filter(|v| within.contains(v)).unwrap_or(usual)
    };
    Preferences {
        light: number(Key::Light, 1..=100, usual.light),
        calm: memory.get(Key::Calm).map_or(usual.calm, |v| v == "1"),
        updates: memory.get(Key::Updates).map_or(usual.updates, |v| v == "1"),
        watch: memory.get(Key::Watch).and_then(|name| Watch::ALL.into_iter().find(|w| w.name() == name)).unwrap_or(usual.watch),
        rest: memory.get(Key::Rest).and_then(|v| v.parse().ok()).filter(|v| Preferences::RESTS.contains(v)).unwrap_or(usual.rest),
        app: memory.get(Key::App).and_then(|id| Module::ALL.into_iter().find(|m| m.manifest().id == id)),
        home: memory.get(Key::Home).map_or(usual.home, |v| v == "1"),
        order: lineup(&memory.get(Key::Order).unwrap_or_default()),
        // By name, as the list can change with an update.
        station: memory
            .get(Key::Station)
            .and_then(|name| stations.iter().position(|s| s.name == name))
            .map_or(usual.station, |i| i as u8),
        minutes: number(Key::Minutes, 1..=u8::MAX, usual.minutes),
        alarms: alarms(&memory.get(Key::Alarms).unwrap_or_default()),
        best: memory.get(Key::Best).and_then(|v| v.parse().ok()).unwrap_or(usual.best),
    }
}

/// From `420/31/1 570/96/0`: the minute, the days as bits, and whether it's on.
fn alarms(text: &str) -> Set {
    let mut set = Set::default();
    let read = |one: &str| {
        let mut parts = one.split('/');
        let mut next = || parts.next()?.parse::<u16>().ok();
        let (minute, days, on) = (next()?, next()?, next()?);
        (minute < 24 * 60).then_some(Alarm { minute, days: Days::from_bits(days as u8), on: on == 1 })
    };
    for (slot, alarm) in set.iter_mut().zip(text.split(' ').filter_map(read)) {
        *slot = Some(alarm);
    }
    set
}

pub fn save(memory: &impl Memory, preferences: Preferences, stations: &[Station]) {
    memory.set(Key::Light, &preferences.light.to_string());
    memory.set(Key::Calm, if preferences.calm { "1" } else { "0" });
    memory.set(Key::Updates, if preferences.updates { "1" } else { "0" });
    memory.set(Key::Watch, preferences.watch.name());
    memory.set(Key::Rest, &preferences.rest.to_string());
    if let Some(app) = preferences.app {
        memory.set(Key::App, app.manifest().id);
    }
    memory.set(Key::Home, if preferences.home { "1" } else { "0" });
    memory.set(Key::Order, &preferences.order.map(|m| m.manifest().id).join(","));
    if let Some(station) = stations.get(preferences.station as usize) {
        memory.set(Key::Station, station.name);
    }
    memory.set(Key::Minutes, &preferences.minutes.to_string());
    let alarms = preferences.alarms.iter().flatten();
    let alarms: Vec<_> = alarms.map(|a| format!("{}/{}/{}", a.minute, a.days.bits(), a.on as u8)).collect();
    memory.set(Key::Alarms, &alarms.join(" "));
    memory.set(Key::Best, &preferences.best.to_string());
}

pub async fn run(memory: &impl Memory, stations: &'static [Station]) {
    tell(Event::Stations(stations)).await;
    tell(Event::Preferences(read(memory, stations))).await;
    loop {
        let mut last = preferred().await;
        while let Ok(newer) = with_timeout(REST, preferred()).await {
            last = newer;
        }
        save(memory, last, stations);
    }
}
