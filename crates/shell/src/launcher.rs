use gfx::glow::{COLORS, blend};
use gfx::{Glow, H, List, W, Zoom};

use crate::anim::{Spring, Step, lerp, smooth, stretch};
use crate::app::{MODULES, Module};
use crate::assets::TILE;
use crate::color::Tint;
use crate::ground::whole;
use crate::host::Haptic;
use crate::services::Services;
use crate::stage::{Carousel, MID, TILE_Y};
use crate::{FLICK, assets, stage};

/// Between apps, and before they've closed in on each other.
const GAP: f32 = 124.0;
const FAR: f32 = 250.0;
const SMALL: f32 = 0.7;
/// And how much there is of them, of 32.
const FAINT: f32 = 15.0;
/// How far a finger moves for an app to become its icon. The app's bottom edge
/// then stays right under it.
const PULL: f32 = (H - TILE) as f32 / 2.0;
/// How large a stroke of the bar makes the app hop, in `away`s per second.
const HOP: f32 = 5.0;
/// How far up the row goes to make way for the clock, in px.
const LIFT: f32 = 110.0;
/// How much light there is below them, of 1.
const REST: f32 = 0.5;
/// How much larger an app is that's picked up, in presses of a finger.
const RAISE: f32 = 3.0;
/// How far a finger takes it past the middle between two places before the
/// next app makes room, in places.
const OVER: f32 = 0.55;
/// From here, in px off the middle, the row comes along, a place every so often.
const EDGE: f32 = 96.0;
const EDGE_MS: u32 = 420;
/// How fast it sets off when it can't go that way, in px per second.
const NUDGE: f32 = 700.0;

/// Every app in a row, turned past like stations. The one in front isn't
/// covered by it: it shrinks until it's its own icon, with a finger or without.
pub struct Launcher {
    /// 0 with the app filling the screen, 1 when it's an icon among the others.
    away: Spring,
    /// How far a finger has pulled it sideways, in px.
    aside: Spring,
    /// How far it's gone up, 1 when there's nothing left to see of it.
    lift: Spring,
    /// `away` when a finger took hold of it.
    grabbed: f32,
    row: Carousel,
    carried: Option<Carried>,
    /// How far that has come off the others. It points at 1 until it's put down.
    raised: Spring,
    /// The light that comes up with a finger from below.
    light: Spring,
    /// How far that stretches the bar.
    bar: Spring,
}

/// An app someone picked up, until it's back among the others.
struct Carried {
    app: Module,
    /// Its place in the row, which the others leave free.
    place: Spring,
    /// How far a finger has it from the middle, in px.
    hang: Spring,
    /// How long it's been at the edge.
    edge_ms: u32,
}

/// Draws what an app's icon shows right now.
pub type Live<'a> = &'a mut dyn FnMut(Module, &mut List);

/// Its middle is in 1/16 px, and `size` in px.
pub fn icon(l: &mut List, (x, y): (i32, i32), size: f32, app: Module, live: Live) {
    let size = (size * 16.0) as i32;
    l.scaled(x, y, size, app.icon(), 32);
    l.zoomed(Zoom { size: size / (W / 16), x, y }, |l| live(app, l));
}

/// Dims what's there by covering it with what's `around` it, as its parts would
/// show through each other.
fn dim(l: &mut List, at: (i32, i32), size: f32, around: u16, alpha: u32) {
    if alpha < 32 {
        l.disc(at.0, at.1, (size * 16.0) as i32 + 8, around, 32 - alpha);
    }
}

fn count(s: &Services) -> i32 {
    s.modules.shown().count() as i32
}

fn nth(s: &Services, i: i32) -> Module {
    s.apps().nth(i.rem_euclid(count(s)) as usize).unwrap_or(s.modules.first())
}

/// How far `at` is from `from` to `to`, 0 before and 1 after.
fn part(at: f32, from: f32, to: f32) -> f32 {
    ((at - from) / (to - from)).clamp(0.0, 1.0)
}

/// Where the app in front is while it's on its way, and how much of it there
/// still is: the rest is its icon already.
pub struct Card {
    pub zoom: Zoom,
    pub app: f32,
    pub icon: f32,
}

