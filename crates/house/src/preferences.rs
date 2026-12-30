//! Keeps how they like the knob.

use alloc::string::ToString;
use core::ops::RangeInclusive;

use embassy_time::{Duration, with_timeout};
use shell::{Event, Module, Preferences};

use crate::link::{preferred, tell};
use crate::{Key, Memory};

/// Saving holds up everything for a moment, so it waits for the hand to rest.
const REST: Duration = Duration::from_secs(2);

pub fn read(memory: &impl Memory) -> Preferences {
    let usual = Preferences::DEFAULT;
    let number = |key, within: RangeInclusive<u8>, usual| {
        memory.get(key).and_then(|v| v.parse().ok()).filter(|v| within.contains(v)).unwrap_or(usual)
    };
    Preferences {
        light: number(Key::Light, 1..=100, usual.light),
        calm: memory.get(Key::Calm).map_or(usual.calm, |v| v == "1"),
        app: memory.get(Key::App).and_then(|id| Module::ALL.into_iter().find(|m| m.manifest().id == id)),
        station: number(Key::Station, 0..=u8::MAX, usual.station),
        minutes: number(Key::Minutes, 1..=60, usual.minutes),
    }
}

pub fn save(memory: &impl Memory, preferences: Preferences) {
    memory.set(Key::Light, &preferences.light.to_string());
    memory.set(Key::Calm, if preferences.calm { "1" } else { "0" });
    if let Some(app) = preferences.app {
        memory.set(Key::App, app.manifest().id);
    }
    memory.set(Key::Station, &preferences.station.to_string());
    memory.set(Key::Minutes, &preferences.minutes.to_string());
}

pub async fn run(memory: &impl Memory) {
    tell(Event::Preferences(read(memory))).await;
    loop {
        let mut last = preferred().await;
        while let Ok(newer) = with_timeout(REST, preferred()).await {
            last = newer;
        }
        save(memory, last);
    }
}
