//! The icons that apps draw themselves. Three of them that move take longer than a
//! frame, so each is painted ahead, and again once it would look different. That
//! takes too long for one frame as well, so it's done a few rows at a time.

use alloc::vec;
use alloc::vec::Vec;

use gfx::list::Cmd;
use gfx::{Engine, H, Image, Rect, W, Zoom};

use crate::Shell;
use crate::app::Module;
use crate::assets::TILE;

const SIDE: usize = TILE as usize;
const SIZE: usize = SIDE * SIDE;
/// One more than there are apps, as the screen still shows the last one of an
/// icon while the next is painted.
const PAINTED: usize = Module::ALL.len() + 1;
/// What an icon is made of, at most.
const MOST: usize = 12;
/// How many rows a frame has time for, and how many there's time for now and then
/// while something small moves.
const ROWS: usize = 24;
const BUSY_ROWS: usize = 12;
const BUSY_MS: u32 = 48;
/// How many pixels can change for it to be small.
const SMALL_PX: i32 = W * H / 12;

/// What's drawn on a whole screen then fits a tile.
const SMALL: Zoom = Zoom { size: TILE * 256 / W, x: TILE * 8, y: TILE * 8 };

/// One to draw.
#[derive(Clone, Copy)]
pub struct Icon {
    pub image: Image,
    /// One of `assets::badge`, which sticks out.
    pub badge: Option<usize>,
}

struct Painted {
    app: Option<Module>,
    badge: Option<usize>,
    /// How much of it is there. It's only used once that's all.
    rows: usize,
    cmds: [Cmd; MOST],
    len: usize,
    px: &'static mut [u16],
}

impl Painted {
    fn is(&self, app: Module) -> bool {
        self.app == Some(app) && self.rows == SIDE
    }
}

/// Empty until they're first needed.
pub struct Icons {
    all: Vec<Painted>,
    looked_at: u32,
}

impl Icons {
    pub const fn new() -> Icons {
        Icons { all: Vec::new(), looked_at: 0 }
    }

    /// The one it painted, or else the one that comes with the app.
    pub fn of(&self, app: Module) -> Icon {
        let Some(painted) = self.all.iter().find(|p| p.is(app)) else { return Icon { image: app.icon(), badge: None } };
        // SAFETY: only a free one is painted again, and a list from before then
        // isn't drawn any more.
        let px: &'static [u16] = unsafe { core::slice::from_raw_parts(painted.px.as_ptr(), SIZE) };
        Icon { image: Image::new(TILE as u16, TILE as u16, px).round(), badge: painted.badge }
    }

    fn open(&mut self) {
        // Drawing is quickest from a multiple of 16.
        let room: &'static mut [u128] = vec![0; (PAINTED * SIZE).div_ceil(8)].leak();
        // SAFETY: there's room for as many, more than aligned, and any bytes are a
        // pixel.
        let px: &'static mut [u16] = unsafe { core::slice::from_raw_parts_mut(room.as_mut_ptr().cast(), PAINTED * SIZE) };
        self.all.reserve_exact(PAINTED);
        self.all.extend(px.chunks_exact_mut(SIZE).map(|px| Painted { app: None, badge: None, rows: 0, cmds: [Cmd::NONE; MOST], len: 0, px }));
    }
}

impl Shell {
    /// Paints some of an icon that has changed, the ones in the middle first. Comes
    /// once a frame is planned, and says whether there was one. `scratch` is as in
    /// `Engine::paint`, and `busy` is whether something moves.
    #[inline(never)]
    pub(crate) fn paint_icon(&mut self, engine: &mut Engine, scratch: &mut [u16], busy: bool) -> bool {
        let unseen = self.launcher.is_gone() && self.hand.is_none();
        if busy && !(unseen && self.now.wrapping_sub(self.icons.looked_at) >= BUSY_MS) {
            return false;
        }
        if engine.moved() > SMALL_PX {
            return true;
        }
        self.icons.looked_at = self.now;
        if self.icons.all.is_empty() {
            self.icons.open();
        }
        let (all, s) = (&mut self.icons.all, &self.services);
        let n = s.modules.shown().count() as i32;
        let middle = self.launcher.selected(s);
        let middle = s.apps().position(|m| m == middle).unwrap_or(0) as i32;
        for i in 0..n {
            // It, the one after it, the one before it, and so on.
            let off = if i % 2 == 0 { -i / 2 } else { i / 2 + 1 };
            let Some(app) = s.apps().nth((middle + off).rem_euclid(n) as usize) else { continue };
            let own = self.apps.get(app);
            let old = all.iter().position(|p| p.is(app));
            if own.pictured(s) {
                let Some(old) = old else { continue };
                all[old].rows = 0;
                return true;
            }
            let list = engine.aside();
            list.zoomed(SMALL, |l| own.live(l, s));
            let cmds = list.cmds();
            debug_assert!(cmds.len() <= MOST, "{} has an icon of {} parts", app.manifest().id, cmds.len());
            let cmds = &cmds[..cmds.len().min(MOST)];
            if old.is_some_and(|old| all[old].cmds[..all[old].len] == *cmds) {
                continue;
            }
            let Some(new) = all.iter_mut().find(|p| p.rows < SIDE) else { return false };
            if new.app != Some(app) || new.cmds[..new.len] != *cmds {
                new.cmds[..cmds.len()].copy_from_slice(cmds);
                (new.app, new.badge, new.len, new.rows) = (Some(app), own.badge(), cmds.len(), 0);
            }
            let from = new.rows;
            new.rows = (from + if busy { BUSY_ROWS } else { ROWS }).min(SIDE);
            let rect = Rect { x0: 0, y0: from as i32, x1: TILE, y1: new.rows as i32 };
            engine.paint(rect, scratch, &mut new.px[from * SIDE..new.rows * SIDE]);
            if let (SIDE, Some(old)) = (new.rows, old) {
                all[old].rows = 0;
            }
            return true;
        }
        false
    }
}
