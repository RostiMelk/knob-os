//! What a hand might do, and when. Times are in milliseconds. A finger glides
//! from each place to the next.

use demo::Data;
use shell::{Input, Module, Modules};

use crate::Knob;

/// A frame, about.
pub const STEP_MS: u32 = 16;

pub struct Scenario {
    pub name: &'static str,
    pub data: Data,
    pub apps: Apps,
    /// Reduced motion.
    pub calm: bool,
    pub app: Module,
    /// From this moment, the knob's clock is this much further on.
    pub leap: (u32, u32),
    pub ms: u32,
    /// Where measuring starts.
    pub from: u32,
    pub input: &'static [(u32, Input)],
    pub shots: &'static [u32],
}

pub enum Apps {
    All,
    These(&'static [Module]),
}

impl Scenario {
    pub fn apps(&self) -> Modules {
        match self.apps {
            Apps::All => Modules::LISTED,
            Apps::These(some) => Modules::from_bits(some.iter().fold(0, |bits, m| bits | 1 << *m as u32)),
        }
    }

    pub fn start(&self, k: &mut Knob) {
        k.host.start(&mut k.shell, self.data, self.apps(), self.calm, Some(self.app));
    }

    /// What the knob's clock says at `now`.
    pub fn clock(&self, now: u32) -> u32 {
        if now >= self.leap.0 { now + self.leap.1 } else { now }
    }

