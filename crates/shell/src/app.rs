//! What an app is, and the ones there are. The list itself is generated from
//! `apps/*/app.toml`; see `crates/manifest`.

use gfx::{Image, List};

use crate::anim::Step;
use crate::assets::app_icon;
use crate::color::Tint;
use crate::ground::Ground;
use crate::host::Event;
use crate::services::Services;
use crate::stage::{self, Rows};
use crate::text::Str;
use crate::touch::Swipe;

/// How long the screen stays as it is with nobody at the knob, before an app
/// makes way for the clock, or for one that starts playing.
#[derive(Clone, Copy, PartialEq)]
pub enum Stays {
    /// For as long as they set it to.
    Briefly,
    /// Longer: they're busy with what it shows, though not with the knob.
    Long,
    /// Until it's done.
    On,
}

/// One full-screen app. Only the one in front gets input and time, and the
/// timer's while it can be seen.
pub trait App {
    /// News, also while it isn't in front.
    fn event(&mut self, _e: &Event, _s: &mut Services) {}
    /// `asked` is whether someone chose it, or it's just the one that's there.
    fn enter(&mut self, _asked: bool, _s: &mut Services) {}
    /// Another app took its place, or the launcher shows. It can come back from
    /// behind that as it was, without `enter`. After another app it hears of it.
    fn leave(&mut self, _s: &mut Services) {}
    fn resume(&mut self) {}
    /// Whether it had a use for the turn; if not, it's the volume's.
    fn turn(&mut self, _by: i32, _s: &mut Services) -> bool {
        false
    }
    fn tap(&mut self, _x: i32, _y: i32, _s: &mut Services) {}
    /// It's showing something that plays, so the shell puts the speakers above
    /// it and the volume around it.
    fn plays(&self, _s: &Services) -> bool {
        false
    }
    /// A finger moved sideways, `dx` px from where it went down. Say `true` to
    /// follow it; then `drop` comes when it lifts.
    fn drag(&mut self, _dx: i32, _s: &mut Services) -> bool {
        false
    }
    /// The list on screen and how long it is, for a finger to move.
    fn list(&mut self, _s: &Services) -> Option<(&mut Rows, usize)> {
        None
    }
    /// The finger lifted, moving at `speed` px per second.
    fn drop(&mut self, _speed: f32, _s: &mut Services) {}
    fn swipe(&mut self, to: Swipe, s: &mut Services) {
        if to == Swipe::Right {
            self.back(s);
        }
    }
    /// They hold the knob, or let go again. Only the assistant hears of that.
    fn hold(&mut self, _on: bool, _s: &mut Services) {}
    /// From one page to the one before it, which a swipe to the right does.
    fn back(&mut self, _s: &mut Services) {}
    /// Where the bar goes that says all apps are a swipe up away. Higher when
    /// something runs around the edge.
    fn bar_at(&self, _s: &Services) -> i32 {
        stage::BAR_R
    }
    fn stays(&self, _s: &Services) -> Stays {
        Stays::Briefly
    }
    /// A few words for the launcher. Empty shows the manifest's tagline.
    fn status(&self, _s: &Services) -> Str<48> {
        Str::new()
    }
    /// Its icon can be seen, so what that shows should be fresh. It comes before
    /// each frame.
    fn on_icon(&mut self, _s: &mut Services) {}
    /// Whether its icon is the picture of it, and not all drawn in `live`.
    fn pictured(&self, _s: &Services) -> bool {
        true
    }
    /// What its icon shows as things are right now, as if it had the whole screen.
    /// `stage::live` has what they're made of.
    fn live(&self, _l: &mut List, _s: &Services) {}
    /// Which of `assets::badge` is in the corner of what `live` draws, where that
    /// doesn't tell the app.
    fn badge(&self) -> Option<usize> {
        None
    }
    /// The light around its icon, if that isn't its color.
    fn tint(&self, _s: &Services) -> Option<Tint> {
        None
    }
    /// The clock shows some of what apps know: put that in `s`. It comes before
    /// each frame while that's up, whichever app is in front.
    fn glance(&mut self, _s: &mut Services) {}
    /// Whether anything on screen is still moving.
    fn tick(&mut self, _by: Step, _s: &mut Services) -> bool {
        false
    }
    /// Whether a finger that stays there is for the app. It says so for as long as
    /// that's there, in `Services::held`, and then it's no tap.
    fn keeps(&self, _x: i32, _y: i32, _s: &Services) -> bool {
        false
    }
    /// What's behind it, if that isn't its color, or that of what it plays.
    fn ground(&self, _s: &Services) -> Option<Ground> {
        None
    }
    /// Over the backdrop, which the shell has drawn.
    fn draw(&self, l: &mut List, s: &Services);
}

