//! Names can be of any length, but there's only so much room.

use gfx::list::{Cmd, Shape};
use gfx::{Font, List, W};
use demo::Data;
use shell::assets::TICKS;
use shell::{Input, Module, Modules};

/// Between texts there, and between text and the edge of the glass.
const TIGHT: i32 = 1;

fn width(c: &Cmd) -> (i32, i32) {
    (c.bounds.x0 + Font::LEAN, c.bounds.x1 - Font::LEAN)
}

/// Text that runs into other text, or off the glass.
fn misplaced(l: &List) -> Option<String> {
    let cmds = l.cmds();
    // What's behind frosted glass can't be read anyway.
    let front = cmds.iter().rposition(|c| matches!(c.shape, Shape::Frost { .. })).map_or(0, |i| i + 1);
    // The marks around the edge, the huge numerals and the letter that stands
    // for someone are drawings.
    let read = |c: &&Cmd| match c.shape {
        Shape::Text { words, .. } | Shape::SmallText { words, .. } => {
            words.font != TICKS && words.font.line_height() <= 60 && l.text(words).chars().nth(1).is_some()
        }
        _ => false,
    };
    let texts = cmds[front..].iter().filter(read).collect::<Vec<_>>();
    for (i, a) in texts.iter().enumerate() {
        let (x0, x1) = width(a);
        let y = (a.bounds.y0 + a.bounds.y1) / 2 - W / 2;
        let far = (x0 - W / 2).abs().max((x1 - W / 2).abs());
        if far * far + y * y > (W / 2 + TIGHT) * (W / 2 + TIGHT) {
            return Some(format!("off the glass: {:?}", a.bounds));
        }
        for b in &texts[..i] {
            let across = x1.min(width(b).1) - x0.max(width(b).0);
            let down = a.bounds.y1.min(b.bounds.y1) - a.bounds.y0.max(b.bounds.y0);
            if across > TIGHT && down > 10 {
                return Some(format!("on top of each other: {:?} and {:?}", a.bounds, b.bounds));
            }
        }
    }
    None
}

/// Wanders about, looking whenever everything stands still.
#[test]
fn every_text_has_its_place() {
    for seed in 1..=24u32 {
        let mut k = Box::new(image::knob());
        let mut l = Box::new(List::new());
        let i = seed as usize;
        let data = [Data::Crowded, Data::Crowded, Data::Normal, Data::Empty, Data::Stranger, Data::New][i % 6];
        k.host.start(&mut k.shell, data, Modules::ALL, false, Some(Module::ALL[i % Module::ALL.len()]));
        let mut dice = seed.wrapping_mul(0x9e37_79b9);
        let mut roll = |n: u32| {
            dice ^= dice << 13;
            dice ^= dice >> 17;
            dice ^= dice << 5;
            (dice % n) as i32
        };
        let (mut now, mut trail) = (0, Vec::new());
        for _ in 0..120 {
            let (x, y) = (60 + roll(240), 60 + roll(260));
            let to = [(x, y), (x, y), (x, y), (x, y - 120), (x, y + 120), (x - 120, y), (x + 120, y)][roll(7) as usize];
            let turn = roll(3) == 0;
            let by = roll(9) - 4;
            trail.push(if turn { (by, 0, 0, 0) } else { (x, y, to.0, to.1) });
            for f in 0..90 {
                match f {
                    0 if turn => k.shell.input(Input::Turn(by)),
                    0 => k.shell.input(Input::Down { x, y }),
                    1..=6 if !turn && to != (x, y) => k.shell.input(Input::Move { x: x + (to.0 - x) * f / 6, y: y + (to.1 - y) * f / 6 }),
                    7 if !turn => k.shell.input(Input::Up),
                    _ => {}
                }
                now += 16;
                k.frame(now);
                if f > 20 && !k.busy() {
                    break;
                }
            }
            if !k.busy() {
                l.clear();
                k.shell.draw(&mut l);
                if let Some(what) = misplaced(&l) {
                    panic!("seed {seed}, {:?}, {:?}: {what}", k.shell.view(), k.shell.front());
                }
            }
        }
    }
}
