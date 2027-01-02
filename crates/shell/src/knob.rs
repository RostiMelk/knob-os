//! The interface with its screen: what every host runs. A frame goes:
//!
//! ```text
//! for i in 0..knob.frame(ms): knob.render(i) into knob.buffer(i), start DMA
//! ```
//!
//! where drawing a tile has to wait for the one before the last to leave its
//! buffer. `frame` is no different: the last tile may still be on its way.

use gfx::Rect;
use gfx::engine::{Engine, TILE_PX};

use crate::{Modules, Shell};

/// Whoever answers the shell's `Action`s.
pub trait Host {
    /// Called before every `Shell::tick`. Says whether something is under way.
    fn tick(&mut self, shell: &mut Shell, now: u32) -> bool;
}

/// DMA needs the buffers aligned, and so do vector stores.
#[repr(C, align(64))]
struct Buffer([u16; TILE_PX]);

/// 125 KB, so it's best not on a stack.
pub struct Knob<H> {
    pub engine: Engine,
    pub shell: Shell,
    pub host: H,
    buffers: [Buffer; 2],
    /// Which buffer this frame's first tile is in. They take turns across frames
    /// too.
    first: usize,
    tiles: usize,
    busy: bool,
}

impl<H> Knob<H> {
    pub const fn new(host: H) -> Knob<H> {
        Knob {
            engine: Engine::new(),
            shell: Shell::new(Modules::LISTED),
            host,
            buffers: [const { Buffer([0; TILE_PX]) }; 2],
            first: 0,
            tiles: 0,
            busy: false,
        }
    }

    pub fn render(&mut self, i: usize) -> Rect {
        self.engine.render(i, &mut self.buffers[(self.first + i) & 1].0)
    }

    pub fn buffer(&self, i: usize) -> &[u16] {
        &self.buffers[(self.first + i) & 1].0
    }

    /// Whether the next frame can differ from this one without new input.
    pub fn busy(&self) -> bool {
        self.busy
    }
}

impl<H: Host> Knob<H> {
    pub fn frame(&mut self, now: u32) -> usize {
        self.busy = self.host.tick(&mut self.shell, now);
        self.shell.glass = self.engine.glass_ready();
        self.busy |= self.shell.tick(now);
        self.first = (self.first + self.tiles) & 1;
        let scratch = &mut self.buffers[self.first & 1].0;
        self.shell.draw(self.engine.begin());
        self.tiles = self.engine.plan(scratch).len();
        self.busy |= self.shell.paint_icon(&mut self.engine, scratch, self.busy);
        self.busy |= self.engine.unfinished();
        self.tiles
    }
}
