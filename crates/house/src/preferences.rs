//! Keeps how they like the knob.

use alloc::string::ToString;

use embassy_time::{Duration, with_timeout};
use shell::services::Preferences;

use crate::Memory;
use crate::link::{News, preferred, tell};

/// Saving holds up everything for a moment, so it waits for the hand to rest.
const REST: Duration = Duration::from_secs(2);

pub fn read(memory: &impl Memory) -> Preferences {
    let usual = Preferences::DEFAULT;
    Preferences {
        light: memory.get("light").and_then(|v| v.parse().ok()).filter(|v| (1..=100).contains(v)).unwrap_or(usual.light),
        calm: memory.get("calm").map_or(usual.calm, |v| v == "1"),
    }
}

pub fn save(memory: &impl Memory, preferences: Preferences) {
    memory.set("light", &preferences.light.to_string());
    memory.set("calm", if preferences.calm { "1" } else { "0" });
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
