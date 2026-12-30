//! The volume.

use gfx::{Arc, List};

use super::THIN;
use crate::anim::{Spring, Step, lerp};
use crate::app::Ability;
use crate::services::Services;
use crate::WHITE;

/// Volume around the bezel, from lower left to lower right. Bold while it's being
/// turned, then thin.
pub struct Dial {
    /// Sweeps in once the app it's around has arrived.
    open: Spring,
    value: Spring,
    bold: Spring,
    seen: Spring,
    turned_at: u32,
    /// The number is worth showing.
    pub turned: bool,
}

const REST_MS: u32 = 1100;
/// Three quarters of the way around; the gap is at the bottom.
const SWEEP: f32 = 49152.0;
const START: u16 = 40960;
const OUTER: i32 = 178 * 16;

impl Dial {
    pub const fn new() -> Dial {
        Dial {
            open: Spring::new(0.0, 18.0),
            value: Spring::new(-1.0, 50.0), bold: Spring::new(0.0, 30.0), seen: Spring::new(1.0, 30.0), turned_at: 0, turned: false }
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        s.volume_by(by);
        self.turned_at = s.now();
        self.turned = s.modules.offers(Ability::Speakers);
    }

    /// `still` while the app fills the screen. The volume belongs to the edge of
    /// the glass, so it goes as the app leaves that and returns when it's back.
    pub fn tick(&mut self, by: Step, around: bool, still: bool, s: &Services) -> bool {
        if !around {
            self.open.jump(0.0);
        }
        self.open.to = around as i32 as f32;
        let volume = s.playback.volume as f32 / 100.0;
        if self.value.to < 0.0 {
            self.value.jump(volume);
        }
        self.value.to = volume;
        self.turned &= s.now().wrapping_sub(self.turned_at) < REST_MS;
        self.bold.to = self.turned as i32 as f32;
        // Slower down than up.
        self.bold.rate = if self.turned { 40.0 } else { 16.0 };
        // Ticks on while the timeout runs, or it would never end.
        self.seen.to = still as i32 as f32;
        self.seen.rate = if still { 24.0 } else { 160.0 };
        self.seen.step(by) | self.open.step(by) | self.value.step(by) | self.bold.step(by) | self.turned
    }

    pub fn draw(&self, l: &mut List) {
        let (open, seen) = (self.open.at, self.seen.at);
        if open < 0.01 || seen < 0.02 {
            return;
        }
        let bold = self.bold.at.clamp(0.0, 1.0);
        let width = (4.0 + bold * 4.0) as i32 * 16;
        let arc = |share: f32| {
            // Steps finer than a pixel at this radius would redraw for nothing.
            let sweep = ((share.clamp(0.0, 1.0) * SWEEP) as u32 & !31).max(32);
            Arc { outer: OUTER, inner: OUTER - width, start: START, sweep }
        };
        l.arc(arc(open), THIN, (lerp(4.0, 6.0, bold) * seen) as u32);
        l.arc(arc(self.value.at * open), WHITE, (lerp(14.0, 32.0, bold) * seen) as u32);
    }
}