impl Carried {
    /// To the next place, unless this is the last.
    fn go(&mut self, by: i32, s: &mut Services) -> bool {
        let went = s.move_app(self.app, by);
        if went {
            self.place.to += by as f32;
            s.act(Haptic::Tick);
        }
        went
    }
}

impl Launcher {
    pub const fn new() -> Launcher {
        Launcher { away: Spring::new(0.0, 22.0), aside: Spring::new(0.0, 22.0), lift: Spring::new(0.0, 26.0), grabbed: 0.0, row: Carousel::new(), carried: None, raised: Spring::new(0.0, 26.0), light: Spring::new(0.0, 24.0), bar: Spring::bouncy(0.0, 26.0, 0.4) }
    }

    pub fn is_open(&self) -> bool {
        self.away.to > 0.5 && self.lift.to < 0.5
    }

    /// 0 where it belongs, 1 all the way up.
    pub fn lift(&self) -> f32 {
        self.lift.at.clamp(0.0, 1.0)
    }

    /// The app fills the screen, and stays there.
    pub fn is_gone(&self) -> bool {
        self.away.at == 0.0 && self.away.to == 0.0
    }

    /// How far a finger has drawn up the bar.
    pub fn pulled(&self) -> f32 {
        self.bar.at
    }

    /// There's nothing but the row to see.
    pub fn is_all(&self) -> bool {
        self.away.at > 0.9 && self.lift.at == 0.0
    }

    /// How dark it is behind the row, 1 for black. An app stands out from it
    /// at once, and its icon has no other edge than that.
    pub fn dark(&self) -> f32 {
        lerp(0.5, 1.0, part(self.away(), 0.0, 0.4)) * (1.0 - self.lift())
    }

    /// What comes up from below: the color of the app in the middle, and more of
    /// it where someone pulls that up.
    pub fn light(&self, around: u16, s: &Services) -> Option<Glow> {
        // Until then an app covers it.
        let (rest, pulled) = (part(self.away(), 0.3, 1.0), self.light.at);
        let strong = rest.max(pulled);
        if strong < 0.02 {
            return None;
        }
        let tint = self.tint(s);
        let (near, around) = (tint.near(REST), whole(around));
        let colors = core::array::from_fn(|i| {
            let t = i as f32 / (COLORS - 1) as f32;
            let there = smooth(1.0 - t);
            blend(blend(around, near, rest * there), blend(tint.pale, tint.light, t * 2.5), pulled * there * 0.8)
        });
        Some(Glow { x: MID, y: 430, r: lerp(90.0, 200.0, strong) as i32, colors, ..Glow::NONE })
    }

    /// Halfway between two apps, it's that between their colors.
    fn tint(&self, s: &Services) -> Tint {
        if let Some(carried) = &self.carried {
            return carried.app.tint();
        }
        // In steps, as each has all of the light drawn again.
        let at = stage::floor(self.row.at.at * 4.0 + 0.5) as f32 / 4.0;
        let left = stage::floor(at);
        nth(s, left).tint().toward(&nth(s, left + 1).tint(), at - left as f32)
    }

    /// 0 with the app filling the screen, 1 when it's an icon.
    pub fn away(&self) -> f32 {
        self.away.at.clamp(0.0, 1.0)
    }

    /// Puts an app in the middle, unless the row is in use already.
    fn line_up(&mut self, app: Module, s: &Services) {
        if self.is_gone() {
            let at = s.apps().position(|m| m == app).unwrap_or(0);
            self.row.jump(at as i32);
        }
    }

    pub fn close(&mut self) {
        self.away.to = 0.0;
        self.away.rate = 24.0;
        self.put_down();
        self.carried = None;
    }

    pub fn carries(&self) -> bool {
        self.carried.is_some() && self.raised.to == 1.0
    }

