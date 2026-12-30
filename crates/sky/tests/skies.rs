use gfx::engine::TILE_PX;
use gfx::sky::{ACROSS, AROUND, Clouds, DOWN, Glow, Look};
use gfx::{Engine, W};
use shell::Sky;

const KINDS: [Sky; 12] = [
    Sky::Clear, Sky::Fair, Sky::Partly, Sky::Cloudy, Sky::Fog, Sky::Drizzle, Sky::Rain, Sky::Showers, Sky::Thunder, Sky::Snow, Sky::SnowShowers, Sky::Sleet,
];

fn painted(like: Sky, night: bool) -> &'static Look {
    let clouds = Box::leak(Box::new([(); 2].map(|_| Clouds([[0; ACROSS]; DOWN]))));
    let glow = Box::leak(Box::new(Glow([[0; _]; DOWN])));
    let [far, near] = &mut *clouds;
    sky::paint(like, night, [far, near], glow);
    Box::leak(Box::new(sky::look(like, night, 5, [&clouds[0], &clouds[1]], glow)))
}

/// What's on the screen at `t`, row by row.
fn screen(look: &'static Look, t: u32) -> Vec<u16> {
    let (mut engine, mut px) = (Box::new(Engine::new()), vec![0; TILE_PX]);
    engine.begin().sky(gfx::sky::Sky { look, t }, 32);
    let mut all = vec![0; (W * W) as usize];
    for i in 0..engine.plan(&mut px).len() {
        let r = engine.render(i, &mut px);
        for (y, row) in (r.y0..r.y1).zip(px.chunks_exact(r.w() as usize)) {
            let at = (y * W + r.x0) as usize;
            all[at..at + row.len()].iter_mut().zip(row).for_each(|(to, p)| *to = p.swap_bytes());
        }
    }
    all
}

/// 0..=255
fn light(px: u16) -> u32 {
    let [r, g, b] = [px >> 11, px >> 5 & 63, px & 31].map(|v| v as u32);
    (r * 299 * 255 / 31 + g * 587 * 255 / 63 + b * 114 * 255 / 31) / 1000
}

#[test]
fn white_text_can_be_read_on_every_sky() {
    for (like, night) in KINDS.iter().flat_map(|k| [(*k, false), (*k, true)]) {
        let look = painted(like, night);
        for t in [0, 20_000, 60_000] {
            let all = screen(look, t);
            // Where the words are, the lightest tenth decides.
            let mut there: Vec<_> = (195..300).flat_map(|y| all[y * 360 + 70..y * 360 + 290].iter().map(|p| light(*p))).collect();
            there.sort_unstable();
            let bright = there[there.len() * 9 / 10];
            assert!(bright < 205, "{like:?}, night {night}, at {t}: {bright}");
        }
    }
}

#[test]
fn every_sky_moves() {
    for (like, night) in KINDS.iter().flat_map(|k| [(*k, false), (*k, true)]) {
        let look = painted(like, night);
        let (a, b) = (screen(look, 5000), screen(look, 6000));
        let changed = a.iter().zip(&b).filter(|(a, b)| a != b).count();
        assert!(changed > 200, "{like:?}, night {night}: {changed}");
    }
}

#[test]
fn clouds_go_around_without_a_seam() {
    for like in [Sky::Partly, Sky::Cloudy, Sky::Fog] {
        for clouds in painted(like, false).clouds {
            let step = |u: usize| (0..DOWN).map(|v| (clouds.0[v][u] >> 4).abs_diff(clouds.0[v][u + 1] >> 4) as u32).sum::<u32>();
            let usual = (0..AROUND - 1).map(step).max().unwrap();
            assert!(step(AROUND - 1) <= usual, "{like:?}: {} over {usual}", step(AROUND - 1));
        }
    }
}