    /// What the hand does in the frame at `now`. `next` starts at 0 and keeps
    /// the place.
    pub fn play(&self, now: u32, next: &mut usize, mut put: impl FnMut(Input)) {
        while let Some((_, input)) = self.input.get(*next).filter(|(t, _)| *t <= now) {
            put(*input);
            *next += 1;
        }
        // On the way to where the finger goes next.
        if let (Some((t0, Down { x: x0, y: y0 } | Move { x: x0, y: y0 })), Some((t1, Move { x: x1, y: y1 }))) =
            (next.checked_sub(1).map(|i| self.input[i]), self.input.get(*next).copied())
        {
            let part = |a: i32, b: i32| a + (b - a) * (now - t0) as i32 / (t1 - t0) as i32;
            put(Move { x: part(x0, x1), y: part(y0, y1) });
        }
    }
}

use Input::{Down, Move, Turn, Up};
use Module::{Alarm, Ambiance, Assistant, Coffee, Departures, Lights, Podcasts, Radio, Settings, Slip, Sonos, Spotify, Timer};

const RIGHT: Input = Turn(1);
const LEFT: Input = Turn(-1);
const SPIN: Input = Turn(3);
const PRESS: Input = down(180, 180);
/// The name of the speakers.
const PILL: Input = down(180, 68);
const DRAG_UP: Input = Move { x: 180, y: 60 };
const DRAG_UP_START: Input = Move { x: 180, y: 178 };
const DRAG_DOWN: Input = Move { x: 180, y: 260 };
const DRAG_LEFT: Input = Move { x: 90, y: 180 };

const fn to(x: i32) -> Input {
    Move { x, y: 180 }
}

const fn down(x: i32, y: i32) -> Input {
    Down { x, y }
}

pub const BASE: Scenario = Scenario {
    name: "", data: Data::Normal, apps: Apps::All, calm: false, app: Radio, leap: (0, 0), ms: 0, from: 0, input: &[], shots: &[],
};

/// `Wall.tsx` and `Guide.tsx` on the page show some of them, by name.
#[rustfmt::skip]
pub const SCENARIOS: &[Scenario] = &[
    // Left alone from the start, until the app has shown there's more behind it.
    Scenario {
        name: "start", ms: 2600, from: 0, shots: &[1600],
        ..BASE
    },
    Scenario {
        name: "boot", data: Data::Starting, ms: 5200, from: 0, shots: &[400, 1600, 2400, 3200, 3800, 5000],
        ..BASE
    },
    Scenario {
        name: "radio-browse", ms: 1900, from: 500, shots: &[400, 592, 1800],
        input: &[(500, RIGHT), (700, RIGHT), (820, RIGHT), (900, RIGHT), (1300, LEFT), (1500, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "radio-play", ms: 3400, from: 500, shots: &[608, 1296, 2300, 3300],
        input: &[(400, RIGHT), (420, RIGHT), (500, PRESS), (560, Up), (2400, PRESS), (2460, Up)],
        ..BASE
    },
    Scenario {
        name: "radio-volume", ms: 2800, from: 1500, shots: &[1792],
        input: &[(100, PRESS), (160, Up), (1500, RIGHT), (1540, RIGHT), (1580, RIGHT), (1620, RIGHT), (1660, SPIN), (1700, SPIN), (1740, SPIN), (1780, SPIN)],
        ..BASE
    },
    Scenario {
        name: "launcher", ms: 2600, from: 600, shots: &[720, 800, 880, 1200, 1456, 2000],
        input: &[(600, PRESS), (900, DRAG_UP), (910, Up), (1400, RIGHT), (1520, RIGHT), (1600, RIGHT), (1680, RIGHT), (2100, LEFT)],
        ..BASE
    },
    // Pulled up and let go of twice: it falls back, and it goes.
    Scenario {
        name: "launcher-lift", ms: 3400, from: 700, shots: &[800, 900, 1000, 1060, 2400],
        input: &[
            (700, Down { x: 180, y: 344 }), (720, Move { x: 180, y: 335 }), (740, Move { x: 180, y: 326 }), (760, Move { x: 180, y: 317 }), (780, Move { x: 180, y: 308 }), (800, Move { x: 180, y: 299 }), (820, Move { x: 180, y: 290 }), (840, Move { x: 180, y: 281 }), (860, Move { x: 180, y: 272 }), (880, Move { x: 180, y: 263 }), (900, Move { x: 180, y: 254 }), (920, Move { x: 180, y: 245 }), (940, Move { x: 180, y: 236 }), (960, Move { x: 180, y: 227 }), (980, Move { x: 180, y: 218 }), (1000, Move { x: 180, y: 209 }), (1020, Move { x: 180, y: 200 }), (1040, Move { x: 180, y: 191 }), (1060, Move { x: 180, y: 182 }), (1140, Move { x: 180, y: 260 }), (1200, Move { x: 180, y: 310 }), (1260, Up),
            (1800, Down { x: 180, y: 344 }), (1900, Move { x: 180, y: 290 }), (2000, Move { x: 180, y: 210 }), (2060, Move { x: 180, y: 160 }), (2100, Up),
        ],
        ..BASE
    },
    // Icons that show how things are, after a look at the lamps and the stop.
    Scenario {
        name: "launcher-live", app: Lights, ms: 5200, from: 3000, shots: &[3000, 3600, 4300, 5100],
        input: &[(1000, PRESS), (1160, DRAG_UP), (1170, Up), (1500, RIGHT), (1900, PRESS), (1960, Up), (2600, PRESS), (2760, DRAG_UP), (2770, Up), (3200, LEFT), (3900, LEFT), (4600, LEFT)],
        ..BASE
    },
    Scenario {
        name: "launcher-dark", app: Lights, ms: 4200, from: 3000, shots: &[4100],
        input: &[(300, Turn(12)), (1200, down(270, 217)), (1260, Up), (3000, PRESS), (3160, DRAG_UP), (3170, Up)],
        ..BASE
    },
    Scenario {
        name: "launcher-swipe", app: Spotify, ms: 2400, from: 900, shots: &[1100, 2300],
        input: &[(100, PRESS), (260, DRAG_UP), (270, Up), (1000, PRESS), (1160, DRAG_LEFT), (1170, Up)],
        ..BASE
    },
    Scenario {
        name: "launcher-two", apps: Apps::These(&[Timer]), app: Timer, ms: 1300, from: 600, shots: &[1200],
        input: &[(100, PRESS), (260, DRAG_UP), (270, Up), (800, RIGHT), (900, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "launcher-open", app: Timer, ms: 1700, from: 600, shots: &[1040, 1088, 1136, 1600],
        input: &[(100, PRESS), (260, DRAG_UP), (270, Up), (700, RIGHT), (960, PRESS), (1020, Up)],
        ..BASE
    },
    Scenario {
        name: "launcher-three", apps: Apps::These(&[Radio, Sonos, Timer]), app: Timer, ms: 1200, from: 600, shots: &[860],
        input: &[(100, PRESS), (260, DRAG_UP), (700, RIGHT), (900, Up)],
        ..BASE
    },
    Scenario {
        name: "launcher-playing", app: Spotify, ms: 1400, from: 300, shots: &[1300],
        input: &[(400, PRESS), (560, DRAG_UP), (570, Up), (1000, LEFT)],
        ..BASE
    },
    Scenario {
        name: "rooms", ms: 3000, from: 1200, shots: &[1296, 1696, 2300, 2480, 2520, 2600, 2700],
        input: &[(100, PRESS), (160, Up), (1200, PILL), (1260, Up), (1900, RIGHT), (2000, RIGHT), (2150, PRESS), (2200, Up), (2500, PRESS), (2640, DRAG_DOWN), (2650, Up)],
        ..BASE
    },
    // A minute is up while the speakers are in front.
    Scenario {
        name: "rooms-ring", leap: (2200, 58_000), ms: 4200, from: 300, shots: &[3000, 3100, 3130, 3160, 3200, 3260, 4000],
        input: &[(100, PRESS), (240, DRAG_DOWN), (250, Up), (800, Turn(-4)), (1000, PRESS), (1060, Up), (2400, PILL), (2460, Up)],
        ..BASE
    },
    Scenario {
        name: "assistant", app: Assistant, ms: 5200, from: 300, shots: &[800, 1700, 3400, 5100],
        ..BASE
    },
    // Called by accident, and called off with the same finger.
    Scenario {
        name: "assistant-oops", app: Settings, ms: 3400, from: 1000, shots: &[992, 1952, 2208, 2400, 3300],
        input: &[(400, down(180, 276)), (460, Up), (1200, PRESS), (2000, DRAG_UP_START), (2160, DRAG_UP), (2180, Up)],
        ..BASE
    },
    Scenario {
        name: "assistant-says", apps: Apps::These(&[Assistant]), app: Assistant, ms: 5600, from: 300, shots: &[1900, 5500],
        input: &[(100, PRESS), (160, Up)],
        ..BASE
    },
    // Opened from all apps, and back to them.
    Scenario {
        name: "assistant-home", app: Assistant, ms: 3000, from: 300, shots: &[700, 1900, 2192, 2240, 2288, 2336, 2400, 2480, 2900],
        input: &[(100, PRESS), (300, DRAG_UP), (310, Up), (900, PRESS), (960, Up), (2000, PRESS), (2140, DRAG_DOWN), (2150, Up)],
        ..BASE
    },
    Scenario {
        name: "timer-pull", ms: 3400, from: 500, shots: &[720, 1296, 1900, 2800],
        input: &[(100, PRESS), (160, Up), (600, PRESS), (780, DRAG_DOWN), (790, Up), (1200, RIGHT), (1260, RIGHT), (1500, PRESS), (1560, Up), (2500, PRESS), (2680, DRAG_DOWN), (2690, Up)],
        ..BASE
    },
    Scenario {
        name: "timer", app: Timer, ms: 3000, from: 300, shots: &[250, 1500],
        input: &[(300, RIGHT), (340, RIGHT), (380, SPIN), (420, SPIN), (460, SPIN), (1200, PRESS), (1260, Up)],
        ..BASE
    },
    Scenario {
        name: "timer-paused", app: Timer, ms: 3600, from: 300, shots: &[2000, 3500],
        input: &[(300, SPIN), (600, PRESS), (660, Up), (1500, PRESS), (1560, Up), (2400, down(128, 246)), (2460, Up)],
        ..BASE
    },
    Scenario {
        name: "timer-rings", app: Timer, leap: (1000, 58_600), ms: 7400, from: 1100, shots: &[5000, 5760, 6100, 7300],
        input: &[(100, Turn(-4)), (200, PRESS), (260, Up), (5600, PRESS), (5660, Up)],
        ..BASE
    },
    // A new one, for two o'clock.
    Scenario {
        name: "alarm", app: Alarm, ms: 6600, from: 300, shots: &[250, 1300, 2200, 3300, 4700, 5700, 6500],
        input: &[(500, down(180, 218)), (560, Up), (800, SPIN), (900, SPIN), (1000, RIGHT), (1500, PRESS), (1560, Up), (1800, RIGHT), (1900, RIGHT), (2400, PRESS), (2460, Up), (2900, RIGHT), (3500, PRESS), (3560, Up), (5000, down(232, 246)), (5060, Up), (6000, PRESS), (6100, Move { x: 270, y: 180 }), (6110, Up)],
        ..BASE
    },
    // It rings, and someone wants to sleep a little longer.
    Scenario {
        name: "alarm-rings", data: Data::Crowded, app: Alarm, leap: (1000, 172_000), ms: 8600, from: 1100, shots: &[900, 5000, 5440, 5800, 7400, 8500],
        input: &[(5300, down(128, 246)), (5360, Up), (7600, PRESS), (7760, DRAG_UP), (7770, Up)],
        ..BASE
    },
    // Gone as soon as a finger has stayed on it, and back again.
    Scenario {
        name: "alarm-delete", app: Alarm, ms: 5200, from: 300, shots: &[400, 900, 1700, 2400, 3000, 4000, 5100],
        input: &[(500, down(180, 160)), (560, Up), (900, down(128, 246)), (960, Up), (1400, down(128, 246)), (2800, Up), (4400, PRESS), (4460, Up)],
        ..BASE
    },
    Scenario {
        name: "alarm-first", data: Data::Empty, app: Alarm, ms: 1500, from: 300, shots: &[250, 1400],
        input: &[(600, PRESS), (660, Up)],
        ..BASE
    },
    // A room off in the list, another one dimmed, and then a lamp in it.
    Scenario {
        name: "lights", app: Lights, ms: 7600, from: 100, shots: &[400, 900, 1300, 1900, 2700, 3500, 4300, 5000, 5900, 7500],
        input: &[(500, down(270, 160)), (560, Up), (1000, RIGHT), (1100, RIGHT), (1400, down(120, 218)), (1460, Up), (2000, SPIN), (2100, SPIN), (2200, SPIN), (2900, Turn(-14)), (3700, down(230, 256)), (3760, Up), (4400, RIGHT), (4500, down(120, 160)), (4560, Up), (5200, PRESS), (5260, Up), (6000, down(180, 256)), (6060, Up), (6600, down(180, 303)), (6660, Up)],
        ..BASE
    },
    Scenario {
        name: "lights-first", data: Data::Stranger, app: Lights, ms: 1000, from: 0, shots: &[900],
        ..BASE
    },
    Scenario {
        name: "lights-crowded", data: Data::Crowded, app: Lights, ms: 1800, from: 100, shots: &[500, 1700],
        input: &[(700, down(120, 160)), (760, Up)],
        ..BASE
    },
    // One of them for a while, then another stop.
    Scenario {
        name: "departures", app: Departures, ms: 6200, from: 100, shots: &[400, 1900, 2700, 3600, 4400, 5300, 6100],
        input: &[(700, RIGHT), (900, RIGHT), (1200, PRESS), (1260, Up), (2100, LEFT), (2300, LEFT), (2900, PRESS), (2960, Up), (3100, down(180, 46)), (3160, Up), (3800, down(180, 160)), (3860, Up), (4600, RIGHT), (4700, RIGHT), (4800, RIGHT), (4900, SPIN), (5500, PRESS), (5560, Up)],
        ..BASE
    },
    // It gets to the stop while they look, and leaves.
    Scenario {
        name: "departures-leaves", app: Departures, leap: (1000, 45_000), ms: 11_000, from: 3000, shots: &[3100, 6000, 7000, 8000, 10_900],
        input: &[(500, down(180, 102)), (560, Up)],
        ..BASE
    },
    Scenario {
        name: "departures-first", data: Data::Stranger, app: Departures, ms: 1000, from: 0, shots: &[900],
        ..BASE
    },
    Scenario {
        name: "departures-crowded", data: Data::Crowded, app: Departures, ms: 1800, from: 100, shots: &[500, 1700],
        input: &[(700, down(180, 46)), (760, Up)],
        ..BASE
    },
    Scenario {
        name: "coffee", app: Coffee, apps: Apps::These(&[Radio, Coffee]), ms: 10_400, from: 100, shots: &[400, 960, 1700, 2400, 3000, 3700, 4200, 5100, 6400, 7000, 8600, 9300, 10_300],
        input: &[(700, RIGHT), (900, RIGHT), (2000, PRESS), (2060, Up), (2500, RIGHT), (2600, RIGHT), (2700, RIGHT), (3200, PRESS), (3260, Up), (5300, down(180, 289)), (5360, Up), (5600, PRESS), (5660, Up), (6000, LEFT), (6150, LEFT), (9600, down(330, 240)), (9660, Up)],
        ..BASE
    },
    Scenario {
        name: "coffee-heroes", app: Coffee, apps: Apps::These(&[Radio, Coffee]), ms: 7000, from: 100, shots: &[700, 1600, 2160, 2900, 3500, 4300, 5500, 5960, 6200],
        input: &[(300, PRESS), (360, Up), (1900, RIGHT), (2100, RIGHT), (3000, SPIN), (3100, SPIN), (3900, LEFT), (4000, LEFT), (4700, PRESS), (4760, Up), (5700, down(180, 352)), (6100, Move { x: 184, y: 190 }), (6110, Up)],
        ..BASE
    },
    Scenario {
        name: "coffee-first", data: Data::Stranger, app: Coffee, apps: Apps::These(&[Radio, Coffee]), ms: 1000, from: 0, shots: &[900],
        ..BASE
    },
    Scenario {
        name: "coffee-missing", data: Data::Empty, app: Coffee, apps: Apps::These(&[Radio, Coffee]), ms: 1000, from: 0, shots: &[900],
        ..BASE
    },
    Scenario {
        name: "coffee-crowded", data: Data::Crowded, app: Coffee, apps: Apps::These(&[Radio, Coffee, Timer]), ms: 6600, from: 100, shots: &[500, 1400, 2400, 3600, 4300, 6500],
        input: &[(700, SPIN), (1000, SPIN), (1600, PRESS), (1660, Up), (1900, SPIN), (2000, SPIN), (2500, PRESS), (2560, Up), (4500, down(20, 180)), (4560, Up), (5500, SPIN), (5600, LEFT)],
        ..BASE
    },
    Scenario {
        name: "spotify", app: Spotify, ms: 3200, from: 500, shots: &[400, 1056, 2300, 3100],
        input: &[(1000, PRESS), (1130, DRAG_LEFT), (1140, Up), (2700, PRESS), (2760, Up)],
        ..BASE
    },
    // Nothing has its cover yet, and nothing ever gets one.
    Scenario {
        name: "blank", data: Data::Slow, app: Spotify, leap: (7000, 12_000), ms: 9000, from: 300, shots: &[1100, 1900, 3500, 4500, 6000, 6900, 8900],
        input: &[(2500, down(140, 314)), (2560, Up), (4800, down(180, 340)), (4900, Move { x: 180, y: 60 }), (4910, Up)],
        ..BASE
    },
    Scenario {
        name: "spotify-lists", app: Spotify, ms: 6500, from: 300, shots: &[900, 1600, 2300, 2700, 3400, 5000, 5600, 6400],
        input: &[(300, PRESS), (360, Up), (1000, RIGHT), (1150, RIGHT), (1300, RIGHT), (1900, PRESS), (1960, Up), (3600, down(180, 305)), (3660, Up), (4200, RIGHT), (4300, RIGHT), (5100, Turn(-2)), (5200, Turn(-1)), (5800, PRESS), (5860, Up)],
        ..BASE
    },
    // The next one, then one further down the list, and with a timer running.
    Scenario {
        name: "spotify-songs", app: Spotify, ms: 6600, from: 300, shots: &[250, 700, 1200, 2000, 2700, 3500, 4300, 6500],
        input: &[(500, down(288, 162)), (560, Up), (1400, down(136, 314)), (1460, Up), (2200, RIGHT), (2300, RIGHT), (2400, RIGHT), (2900, down(180, 180)), (2960, Up), (3800, PRESS), (3940, DRAG_DOWN), (3950, Up), (4400, SPIN), (4700, PRESS), (4760, Up), (5300, PRESS), (5440, DRAG_UP), (5450, Up)],
        ..BASE
    },
    Scenario {
        name: "spotify-person", app: Spotify, ms: 2400, from: 300, shots: &[1500, 2300],
        input: &[(300, PRESS), (360, Up), (1000, LEFT), (1700, RIGHT)],
        ..BASE
    },
    // One song of 1,472 to another, all of them with long names.
    Scenario {
        name: "crowded-songs", data: Data::Crowded, app: Spotify, ms: 2600, from: 500, shots: &[400, 1300, 2500],
        input: &[(600, down(136, 314)), (660, Up), (1500, SPIN), (1560, SPIN), (1620, SPIN), (1680, SPIN)],
        ..BASE
    },
    // An older episode, on for a while, and then the shows over it.
    Scenario {
        name: "podcasts", app: Podcasts, ms: 6800, from: 300, shots: &[400, 1300, 2300, 2900, 4200, 5300, 6700],
        input: &[(700, RIGHT), (900, RIGHT), (1500, down(180, 314)), (1560, Up), (2400, RIGHT), (2500, RIGHT), (3200, PRESS), (3260, Up), (4600, down(292, 162)), (4660, Up), (4900, down(292, 162)), (4960, Up), (5700, down(180, 314)), (5760, Up)],
        ..BASE
    },
    // Turned, for longer, and on.
    Scenario {
        name: "ambiance", app: Ambiance, ms: 4200, from: 300, shots: &[250, 1200, 1800, 4100],
        input: &[(500, RIGHT), (1300, down(180, 314)), (1360, Up), (2000, PRESS), (2060, Up), (3600, RIGHT), (3700, RIGHT)],
        ..BASE
    },
    // A round, until they stop turning.
    Scenario {
        name: "slip", app: Slip, ms: 11_600, from: 300, shots: &[250, 2592, 4000, 6000, 8000, 11_500],
        input: &[(304, PRESS), (368, Up), (2624, RIGHT), (3568, LEFT), (4528, RIGHT), (8544, LEFT)],
        ..BASE
    },
    Scenario {
        name: "podcasts-crowded", data: Data::Crowded, app: Podcasts, ms: 1800, from: 300, shots: &[400, 1700],
        input: &[(600, down(180, 314)), (660, Up)],
        ..BASE
    },
    Scenario {
        name: "podcasts-code", data: Data::Stranger, app: Podcasts, ms: 1000, from: 0, shots: &[900],
        ..BASE
    },
    Scenario {
        name: "spotify-code", data: Data::Stranger, app: Spotify, ms: 1600, from: 300, shots: &[1500],
        input: &[(300, PRESS), (460, DRAG_UP), (900, DRAG_DOWN), (910, Up)],
        ..BASE
    },
    Scenario {
        name: "settings", app: Settings, ms: 3200, from: 300, shots: &[250, 1200, 3100],
        input: &[(280, RIGHT), (300, RIGHT), (700, down(180, 276)), (760, Up), (1400, down(232, 246)), (1460, Up)],
        ..BASE
    },
    Scenario {
        name: "update", app: Settings, ms: 3400, from: 300, shots: &[600, 1400, 3300],
        input: &[(180, RIGHT), (200, RIGHT), (220, RIGHT), (240, RIGHT), (260, RIGHT), (280, RIGHT), (300, RIGHT), (700, down(180, 218)), (760, Up), (1500, down(232, 246)), (1560, Up)],
        ..BASE
    },
    Scenario {
        name: "update-notes", app: Settings, ms: 3400, from: 300, shots: &[1300, 2100, 3300],
        input: &[(180, RIGHT), (200, RIGHT), (220, RIGHT), (240, RIGHT), (260, RIGHT), (280, RIGHT), (300, RIGHT), (700, down(180, 218)), (760, Up), (1500, down(180, 186)), (1560, Up), (2200, SPIN), (2400, SPIN), (2600, SPIN)],
        ..BASE
    },
    Scenario {
        name: "update-short", data: Data::Crowded, app: Settings, ms: 1600, from: 300, shots: &[1500],
        input: &[(180, RIGHT), (200, RIGHT), (220, RIGHT), (240, RIGHT), (260, RIGHT), (280, RIGHT), (300, RIGHT), (700, down(180, 218)), (760, Up)],
        ..BASE
    },
    Scenario {
        name: "update-lost", data: Data::Slow, app: Settings, ms: 4400, from: 300, shots: &[1400, 4300],
        input: &[(180, RIGHT), (200, RIGHT), (220, RIGHT), (240, RIGHT), (260, RIGHT), (280, RIGHT), (300, RIGHT), (700, down(180, 218)), (760, Up), (1500, down(232, 246)), (1560, Up)],
        ..BASE
    },
    // It did that by itself, and says so to whoever wakes it.
    Scenario {
        name: "updated", data: Data::Updated, leap: (100, 60_000), ms: 3600, from: 1500, shots: &[1400, 1800, 2400, 3500],
        input: &[(1500, PRESS), (1560, Up), (2500, down(180, 217)), (2560, Up)],
        ..BASE
    },
    Scenario {
        name: "settings-switches", app: Settings, ms: 3000, from: 300, shots: &[600, 860, 1700, 2000, 2900],
        input: &[(200, Turn(8)), (700, down(180, 218)), (760, Up), (1400, Turn(8)), (2200, down(180, 276)), (2260, Up)],
        ..BASE
    },
    Scenario {
        name: "settings-light", app: Settings, ms: 3600, from: 300, shots: &[1200, 3500],
        input: &[(400, down(180, 276)), (460, Up), (900, LEFT), (960, LEFT), (1020, LEFT), (1500, PRESS), (1560, Up), (2000, SPIN)],
        ..BASE
    },
    Scenario {
        name: "radio-swipe", ms: 2600, from: 1200, shots: &[1296, 2500],
        input: &[(100, PRESS), (160, Up), (1200, PRESS), (1340, DRAG_LEFT), (1350, Up)],
        ..BASE
    },
    Scenario {
        name: "crowded", data: Data::Crowded, app: Spotify, ms: 3000, from: 500, shots: &[400, 1500, 2700],
        input: &[(600, PILL), (660, Up), (1600, SPIN), (1700, RIGHT), (1800, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "settings-town", app: Settings, ms: 1600, from: 300, shots: &[600, 1500],
        input: &[(180, RIGHT), (300, RIGHT), (320, RIGHT), (340, RIGHT), (360, RIGHT), (700, down(180, 218)), (760, Up)],
        ..BASE
    },
    Scenario {
        name: "settings-speaker", app: Settings, ms: 3000, from: 300, shots: &[600, 1500, 2900],
        input: &[(180, RIGHT), (200, RIGHT), (220, RIGHT), (240, RIGHT), (260, RIGHT), (280, RIGHT), (300, RIGHT), (320, RIGHT), (340, RIGHT), (700, down(180, 218)), (760, Up), (1700, RIGHT), (2100, down(180, 160)), (2160, Up)],
        ..BASE
    },
    Scenario {
        name: "settings-rest", app: Settings, ms: 2600, from: 300, shots: &[1000, 1300, 2500],
        input: &[(180, RIGHT), (280, RIGHT), (300, RIGHT), (320, RIGHT), (340, RIGHT), (360, RIGHT), (700, down(180, 218)), (760, Up), (1100, LEFT), (1700, SPIN), (2100, PRESS), (2160, Up)],
        ..BASE
    },
    Scenario {
        name: "crowded-settings", data: Data::Crowded, app: Settings, ms: 1000, from: 300, shots: &[250, 900],
        input: &[(400, down(180, 160)), (460, Up)],
        ..BASE
    },
    Scenario {
        name: "crowded-networks", data: Data::Crowded, app: Settings, ms: 3600, from: 300, shots: &[3500],
        input: &[(400, down(180, 160)), (460, Up), (2800, SPIN)],
        ..BASE
    },
    Scenario {
        name: "empty-settings", data: Data::Empty, app: Settings, ms: 1000, from: 300, shots: &[250, 900],
        input: &[(400, down(180, 160)), (460, Up)],
        ..BASE
    },
    Scenario {
        name: "radio-alone", data: Data::Empty, apps: Apps::These(&[Radio]), ms: 1800, from: 300, shots: &[400, 1700],
        input: &[(500, PRESS), (560, Up), (800, PRESS), (960, DRAG_UP), (970, Up), (1300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "calm", calm: true, ms: 2400, from: 300, shots: &[400, 1000, 2300],
        input: &[(300, RIGHT), (500, PRESS), (660, DRAG_UP), (1100, RIGHT), (1200, Up), (1400, PRESS), (1460, Up)],
        ..BASE
    },
    Scenario {
        name: "setup", data: Data::New, ms: 16_400, from: 300, shots: &[1000, 2300, 2800, 3200, 3400, 3450, 3500, 5200, 5400, 6200, 8400, 12_400, 14_800, 16_300],
        input: &[(2500, RIGHT), (2700, PRESS), (2760, Up), (5300, down(231, 296)), (5360, Up)],
        ..BASE
    },
    // Straight to where it's played: a room, then each gesture.
    Scenario {
        name: "setup-try", data: Data::New, leap: (2700, 11_500), ms: 11_200, from: 2700, shots: &[4900, 6000, 7400, 8800, 10_600, 11_100],
        input: &[(2500, PRESS), (2560, Up), (4900, RIGHT), (5100, PRESS), (5160, Up), (6500, RIGHT), (7700, PRESS), (7860, DRAG_UP), (7870, Up), (9100, PRESS), (9260, DRAG_DOWN), (9270, Up), (10_400, PRESS), (11_000, Up)],
        ..BASE
    },
    // Left alone until the clock comes up, then the weather and back.
    Scenario {
        name: "idle", leap: (1000, 60_000), ms: 7600, from: 1000, shots: &[1100, 1200, 1300, 1400, 1500, 1700, 2500, 3620, 3780, 3860, 3940, 4060, 4900, 7500],
        input: &[(3500, PRESS), (3600, DRAG_LEFT), (3610, Up), (5400, PRESS), (5500, Move { x: 270, y: 180 }), (5510, Up), (6600, PRESS), (6660, Up)],
        ..BASE
    },
    // Bumped, then a sheet and the launcher over it, and music from elsewhere.
    Scenario {
        name: "idle-touch", app: Spotify, leap: (1000, 60_000), ms: 7000, from: 2200, shots: &[2500, 3200, 4800, 5000, 6900],
        input: &[(100, PRESS), (160, Up), (2400, RIGHT), (3000, PRESS), (3180, DRAG_DOWN), (3190, Up), (3800, PRESS), (3960, DRAG_UP), (3970, Up), (4700, PRESS), (4860, DRAG_UP), (4870, Up), (6200, PRESS), (6260, Up)],
        ..BASE
    },
    Scenario {
        name: "idle-timer", leap: (2000, 60_000), ms: 5600, from: 1900, shots: &[3000, 5500],
        input: &[(100, PRESS), (240, DRAG_DOWN), (250, Up), (900, PRESS), (960, Up), (4600, PRESS), (4660, Up)],
        ..BASE
    },
    Scenario {
        name: "idle-night", data: Data::Crowded, leap: (1000, 60_000), ms: 4400, from: 1000, shots: &[2400, 4300],
        input: &[(3000, PRESS), (3100, DRAG_LEFT), (3110, Up)],
        ..BASE
    },
    // The weather, an hour at a time into the rain and on to the next morning.
    Scenario {
        name: "weather", leap: (1000, 60_000), ms: 8200, from: 1300, shots: &[2300, 2700, 3200, 4700, 5600, 6400, 8100],
        input: &[(1100, PRESS), (1200, DRAG_LEFT), (1210, Up), (3400, RIGHT), (3600, RIGHT), (3800, RIGHT), (4000, RIGHT), (4200, RIGHT), (5000, RIGHT), (5050, RIGHT), (5100, RIGHT), (5150, RIGHT), (5200, RIGHT), (5900, SPIN), (7000, SPIN)],
        ..BASE
    },
    Scenario {
        name: "weather-snow", data: Data::Crowded, leap: (1000, 60_000), ms: 7000, from: 1300, shots: &[2300, 2700, 3300, 4800, 6900],
        input: &[(1100, PRESS), (1200, DRAG_LEFT), (1210, Up), (3500, RIGHT), (3700, RIGHT), (3900, RIGHT), (4100, RIGHT), (4300, RIGHT), (5200, SPIN), (5600, SPIN)],
        ..BASE
    },
    // Up to all apps and on to the clock, also over music, and back.
    Scenario {
        name: "launcher-clock", ms: 5200, from: 700, shots: &[900, 1000, 1100, 1250, 1500, 3000, 5100],
        input: &[(100, PRESS), (240, DRAG_UP), (250, Up), (800, PRESS), (1000, DRAG_UP), (1010, Up), (3500, PRESS), (3640, DRAG_UP), (3650, Up)],
        ..BASE
    },
    // Holds an app while turning, to the end, and puts it down.
    Scenario {
        name: "launcher-move", ms: 4200, from: 700, shots: &[1000, 1300, 1400, 1450, 1500, 1800, 2700, 4100],
        input: &[(100, PRESS), (240, DRAG_UP), (250, Up), (700, PRESS), (1350, RIGHT), (1900, RIGHT), (2000, RIGHT), (2100, SPIN), (3000, LEFT), (3400, Up)],
        ..BASE
    },
    // Drags one over the next, waits at the edge for the row, and lets go.
    Scenario {
        name: "launcher-carry", ms: 4200, from: 700, shots: &[1350, 1450, 1500, 1600, 2000, 2150, 3000, 3080, 3150, 4100],
        input: &[
            (100, PRESS), (240, DRAG_UP), (250, Up), (700, PRESS), (1270, to(180)), (1300, to(200)), (1330, to(215)), (1360, to(230)),
            (1390, to(240)), (1420, to(250)), (1450, to(262)), (1480, to(275)), (1700, to(285)), (1730, to(300)), (3000, Up),
        ],
        ..BASE
    },
    // Woken with a tap, it's all apps again.
    Scenario {
        name: "clock-home", ms: 2800, from: 700, shots: &[1550, 1600, 1650, 1700, 1800, 2700],
        input: &[(100, PRESS), (240, DRAG_UP), (250, Up), (600, PRESS), (800, DRAG_UP), (810, Up), (1440, PRESS), (1500, Up)],
        ..BASE
    },
    // Chooses each clock in Settings, then leaves it alone until that comes up.
    Scenario {
        name: "clocks", app: Settings, ms: 4600, from: 300, shots: &[700, 1250, 1500, 1950, 2300, 2900, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (1200, RIGHT), (1800, RIGHT), (2600, RIGHT), (3300, PRESS), (3440, DRAG_LEFT), (3450, Up), (4200, PRESS), (4260, Up)],
        ..BASE
    },
    Scenario {
        name: "idle-track", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3700, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, RIGHT), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-sunburst", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3700, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, RIGHT), (520, RIGHT), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-contour", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3400, 3700, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(3)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-spotlight", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3700, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(4)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-bloom", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3700, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(5)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-sand", app: Settings, leap: (1500, 60_000), ms: 10_500, from: 1500, shots: &[1900, 2500, 3900, 5000, 6800, 8200],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(6)), (1100, PRESS), (1160, Up), (3300, RIGHT), (6900, LEFT)],
        ..BASE
    },
    Scenario {
        name: "idle-bubble", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3500, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(7)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-prism", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3500, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(8)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-glance", app: Settings, leap: (1500, 60_000), ms: 4600, from: 1500, shots: &[1900, 2100, 3000, 3500, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(9)), (1100, PRESS), (1160, Up), (3300, RIGHT)],
        ..BASE
    },
    Scenario {
        name: "idle-glance-night", data: Data::Crowded, app: Settings, leap: (1500, 60_000), ms: 3000, from: 1500, shots: &[2900],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, Turn(9)), (1100, PRESS), (1160, Up)],
        ..BASE
    },
    Scenario {
        name: "idle-photo", app: Settings, leap: (1500, 60_000), ms: 4600, from: 400, shots: &[1000, 1900, 2100, 3000, 4500],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, LEFT), (1100, PRESS), (1160, Up)],
        ..BASE
    },
    Scenario {
        name: "idle-photo-night", data: Data::Crowded, app: Settings, leap: (1500, 60_000), ms: 3000, from: 400, shots: &[1000, 2900],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, LEFT), (1100, PRESS), (1160, Up)],
        ..BASE
    },
    // Without one yet, there's a code to scan.
    Scenario {
        name: "photo", data: Data::Stranger, app: Settings, ms: 2600, from: 400, shots: &[1000, 1300, 2000],
        input: &[(60, Turn(4)), (300, down(180, 218)), (360, Up), (500, LEFT), (1100, PRESS), (1160, Up)],
        ..BASE
    },
    Scenario {
        name: "wifi", app: Settings, ms: 7600, from: 300, shots: &[250, 1000, 2700, 3300, 4200, 6000, 7500],
        input: &[(400, down(180, 160)), (460, Up), (3000, RIGHT), (3100, RIGHT), (3500, PRESS), (3560, Up)],
        ..BASE
    },
];
