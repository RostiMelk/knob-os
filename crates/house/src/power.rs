//! What the knob runs on, from the only thing it can measure: how many mV the
//! line has that feeds it. Off the cable, that's the battery's.

use shell::services::Power;

/// A full battery has 4200. A cable has more, even a long one.
const CABLE: u32 = 4400;

/// How much is left of a lithium battery at so many mV.
const CURVE: [(u32, u32); 13] = [
    (3000, 0), (3300, 5), (3500, 10), (3600, 20), (3650, 30), (3700, 40), (3750, 50),
    (3800, 60), (3900, 70), (4000, 80), (4100, 90), (4150, 95), (4200, 100),
];

fn left(mv: u32) -> u8 {
    let above = CURVE.iter().position(|p| p.0 > mv);
    let percent = match above {
        None => 100,
        Some(0) => 0,
        Some(i) => {
            let ((low, from), (high, to)) = (CURVE[i - 1], CURVE[i]);
            from + (to - from) * (mv - low) / (high - low)
        }
    };
    percent as u8
}

/// The line gives way for moments, when the radio sends or the screen lights
/// up. So it's what it has been lately that counts, and a battery only gets
/// fuller by a clear margin.
#[derive(Default)]
pub struct Meter {
    /// In 1/16 mV.
    lately: Option<u32>,
    said: Option<u8>,
}

const MARGIN: u8 = 4;

impl Meter {
    pub fn read(&mut self, mv: u32) -> Power {
        if mv > CABLE {
            *self = Meter::default();
            return Power::Cable;
        }
        let lately = self.lately.map_or(mv * 16, |l| l - l / 16 + mv);
        self.lately = Some(lately);
        let now = left((lately + 8) / 16);
        let said = match self.said {
            Some(said) if now > said && now < said + MARGIN => said,
            _ => now,
        };
        self.said = Some(said);
        Power::Battery(said)
    }
}