/// Something one app offers and another can lean on. Radio doesn't know what
/// a Sonos is, only that it needs something to play on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ability {
    Speakers,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shows {
    Stations,
    Spotify,
    Podcasts,
    Sounds,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Timer,
    Alarm,
    Assistant,
}

/// The part of a manifest the knob itself needs.
pub struct Manifest {
    pub id: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    /// `0xRRGGBB`.
    pub color: u32,
    pub gives: &'static [Ability],
    pub shows: Option<Shows>,
    pub role: Option<Role>,
    pub tools: &'static [Tool],
}

/// Something the assistant can do with an app.
pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// What each is called, and what it's for. All of them are texts.
    pub parameters: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/registry.rs"));

impl Module {
    pub fn manifest(self) -> &'static Manifest {
        &MODULES[self as usize]
    }

    pub fn tint(self) -> Tint {
        Tint::of(self.manifest().color)
    }

    pub fn icon(self) -> Image {
        app_icon(self as usize)
    }
}

/// Every app there is, in the order someone put them.
pub type Lineup = [Module; Module::ALL.len()];

/// From `radio,sonos,timer`, as kept in flash. Apps that are new since then come
/// after the one they'd come after otherwise.
pub fn lineup(ids: &str) -> Lineup {
    let mut all = Module::ALL;
    let mut n = 0;
    for m in ids.split(',').filter_map(|id| Module::ALL.into_iter().find(|m| m.manifest().id == id)) {
        if !all[..n].contains(&m) {
            all[n] = m;
            n += 1;
        }
    }
    let mut before = None;
    for m in Module::ALL {
        if !all[..n].contains(&m) {
            let at = before.and_then(|b| all[..n].iter().position(|m| *m == b)).map_or(0, |i| i + 1);
            all.copy_within(at..n, at + 1);
            all[at] = m;
            n += 1;
        }
        before = Some(m);
    }
    all
}

/// A set of installed apps. Every knob runs the same image, and this says
/// which parts of it are switched on. System apps always are; without
/// Settings a knob couldn't be rescued.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Modules(u32);

impl Modules {
    pub const ALL: Modules = Modules::from_bits(u32::MAX);
    /// Without those that only some people have a use for.
    pub const LISTED: Modules = Modules::from_bits(!UNLISTED);
    /// Of these, all that do what they say.
    pub const FINISHED: Modules = Modules::from_bits(!UNLISTED & !PRETENDS);

    /// Bits follow launcher order, which changes between versions: don't
    /// store them, store `ids`.
    pub const fn from_bits(bits: u32) -> Modules {
        Modules((bits | SYSTEM) & ((1u64 << Module::ALL.len()) - 1) as u32)
    }

    /// From `radio,sonos,timer`, as kept in flash. Apps this version doesn't
    /// have are skipped.
    pub fn from_ids(ids: &str) -> Modules {
        let bits = Module::ALL
            .iter()
            .filter(|m| ids.split(',').any(|id| id == m.manifest().id))
            .fold(0, |bits, m| bits | 1 << *m as u32);
        Modules::from_bits(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn has(self, m: Module) -> bool {
        self.0 >> m as u32 & 1 == 1
    }

    pub fn iter(self) -> impl Iterator<Item = Module> {
        Module::ALL.into_iter().filter(move |m| self.has(*m))
    }

    pub fn count(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Those with a screen of their own, which the launcher shows.
    pub const fn shown(self) -> Modules {
        Modules(self.0 & SCREENS)
    }

    /// The first one before anyone has moved any.
    pub const fn first(self) -> Module {
        Module::ALL[self.shown().0.trailing_zeros() as usize]
    }

    pub fn showing(self, what: Shows) -> Option<Module> {
        self.iter().find(|m| m.manifest().shows == Some(what))
    }

    pub fn acting_as(self, role: Role) -> Option<Module> {
        self.iter().find(|m| m.manifest().role == Some(role))
    }

    pub fn offers(self, a: Ability) -> bool {
        self.iter().any(|m| m.manifest().gives.contains(&a))
    }
}