    /// Picks up the app at `x` and `y`, if that's the one in the middle.
    pub fn pick_up(&mut self, x: i32, y: i32, s: &mut Services) {
        if self.away.at < 0.95 || count(s) < 2 || stage::beside(x, y).is_some() {
            return;
        }
        let place = self.row.points_at().rem_euclid(count(s));
        self.row.jump(place);
        self.carried = Some(Carried { app: nth(s, place), place: Spring::new(place as f32, 20.0), hang: Spring::new(0.0, 20.0), edge_ms: 0 });
        self.raised.to = 1.0;
        s.act(Haptic::Bump);
    }

    /// It follows a finger, `dx` px from where that took hold of it.
    pub fn carry(&mut self, dx: i32, s: &mut Services) {
        if !self.carries() {
            return;
        }
        let Some(c) = &mut self.carried else { return };
        c.hang.jump(dx as f32);
        let off = self.row.at.to + c.hang.at / GAP - c.place.to;
        if off.abs() > OVER {
            c.go(off.signum() as i32, s);
        }
    }

    /// The finger is gone, but it stays up.
    pub fn leave(&mut self) {
        if let Some(c) = &mut self.carried {
            c.hang.to = 0.0;
        }
    }

    pub fn put_down(&mut self) {
        self.leave();
        self.raised.to = 0.0;
        if let Some(c) = &self.carried {
            self.row.at.to = c.place.to;
        }
    }

    /// Without the way back.
    pub fn vanish(&mut self) {
        self.away.jump(0.0);
        self.aside.jump(0.0);
        self.lift.jump(0.0);
        self.put_down();
        self.carried = None;
        self.raised.jump(0.0);
        self.light.jump(0.0);
        self.bar.jump(0.0);
    }

    /// Comes down from where it goes up and away, with `app` in the middle.
    pub fn land(&mut self, app: Module, s: &Services) {
        self.line_up(app, s);
        self.away.jump(1.0);
        self.lift.jump(0.95);
        self.lift.to = 0.0;
    }

    /// A finger takes hold of the app, wherever it's got to.
    pub fn grab(&mut self, front: Module, s: &Services) {
        self.line_up(front, s);
        self.grabbed = self.away.at;
    }

    /// It was an icon when a finger took hold of it.
    pub fn grabbed_open(&self) -> bool {
        self.grabbed > 0.5
    }

    /// It follows, `dx` and `dy` px from where it was grabbed.
    pub fn pull(&mut self, dx: i32, dy: i32) {
        let up = self.grabbed_open() && dy < 0;
        self.lift.jump(if up { (-dy as f32 / LIFT * 0.6).min(0.9) } else { 0.0 });
        let to = if up { 1.0 } else { self.grabbed - dy as f32 / PULL };
        self.away.jump(if to > 1.0 { 1.0 + stretch(to - 1.0, 0.25) } else { to.max(0.0) });
        self.aside.jump(dx as f32 * self.away());
        let pulls = !self.grabbed_open();
        // Most of it has gone once the other apps are there.
        let (up, there) = ((self.away() * 1.8).min(1.0), smooth(self.away() * 2.0 - 1.0));
        self.light.to = if pulls { up * (1.0 - 0.7 * there) } else { 0.0 };
        self.bar.to = if pulls { (self.away() * 5.0).min(1.0) } else { 0.0 };
    }

    /// The finger let go at `speed` px per second, down positive. A flick
    /// decides by itself, else it's how far it has come. Says whether it went up
    /// and away, which it only does if there's something `below`.
    pub fn let_go(&mut self, speed: f32, below: bool) -> bool {
        self.light.to = 0.0;
        self.bar.to = 0.0;
        if self.lift.at > 0.0 {
            let goes = below && if speed.abs() > FLICK { speed < 0.0 } else { self.lift.at > 0.35 };
            self.lift.to = goes as i32 as f32;
            self.lift.speed = -speed / LIFT;
            return goes;
        }
        let open = if speed.abs() > FLICK { speed < 0.0 } else { self.away.at > 0.4 };
        self.away.to = open as i32 as f32;
        self.away.speed = -speed / PULL;
        self.away.rate = 22.0;
        self.aside.to = 0.0;
        false
    }

    /// The app gives a little and falls back: there's something behind it.
    pub fn hop(&mut self, front: Module, s: &Services) {
        self.line_up(front, s);
        self.away.rate = 20.0;
        self.away.speed = HOP;
    }

