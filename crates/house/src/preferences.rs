//! Keeps how they like the knob.

use alloc::string::ToString;
use core::ops::RangeInclusive;

use embassy_time::{Duration, with_timeout};
use shell::Module;
use shell::services::Preferences;

use crate::Memory;
use crate::link::{News, preferred, tell};

/// Saving holds up everything for a moment, so it waits for the hand to rest.
const REST: Duration = Duration::from_secs(2);

pub fn read(memory: &impl Memory) -> Preferences {
    let usual = Preferences::DEFAULT;
    let number = |key, within: RangeInclusive<u8>, usual| {
        memory.get(key).and_then(|v| v.parse().ok()).filter(|v| within.contains(v)).unwrap_or(usual)
    };
    Preferences {
        light: number("light", 1..=100, usual.light),
        calm: memory.get("calm").map_or(usual.calm, |v| v == "1"),
        app: memory.get("app").and_then(|id| Module::ALL.into_iter().find(|m| m.manifest().id == id)),
        station: number("station", 0..=u8::MAX, usual.station),
        minutes: number("minutes", 1..=60, usual.minutes),
    }
}

pub fn save(memory: &impl Memory, preferences: Preferences) {
    memory.set("light", &preferences.light.to_string());
    memory.set("calm", if preferences.calm { "1" } else { "0" });
    if let Some(app) = preferences.app {
        memory.set("app", app.manifest().id);
    }
    memory.set("station", &preferences.station.to_string());
    memory.set("minutes", &preferences.minutes.to_string());
}

pub async fn run(memory: &impl Memory) {
    tell(News::Preferences(read(memory))).await;
    loop {
        let mut last = preferred().await;
        while let Ok(newer) = with_timeout(REST, preferred()).await {
            last = newer;
        }
        save(memory, last);
    }
}
