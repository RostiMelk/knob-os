//! What a hand might do, and when. Times are in milliseconds. A finger glides
//! from each place to the next.

use crate::{Host, Knob, Modules};

pub type Hand = (u32, i32, i32);

pub struct Scenario {
    pub name: &'static str,
    pub modules: u32,
    /// `demo::Data`.
    pub data: u32,
    /// Reduced motion.
    pub calm: bool,
    /// From this moment, the knob's clock is this much further on.
    pub leap: (u32, u32),
    /// Index in `shell::Module::ALL`.
    pub app: usize,
    pub ms: u32,
    /// Where measuring starts.
    pub from: u32,
    pub input: &'static [(u32, Hand)],
    pub shots: &'static [u32],
}

impl Scenario {
    /// What the knob's clock says at `now`.
    pub fn clock(&self, now: u32) -> u32 {
        if now >= self.leap.0 { now + self.leap.1 } else { now }
    }

    pub fn start<H: Host>(&self, k: &mut Knob<H>) {
        k.home.pretend().use_data(self.data);
        k.shell.services.preferences.calm = self.calm;
        k.shell.set_modules(Modules::from_bits(self.modules));
        k.open(self.app);
    }

    /// What the hand does in the frame at `now`. `next` starts at 0 and keeps
    /// the place.
    pub fn play(&self, now: u32, next: &mut usize, mut put: impl FnMut(Hand)) {
        while let Some((_, hand)) = self.input.get(*next).filter(|(t, _)| *t <= now) {
            put(*hand);
            *next += 1;
        }
        // On the way to where the finger goes next.
        if let (Some((t0, (1 | 2, x0, y0))), Some((t1, (2, x1, y1)))) =
            (next.checked_sub(1).map(|i| self.input[i]), self.input.get(*next).copied())
        {
            let part = |a: i32, b: i32| a + (b - a) * (now - t0) as i32 / (t1 - t0) as i32;
            put((2, part(x0, x1), part(y0, y1)));
        }
    }
}

const RIGHT: Hand = (0, 1, 0);
const LEFT: Hand = (0, -1, 0);
const SPIN: Hand = (0, 3, 0);
const PRESS: Hand = (1, 180, 180);
/// The name of the speakers.
const PILL: Hand = (1, 180, 68);
const UP: Hand = (3, 0, 0);
const DRAG_UP: Hand = (2, 180, 60);
const DRAG_DOWN: Hand = (2, 180, 260);
const DRAG_LEFT: Hand = (2, 90, 180);

const RADIO: usize = 0;
// 1 is Sonos, which has no screen.
const SPOTIFY: usize = 2;
const TIMER: usize = 3;
const ASSISTANT: usize = 4;
const SETTINGS: usize = 5;
const ALL: u32 = 0x3f;

