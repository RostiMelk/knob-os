//! Input nobody planned: `storm-0`, `storm-1` and so on are each a different
//! twelve seconds of fast, careless use. The same number is always the same.

use demo::Data;
use image::scenarios::{Apps, BASE, Scenario};
use shell::{Input, Module};

struct Dice(u64);

impl Dice {
    /// 0 up to `n`.
    fn roll(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 33) as u32) % n
    }

    fn between(&mut self, a: i32, b: i32) -> i32 {
        a + self.roll((b - a) as u32) as i32
    }
}

const MS: u32 = 12_000;

pub fn storm(seed: u32) -> Scenario {
    let mut d = Dice(0x9e37_79b9_7f4a_7c15 ^ (seed as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    (0..8).for_each(|_| _ = d.roll(2));
    let mut input: Vec<(u32, Input)> = vec![];
    let mut now = 200;
    let turn = |d: &mut Dice, now: &mut u32, input: &mut Vec<(u32, Input)>| {
        let way = if d.roll(2) == 0 { 1 } else { -1 };
        for _ in 0..1 + d.roll(12) {
            input.push((*now, Input::Turn(way * d.between(1, 4))));
            *now += 16 + d.roll(90);
        }
    };
    while now < MS - 1500 {
        let (x, y) = (d.between(60, 300), d.between(60, 300));
        match d.roll(10) {
            0..=3 => turn(&mut d, &mut now, &mut input),
            4..=5 => {
                let (x, y) = if d.roll(2) == 0 { (180, 180) } else { (x, y) };
                input.push((now, Input::Down { x, y }));
                now += 30 + d.roll(120);
                input.push((now, Input::Up));
            }
            6..=7 => {
                let far = d.between(40, 200);
                let (dx, dy) = [(far, 0), (-far, 0), (0, far), (0, -far)][d.roll(4) as usize];
                input.push((now, Input::Down { x: 180 - dx / 2, y: 180 - dy / 2 }));
                now += 60 + d.roll(400);
                input.push((now, Input::Move { x: 180 + dx / 2, y: 180 + dy / 2 }));
                now += 10;
                input.push((now, Input::Up));
            }
            _ => {
                input.push((now, Input::Down { x, y }));
                now += 440 + d.roll(300);
                if d.roll(3) > 0 {
                    turn(&mut d, &mut now, &mut input);
                }
                input.push((now, Input::Up));
            }
        }
        // Often before the last thing has finished moving.
        now += if d.roll(3) == 0 { 400 + d.roll(900) } else { 20 + d.roll(260) };
    }
    Scenario {
        name: Box::leak(format!("storm-{seed}").into_boxed_str()),
        apps: if d.roll(2) == 0 { Apps::All } else { some(d.roll(1 << (Module::ALL.len() - 1))) },
        data: [Data::Normal, Data::Normal, Data::Crowded, Data::Crowded, Data::Empty][d.roll(5) as usize],
        calm: d.roll(8) == 0,
        app: Module::ALL[d.roll(Module::ALL.len() as u32) as usize],
        ms: MS,
        from: 100,
        input: Box::leak(input.into_boxed_slice()),
        ..BASE
    }
}

fn some(bits: u32) -> Apps {
    Apps::These(Module::ALL.into_iter().filter(|m| bits >> *m as u32 & 1 == 1).collect::<Vec<_>>().leak())
}