    /// The app becomes its icon without a finger.
    pub fn shrink(&mut self, front: Module, s: &Services) {
        self.line_up(front, s);
        self.away.to = 1.0;
        self.away.rate = 22.0;
    }

    pub fn turn(&mut self, by: i32, s: &mut Services) {
        if self.carries() && let Some(c) = &mut self.carried {
            for _ in 0..by.abs() {
                if c.go(by.signum(), s) {
                    self.row.by(by.signum());
                } else {
                    // There's no further.
                    c.hang.speed = NUDGE * by.signum() as f32;
                }
            }
            return;
        }
        self.carried = None;
        let before = self.row.points_at();
        self.row.by(by);
        self.stay(s);
        if self.row.points_at() != before {
            s.act(Haptic::Tick);
        }
    }

    pub fn drag(&mut self, dx: i32) {
        self.carried = None;
        self.row.drag(dx, GAP);
    }

    pub fn drop(&mut self, speed: f32, s: &Services) {
        self.row.drop(speed, GAP, 6.0);
        self.stay(s);
    }

    /// Two apps don't go round: the other one would be on both sides.
    fn stay(&mut self, s: &Services) {
        let count = count(s);
        if count < 3 {
            self.row.at.to = self.row.at.to.clamp(0.0, count as f32 - 1.0);
        }
    }

    pub fn selected(&self, s: &Services) -> Module {
        nth(s, self.points_at())
    }

    fn points_at(&self) -> i32 {
        self.carried.as_ref().map_or(self.row.points_at(), |c| c.place.to as i32)
    }

    /// The app to open. A tap on a neighbor brings that to the middle first.
    pub fn tap(&mut self, x: i32, y: i32, s: &mut Services) -> Option<Module> {
        match stage::beside(x, y) {
            Some(side) => {
                self.turn(side, s);
                None
            }
            None => Some(self.selected(s)),
        }
    }

    pub fn tick(&mut self, by: Step, s: &mut Services) -> bool {
        let busy = self.tick_carried(by, s) | self.away.step(by) | self.aside.step(by) | self.lift.step(by) | self.light.step(by) | self.bar.step(by) | self.raised.step(by) | (!self.is_gone() && self.row.step(by));
        if self.lift.to == 1.0 && self.lift.at > 0.95 {
            self.vanish();
        }
        if !busy && self.is_open() && !self.row.held() {
            // Unwind whole laps while nothing moves.
            self.row.jump(self.row.points_at().rem_euclid(count(s)));
        }
        busy
    }

    fn tick_carried(&mut self, by: Step, s: &mut Services) -> bool {
        let up = self.carries();
        let Some(c) = &mut self.carried else { return false };
        let at_edge = up && c.hang.to.abs() > EDGE;
        c.edge_ms = if at_edge { c.edge_ms + by.ms } else { 0 };
        if c.edge_ms >= EDGE_MS {
            c.edge_ms = 0;
            let on = c.hang.to.signum() as i32;
            if c.go(on, s) {
                self.row.by(on);
            }
        }
        let busy = c.place.step(by) | c.hang.step(by) | at_edge;
        if !up && !busy && self.raised.at == 0.0 && self.row.at.at == self.row.at.to {
            self.carried = None;
        }
        busy
    }

    /// Where `front` sits in the row, counted from the middle.
    fn place(&self, front: Module, s: &Services) -> f32 {
        let n = count(s) as f32;
        let at = s.apps().position(|m| m == front).unwrap_or(0) as f32;
        let off = at - self.row.at.at;
        // The nearest of all its places, as the row goes round.
        if n < 3.0 { off } else { off - ((off / n + 1000.5) as i32 - 1000) as f32 * n }
    }