#[rustfmt::skip]
pub const SCENARIOS: &[Scenario] = &[
    // Left alone from the start, until the app has shown there's more behind it.
    Scenario {
        name: "start", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 2600, from: 0, shots: &[1600],
        input: &[],
    },
    Scenario {
        name: "radio-browse", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 1900, from: 500, shots: &[400, 592, 1800],
        input: &[(500, RIGHT), (700, RIGHT), (820, RIGHT), (900, RIGHT), (1300, LEFT), (1500, RIGHT)],
    },
    Scenario {
        name: "radio-play", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 3400, from: 500, shots: &[608, 1296, 2300, 3300],
        input: &[(400, RIGHT), (420, RIGHT), (500, PRESS), (560, UP), (2400, PRESS), (2460, UP)],
    },
    Scenario {
        name: "radio-volume", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 2800, from: 1500, shots: &[1792],
        input: &[(100, PRESS), (160, UP), (1500, RIGHT), (1540, RIGHT), (1580, RIGHT), (1620, RIGHT), (1660, SPIN), (1700, SPIN), (1740, SPIN), (1780, SPIN)],
    },
    Scenario {
        name: "launcher", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 2600, from: 600, shots: &[720, 800, 880, 1200, 1456, 2000],
        input: &[(600, PRESS), (900, DRAG_UP), (910, UP), (1400, RIGHT), (1520, RIGHT), (1600, RIGHT), (1680, RIGHT), (2100, LEFT)],
    },
    Scenario {
        name: "launcher-swipe", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 2400, from: 900, shots: &[1100, 2300],
        input: &[(100, PRESS), (260, DRAG_UP), (270, UP), (1000, PRESS), (1160, DRAG_LEFT), (1170, UP)],
    },
    Scenario {
        name: "launcher-two", modules: 0b101000, data: 0, calm: false, leap: (0, 0), app: TIMER, ms: 1300, from: 600, shots: &[1200],
        input: &[(100, PRESS), (260, DRAG_UP), (270, UP), (800, RIGHT), (900, RIGHT)],
    },
    Scenario {
        name: "launcher-open", modules: ALL, data: 0, calm: false, leap: (0, 0), app: TIMER, ms: 1700, from: 600, shots: &[1040, 1088, 1136, 1600],
        input: &[(100, PRESS), (260, DRAG_UP), (270, UP), (700, RIGHT), (960, PRESS), (1020, UP)],
    },
    Scenario {
        name: "launcher-three", modules: 0b101011, data: 0, calm: false, leap: (0, 0), app: TIMER, ms: 1200, from: 600, shots: &[860],
        input: &[(100, PRESS), (260, DRAG_UP), (700, RIGHT), (900, UP)],
    },
    Scenario {
        name: "launcher-playing", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 1400, from: 300, shots: &[1300],
        input: &[(400, PRESS), (560, DRAG_UP), (570, UP), (1000, LEFT)],
    },
    Scenario {
        name: "rooms", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 3000, from: 1200, shots: &[1296, 1696, 2300, 2480, 2520, 2600, 2700],
        input: &[(100, PRESS), (160, UP), (1200, PILL), (1260, UP), (1900, RIGHT), (2000, RIGHT), (2150, PRESS), (2200, UP), (2500, PRESS), (2640, DRAG_DOWN), (2650, UP)],
    },
    // A minute is up while the speakers are in front.
    Scenario {
        name: "rooms-ring", modules: ALL, data: 0, calm: false, leap: (2200, 58_000), app: RADIO, ms: 4200, from: 300, shots: &[3000, 3100, 3130, 3160, 3200, 3260, 4000],
        input: &[(100, PRESS), (240, DRAG_DOWN), (250, UP), (800, (0, -4, 0)), (1000, PRESS), (1060, UP), (2400, PILL), (2460, UP)],
    },
    Scenario {
        name: "assistant", modules: ALL, data: 0, calm: false, leap: (0, 0), app: ASSISTANT, ms: 5200, from: 300, shots: &[800, 1700, 3400, 5100],
        input: &[],
    },
    Scenario {
        name: "timer-pull", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 3400, from: 500, shots: &[720, 1296, 1900, 2800],
        input: &[(100, PRESS), (160, UP), (600, PRESS), (780, DRAG_DOWN), (790, UP), (1200, RIGHT), (1260, RIGHT), (1500, PRESS), (1560, UP), (2500, PRESS), (2680, DRAG_DOWN), (2690, UP)],
    },
    Scenario {
        name: "timer", modules: ALL, data: 0, calm: false, leap: (0, 0), app: TIMER, ms: 3000, from: 300, shots: &[250, 1500],
        input: &[(300, RIGHT), (340, RIGHT), (380, SPIN), (420, SPIN), (460, SPIN), (1200, PRESS), (1260, UP)],
    },
    Scenario {
        name: "timer-paused", modules: ALL, data: 0, calm: false, leap: (0, 0), app: TIMER, ms: 3600, from: 300, shots: &[2000, 3500],
        input: &[(300, SPIN), (600, PRESS), (660, UP), (1500, PRESS), (1560, UP), (2400, (1, 128, 246)), (2460, UP)],
    },
    Scenario {
        name: "timer-rings", modules: ALL, data: 0, calm: false, leap: (1000, 58_600), app: TIMER, ms: 6200, from: 1100, shots: &[5000, 6100],
        input: &[(100, (0, -4, 0)), (200, PRESS), (260, UP), (5600, PRESS), (5660, UP)],
    },
    Scenario {
        name: "spotify", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 3200, from: 500, shots: &[400, 1056, 2300, 3100],
        input: &[(1000, PRESS), (1130, DRAG_LEFT), (1140, UP), (2700, PRESS), (2760, UP)],
    },
    Scenario {
        name: "spotify-lists", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 6500, from: 300, shots: &[900, 1600, 2300, 2700, 3400, 5000, 5600, 6400],
        input: &[(300, PRESS), (360, UP), (1000, RIGHT), (1150, RIGHT), (1300, RIGHT), (1900, PRESS), (1960, UP), (3600, (1, 180, 305)), (3660, UP), (4200, RIGHT), (4300, RIGHT), (5100, (0, -2, 0)), (5200, (0, -1, 0)), (5800, PRESS), (5860, UP)],
    },
    // The next one, then one further down the list, and with a timer running.
    Scenario {
        name: "spotify-songs", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 6600, from: 300, shots: &[250, 700, 1200, 2000, 2700, 3500, 4300, 6500],
        input: &[(500, (1, 288, 162)), (560, UP), (1400, (1, 136, 314)), (1460, UP), (2200, RIGHT), (2300, RIGHT), (2400, RIGHT), (2900, (1, 180, 180)), (2960, UP), (3800, PRESS), (3940, DRAG_DOWN), (3950, UP), (4400, SPIN), (4700, PRESS), (4760, UP), (5300, PRESS), (5440, DRAG_UP), (5450, UP)],
    },
    Scenario {
        name: "spotify-person", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SPOTIFY, ms: 2400, from: 300, shots: &[1500, 2300],
        input: &[(300, PRESS), (360, UP), (1000, LEFT), (1700, RIGHT)],
    },
    // One song of 1,472 to another, all of them with long names.
    Scenario {
        name: "crowded-songs", modules: ALL, data: 1, calm: false, leap: (0, 0), app: SPOTIFY, ms: 2600, from: 500, shots: &[400, 1300, 2500],
        input: &[(600, (1, 136, 314)), (660, UP), (1500, SPIN), (1560, SPIN), (1620, SPIN), (1680, SPIN)],
    },
    Scenario {
        name: "spotify-code", modules: ALL, data: 4, calm: false, leap: (0, 0), app: SPOTIFY, ms: 1600, from: 300, shots: &[1500],
        input: &[(300, PRESS), (460, DRAG_UP), (900, DRAG_DOWN), (910, UP)],
    },
    Scenario {
        name: "settings", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SETTINGS, ms: 3200, from: 300, shots: &[250, 1200, 3100],
        input: &[(300, RIGHT), (700, (1, 180, 276)), (760, UP), (1400, (1, 232, 246)), (1460, UP)],
    },
    Scenario {
        name: "settings-light", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SETTINGS, ms: 3600, from: 300, shots: &[1200, 3500],
        input: &[(400, (1, 180, 218)), (460, UP), (900, LEFT), (960, LEFT), (1020, LEFT), (1500, PRESS), (1560, UP), (2000, SPIN)],
    },
    Scenario {
        name: "radio-swipe", modules: ALL, data: 0, calm: false, leap: (0, 0), app: RADIO, ms: 2600, from: 1200, shots: &[1296, 2500],
        input: &[(100, PRESS), (160, UP), (1200, PRESS), (1340, DRAG_LEFT), (1350, UP)],
    },
    Scenario {
        name: "crowded", modules: ALL, data: 1, calm: false, leap: (0, 0), app: SPOTIFY, ms: 3000, from: 500, shots: &[400, 1500, 2700],
        input: &[(600, PILL), (660, UP), (1600, SPIN), (1700, RIGHT), (1800, RIGHT)],
    },
    Scenario {
        name: "crowded-settings", modules: ALL, data: 1, calm: false, leap: (0, 0), app: SETTINGS, ms: 1000, from: 300, shots: &[250, 900],
        input: &[(400, (1, 180, 102)), (460, UP)],
    },
    Scenario {
        name: "crowded-networks", modules: ALL, data: 1, calm: false, leap: (0, 0), app: SETTINGS, ms: 3600, from: 300, shots: &[3500],
        input: &[(400, (1, 180, 102)), (460, UP), (2800, SPIN)],
    },
    Scenario {
        name: "empty-settings", modules: ALL, data: 2, calm: false, leap: (0, 0), app: SETTINGS, ms: 1000, from: 300, shots: &[250, 900],
        input: &[(400, (1, 180, 102)), (460, UP)],
    },
    Scenario {
        name: "radio-alone", modules: 0b100001, data: 2, calm: false, leap: (0, 0), app: RADIO, ms: 1800, from: 300, shots: &[400, 1700],
        input: &[(500, PRESS), (560, UP), (800, PRESS), (960, DRAG_UP), (970, UP), (1300, RIGHT)],
    },
    Scenario {
        name: "calm", modules: ALL, data: 0, calm: true, leap: (0, 0), app: RADIO, ms: 2400, from: 300, shots: &[400, 1000, 2300],
        input: &[(300, RIGHT), (500, PRESS), (660, DRAG_UP), (1100, RIGHT), (1200, UP), (1400, PRESS), (1460, UP)],
    },
    Scenario {
        name: "setup", modules: ALL, data: 3, calm: false, leap: (0, 0), app: RADIO, ms: 16_400, from: 300, shots: &[1000, 2300, 2800, 3200, 3400, 3450, 3500, 5200, 5400, 6200, 8400, 12_400, 14_800, 16_300],
        input: &[(2500, RIGHT), (2700, PRESS), (2760, UP), (5300, (1, 231, 296)), (5360, UP)],
    },
    // Straight to where it's played: a room, then each gesture.
    Scenario {
        name: "setup-try", modules: ALL, data: 3, calm: false, leap: (2700, 11_500), app: RADIO, ms: 11_200, from: 2700, shots: &[4900, 6000, 7400, 8800, 10_600, 11_100],
        input: &[(2500, PRESS), (2560, UP), (4900, RIGHT), (5100, PRESS), (5160, UP), (6500, RIGHT), (7700, PRESS), (7860, DRAG_UP), (7870, UP), (9100, PRESS), (9260, DRAG_DOWN), (9270, UP), (10_400, PRESS), (11_000, UP)],
    },
    // Left alone until the clock comes up, then the weather and back.
    Scenario {
        name: "idle", modules: ALL, data: 0, calm: false, leap: (1000, 20_000), app: RADIO, ms: 7600, from: 1000, shots: &[1100, 1200, 1300, 1400, 1500, 1700, 2500, 3620, 3780, 3860, 3940, 4060, 4900, 7500],
        input: &[(3500, PRESS), (3600, DRAG_LEFT), (3610, UP), (5400, PRESS), (5500, (2, 270, 180)), (5510, UP), (6600, PRESS), (6660, UP)],
    },
    // Bumped, then a sheet and the launcher over it, and music from elsewhere.
    Scenario {
        name: "idle-touch", modules: ALL, data: 0, calm: false, leap: (1000, 60_000), app: SPOTIFY, ms: 7000, from: 2200, shots: &[2500, 3200, 4800, 5000, 6900],
        input: &[(100, PRESS), (160, UP), (2400, RIGHT), (3000, PRESS), (3180, DRAG_DOWN), (3190, UP), (3800, PRESS), (3960, DRAG_UP), (3970, UP), (4700, PRESS), (4860, DRAG_UP), (4870, UP), (6200, PRESS), (6260, UP)],
    },
    Scenario {
        name: "idle-timer", modules: ALL, data: 0, calm: false, leap: (2000, 20_000), app: RADIO, ms: 5600, from: 1900, shots: &[3000, 5500],
        input: &[(100, PRESS), (240, DRAG_DOWN), (250, UP), (900, PRESS), (960, UP), (4600, PRESS), (4660, UP)],
    },
    Scenario {
        name: "idle-night", modules: ALL, data: 1, calm: false, leap: (1000, 20_000), app: RADIO, ms: 4400, from: 1000, shots: &[2400, 4300],
        input: &[(3000, PRESS), (3100, DRAG_LEFT), (3110, UP)],
    },
    Scenario {
        name: "wifi", modules: ALL, data: 0, calm: false, leap: (0, 0), app: SETTINGS, ms: 7600, from: 300, shots: &[250, 1000, 2700, 3300, 4200, 6000, 7500],
        input: &[(400, (1, 180, 102)), (460, UP), (3000, RIGHT), (3100, RIGHT), (3500, PRESS), (3560, UP)],
    },
];
