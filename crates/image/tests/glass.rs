//! Frosted glass and the light in the rim are worked out in the same memory.

use gfx::engine::TILE_PX;
use gfx::{Engine, H, List, Rect, Rim, W};

struct Glass {
    engine: Engine,
    screen: Vec<u16>,
}

impl Glass {
    /// The same picture, until it has settled. Gives back what shows through the
    /// round glass.
    fn show(&mut self, picture: impl Fn(&mut List)) -> Vec<u16> {
        let mut tile = vec![0; TILE_PX];
        for _ in 0..40 {
            picture(self.engine.begin());
            for i in 0..self.engine.plan(&mut tile).len() {
                let r = self.engine.render(i, &mut tile);
                for (y, row) in (r.y0..r.y1).zip(tile.chunks(r.w() as usize)) {
                    self.screen[(y * W + r.x0) as usize..][..row.len()].copy_from_slice(row);
                }
            }
        }
        let far = |i: usize| (i as i32 % W - W / 2).pow(2) + (i as i32 / W - H / 2).pow(2);
        (self.screen.iter().enumerate()).filter(|(i, _)| far(*i) < (W / 2).pow(2)).map(|(_, px)| *px).collect()
    }
}

fn lit(l: &mut List) {
    l.fill(Rect::SCREEN, 0, 32);
    l.rim(Rim { t: 0, energy: 200, colors: [0xff4000, 0x4060ff] }, 32);
}

#[test]
fn the_rim_is_the_same_after_glass_was_over_it() {
    let mut g = Glass { engine: Engine::new(), screen: vec![0; (W * H) as usize] };
    let before = g.show(lit);
    let covered = g.show(|l| {
        lit(l);
        l.frost(Rect::SCREEN, 0);
    });
    assert!(covered != before);
    assert!(g.show(lit) == before);
}