    /// Nothing while the app fills the screen, or has become just an icon.
    pub fn card(&self, front: Module, s: &Services) -> Option<Card> {
        let away = self.away.at;
        if away <= 0.0 || away == 1.0 && self.aside.at == 0.0 {
            return None;
        }
        let t = away.clamp(0.0, 1.0);
        let place = self.place(front, s);
        let size = TILE as f32 * lerp(1.0, SMALL, place.abs().min(1.0));
        // Pulled further than that, it still gives.
        let size = lerp(W as f32, size, t) - (away - t) * PULL;
        let x = lerp(W as f32 / 2.0, W as f32 / 2.0 + place * GAP, t) + self.aside.at;
        let y = lerp(H as f32 / 2.0, TILE_Y as f32, t) - (away - t) * PULL;
        Some(Card {
            zoom: Zoom { size: (size * 256.0 / W as f32) as i32, x: (x * 16.0) as i32, y: (y * 16.0) as i32 },
            app: 1.0 - part(t, 0.28, 0.42),
            icon: part(t, 0.42, 0.58),
        })
    }

    /// Everything but the app on its way, on the color `around` it. `live` draws
    /// what an icon shows right now.
    pub fn draw(&self, l: &mut List, s: &Services, front: Module, status: &str, around: u16, live: Live) {
        let count = count(s);
        let t = self.away();
        let others = part(t, 0.6, 1.0);
        // Nothing of it can be seen yet.
        if others == 0.0 {
            return;
        }
        let on_its_way = self.card(front, s).is_some();
        // The press that opened it isn't meant for the app in the middle.
        let press = if t == 1.0 { s.press } else { 0.0 } - RAISE * self.raised.at;
        let there = 1.0 - self.lift();
        l.offset.1 = (-LIFT * self.lift()) as i32;
        l.alpha = (others * there * 32.0) as u8;
        match &self.carried {
            Some(c) => {
                self.draw_others(l, s, c, around, live);
                l.offset.0 = c.hang.at as i32;
                icon(l, (MID * 16, TILE_Y * 16), stage::pressed(TILE as f32, press), c.app, live);
                l.offset.0 = 0;
            }
            None => {
                for (i, far, x, size) in stage::places(self.row.at.at, lerp(FAR, GAP, others), TILE as f32, SMALL) {
                    let app = nth(s, i);
                    if (count > 2 || (0..count).contains(&i)) && !(on_its_way && app == front) {
                        let size = if far < 0.5 { stage::pressed(size, press) } else { size };
                        let at = ((x * 16.0) as i32, TILE_Y * 16);
                        icon(l, at, size, app, live);
                        dim(l, at, size, around, lerp(32.0, FAINT, far) as u32);
                    }
                }
            }
        }
        l.alpha = (part(t, 0.7, 1.0) * there * 32.0) as u8;
        let p = &s.playback;
        match (p.state, s.system.wifi.as_str()) {
            (state, _) if state.is_on() => stage::pill(l, assets::MUSIC, p.title.as_str()),
            (_, "") => stage::pill(l, assets::WIFI, "Not connected"),
            (_, wifi) => stage::pill(l, assets::WIFI, wifi),
        }
        let app = &MODULES[self.selected(s) as usize];
        let about = match status {
            _ if self.carries() => "Turn to move it",
            "" => app.tagline,
            status => status,
        };
        stage::caption(l, app.name, about);
        stage::dots(l, count as usize, self.points_at().rem_euclid(count) as usize);
        l.alpha = 32;
        l.offset.1 = 0;
    }

    /// All but the one that's carried. They leave its place free, and pass under
    /// it from one side to the other.
    fn draw_others(&self, l: &mut List, s: &Services, carried: &Carried, around: u16, live: Live) {
        let n = count(s) - 1;
        let at = self.row.at.at;
        let near = at as i32;
        for i in near - 3..=near + 2 {
            if n < 2 && !(0..n).contains(&i) {
                continue;
            }
            let Some(app) = s.apps().filter(|m| *m != carried.app).nth(i.rem_euclid(n) as usize) else { continue };
            let place = i as f32 - at + (i as f32 - carried.place.at + 1.0).clamp(0.0, 1.0);
            let (x, size) = (W as f32 / 2.0 + place * GAP, TILE as f32 * SMALL);
            if x + size / 2.0 > 0.0 && x - size / 2.0 < W as f32 {
                let at = ((x * 16.0) as i32, TILE_Y * 16);
                icon(l, at, size, app, live);
                dim(l, at, size, around, FAINT as u32);
            }
        }
    }
}
