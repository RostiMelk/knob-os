//! `sim shots`    draws every scenario to target/shots, and all on one sheet.png
//! `sim check`    the chip's pixels match this computer's, and redrawing only
//!                what changed gives the same screen as redrawing all of it
//! `sim film <scenario> [from ms] [step ms] [count]`    how it moves, to
//!                target/shots/film.png
//! `sim perf`     frame times on the emulated chip; fails when over budget
//! `sim trace <scenario>`    every frame's time
//! `sim profile <scenario> [from ms] [to ms]`  where the cycles go, and per
//!                address in target/profile.txt
//!
//! `sim play`     use the knob by hand and get pictures; see `play::HELP`
//!
//! Add part of a scenario's name to run just those. `storm` is 48 rounds of
//! random use, and `storm-7` is one of them.

mod chip;
mod play;
mod storm;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use chip::Chip;
use gfx::{H, Rect, W};
use image::Knob;
use image::scenarios::{SCENARIOS, STEP_MS, Scenario};
use image::timing::{HEAD, Times};
use shell::{Input, Module, View};

/// What `shots` drew, by scenario.
static SHEET: Mutex<Vec<(&str, Vec<Screen>)>> = Mutex::new(vec![]);


/// What the panel shows, in the panel's byte order.
#[derive(Clone)]
struct Screen(Vec<u16>);

impl Screen {
    fn new() -> Screen {
        Screen(vec![0; (W * H) as usize])
    }

    fn put(&mut self, r: Rect, px: &[u16]) {
        for (y, row) in (r.y0..r.y1).zip(px.chunks(r.w() as usize)) {
            let at = (y * W + r.x0) as usize;
            self.0[at..at + row.len()].copy_from_slice(row);
        }
    }

    /// The first pixel under the round glass that differs.
    fn differs(&self, o: &Screen) -> Option<(i32, i32, u16, u16)> {
        (0..W * H).map(|i| (i % W, i / W)).find_map(|(x, y)| {
            let (dx, dy) = (2 * x + 1 - W, 2 * y + 1 - H);
            let at = (y * W + x) as usize;
            let (a, b) = (self.0[at].swap_bytes(), o.0[at].swap_bytes());
            (a != b && dx * dx + dy * dy <= W * W).then_some((x, y, a, b))
        })
    }

    fn save(&self, path: &str) {
        write_png(path, W as usize, H as usize, &self.rgba());
    }

    /// This many to a row, half size, round like the glass and apart.
    fn save_sheet(frames: &[Screen], across: usize, path: &str) {
        const GAP: usize = 12;
        // Few enough to look at closely are as large as on the knob.
        let less = if frames.len() > 16 { 2 } else { 1 };
        let (w, h) = (W as usize / less + GAP, H as usize / less + GAP);
        let wide = w * across.min(frames.len().max(1));
        let mut out = vec![0; wide * h * frames.len().div_ceil(across) * 4];
        for (i, frame) in frames.iter().enumerate() {
            let px = frame.rgba();
            for y in 0..h - GAP {
                for x in 0..w - GAP {
                    let to = ((i / across * h + y + GAP / 2) * wide + i % across * w + x + GAP / 2) * 4;
                    for c in 0..4 {
                        let at = |dx, dy| px[((y * less + dy) * W as usize + x * less + dx) * 4 + c] as u32;
                        let all: u32 = (0..less * less).map(|i| at(i % less, i / less)).sum();
                        out[to + c] = (all as usize / (less * less)) as u8;
                    }
                }
            }
        }
        write_png(path, wide, out.len() / 4 / wide, &out);
    }

    fn rgba(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.0.len() * 4);
        for (i, c) in self.0.iter().enumerate() {
            let (x, y) = (i as i32 % W, i as i32 / W);
            let r = (((2 * x + 1 - W).pow(2) + (2 * y + 1 - H).pow(2)) as f32).sqrt() / 2.0;
            let c = c.swap_bytes() as u32;
            let edge = ((180.5 - r).clamp(0.0, 1.0) * 255.0) as u8;
            rgba.extend([((c >> 11) * 255 / 31) as u8, ((c >> 5 & 63) * 255 / 63) as u8, ((c & 31) * 255 / 31) as u8, edge]);
        }
        rgba
    }
}

fn write_png(path: &str, w: usize, h: usize, rgba: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    png.set_color(png::ColorType::Rgba);
    png.write_header().unwrap().write_image_data(rgba).unwrap();
}

fn native_frame(k: &mut Knob, now: u32, screen: &mut Screen) {
    for i in 0..k.frame(now) {
        let r = k.render(i);
        screen.put(r, k.buffer(i));
    }
}

fn play(s: &Scenario, mut each: impl FnMut(u32, &[Input])) {
    let mut next = 0;
    for f in 0..s.ms / STEP_MS {
        let mut input = vec![];
        s.play(f * STEP_MS, &mut next, |i| input.push(i));
        each(f * STEP_MS, &input);
    }
}

fn shots(s: &Scenario) -> Result<String, String> {
    let (mut k, mut screen) = (Box::new(image::knob()), Screen::new());
    s.start(&mut k);
    let mut out = vec![];
    let mut frames = vec![];
    play(s, |now, input| {
        input.iter().for_each(|i| k.shell.input(*i));
        native_frame(&mut k, s.clock(now), &mut screen);
        if s.shots.iter().any(|t| t / STEP_MS * STEP_MS == now) {
            let path = format!("target/shots/{}-{now}.png", s.name);
            screen.save(&path);
            out.push(path);
            frames.push(screen.clone());
        }
    });
    SHEET.lock().unwrap().push((s.name, frames));
    Ok(out.join(" "))
}

fn film(s: &Scenario) -> Result<String, String> {
    let given = |i: usize, other: u32| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(other);
    let (from, step, count) = (given(3, s.from), given(4, 48).max(STEP_MS), given(5, 40));
    let (mut k, mut screen) = (Box::new(image::knob()), Screen::new());
    s.start(&mut k);
    let mut frames = vec![];
    play(s, |now, input| {
        input.iter().for_each(|i| k.shell.input(*i));
        native_frame(&mut k, s.clock(now), &mut screen);
        if now >= from + step * frames.len() as u32 && frames.len() < count as usize {
            frames.push(screen.clone());
        }
    });
    Screen::save_sheet(&frames, 8, "target/shots/film.png");
    Ok(format!("{} frames of {}", frames.len(), s.name))
}

fn check(s: &Scenario) -> Result<String, String> {
    let mut chip = Chip::start(s)?;
    let (mut partial, mut whole) = (Box::new(image::knob()), Box::new(image::knob()));
    let (mut on_chip, mut on_partial, mut on_whole) = (Screen::new(), Screen::new(), Screen::new());
    s.start(&mut partial);
    s.start(&mut whole);
    let mut wrong = None;
    let mut frames = 0;
    play(s, |now, input| {
        if wrong.is_some() {
            return;
        }
        for i in input {
            chip.input(*i);
            partial.shell.input(*i);
            whole.shell.input(*i);
        }
        whole.engine.invalidate();
        native_frame(&mut partial, s.clock(now), &mut on_partial);
        native_frame(&mut whole, s.clock(now), &mut on_whole);
        chip.frame(s.clock(now), Some(&mut on_chip));
        frames += 1;
        if let Some(d) = on_partial.differs(&on_whole) {
            wrong = Some(format!("at {now} ms, partial redraw differs from full: {d:x?}"));
        } else if let Some(d) = on_chip.differs(&on_partial) {
            wrong = Some(format!("at {now} ms, the chip differs from native: {d:x?}"));
        }
    });
    match wrong {
        Some(w) => Err(format!("{:<18} {w}", s.name)),
        None => Ok(format!("{:<18} {frames} frames identical", s.name)),
    }
}

fn perf(s: &Scenario) -> Result<String, String> {
    let mut chip = Chip::start(s)?;
    let mut times = Times::new();
    let mut slow = String::new();
    play(s, |now, input| {
        input.iter().for_each(|i| chip.input(*i));
        let f = chip.frame(s.clock(now), None);
        // The first frame paints the whole screen from cold caches.
        if now >= s.from {
            if times.add(f.us as f32, f.cpu_us as f32, f.pixels) {
                let view = View::ALL[chip.call("knob_view", &[]) as usize];
                let front = Module::ALL[chip.call("knob_front", &[]) as usize];
                slow += &format!(
                    "\n    at {now}: {:.1} ms, {:.1} of it cpu, {view:?}, {front:?}", f.us / 1000.0, f.cpu_us / 1000.0
                );
            }
        }
    });
    let mut line = String::new();
    times.row(s.name, &mut line).unwrap();
    // One that's a little late only has the next one start later. Nobody sees
    // that, unless there are many or a refresh is missed for it.
    if times.missed() > 0 || times.late() * 10 > times.count() { Err(line + &slow) } else { Ok(line + &slow) }
}

fn trace(s: &Scenario) -> Result<String, String> {
    let mut chip = Chip::start(s)?;
    let mut out = format!("{}\n   at     ms    cpu   wire  tiles  screen\n", s.name);
    play(s, |now, input| {
        input.iter().for_each(|i| chip.input(*i));
        let f = chip.frame(s.clock(now), None);
        if f.pixels > 0 {
            out += &format!(
                "{now:>5} {:>6.1} {:>6.1} {:>6.1} {:>6} {:>6.0}%\n", f.us / 1000.0, f.cpu_us / 1000.0,
                f.wire_us / 1000.0, f.tiles, f.pixels as f64 * 100.0 / (W * H) as f64
            );
        }
    });
    Ok(out)
}

fn profile(s: &Scenario) -> Result<String, String> {
    let time = |i: usize| std::env::args().nth(i).and_then(|a| a.parse().ok());
    let (from, to) = (time(3).unwrap_or(s.from), time(4).unwrap_or(s.ms));
    let mut chip = Chip::start(s)?;
    let mut frames = 0u64;
    play(s, |now, input| {
        input.iter().for_each(|i| chip.input(*i));
        if now > to {
            return;
        }
        if now >= from && frames == 0 {
            chip.start_profile();
        }
        let f = chip.frame(s.clock(now), None);
        if now >= from && f.pixels > 0 {
            frames += 1;
        }
    });
    std::fs::write("target/profile.txt", chip.places(frames.max(1))).map_err(|e| e.to_string())?;
    Ok(format!("{} ({frames} frames)\n{}", s.name, chip.profile(frames.max(1))))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("perf");
    if mode == "play" {
        if let Err(e) = play::play(&args[1..]) {
            eprintln!("{e}");
            std::process::exit(2);
        }
        return;
    }
    let run = match mode {
        "shots" => shots,
        "film" => film,
        "check" => check,
        "perf" => perf,
        "profile" => profile,
        "trace" => trace,
        _ => return eprintln!("usage: sim shots | film | check | perf | trace | profile [scenario]\n       sim play"),
    };
    let wanted = |s: &&Scenario| args.get(1).is_none_or(|a| if mode == "film" { s.name == a } else { s.name.contains(a.as_str()) });
    if matches!(mode, "shots" | "film") {
        std::fs::create_dir_all("target/shots").unwrap();
    }
    if mode == "perf" {
        println!("{HEAD}");
    }
    let storms: Vec<Scenario> = match args.get(1).and_then(|a| a.strip_prefix("storm")) {
        Some("") => (0..48).map(storm::storm).collect(),
        Some(n) => n.trim_start_matches('-').parse().map(storm::storm).into_iter().collect(),
        None => vec![],
    };
    let list: Vec<&Scenario> = SCENARIOS.iter().filter(wanted).chain(&storms).collect();
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2).max(1));
    let mut results: Vec<_> = thread::scope(|scope| {
        let work = || {
            let mut done = vec![];
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(s) = list.get(i) else { return done };
                let result = std::panic::catch_unwind(|| run(s));
                done.push((i, result.unwrap_or_else(|_| Err(format!("{:<18} panicked", s.name)))));
            }
        };
        // A `Knob` is 200 KB and is built on the stack first.
        let spawn = |_| thread::Builder::new().stack_size(32 << 20).spawn_scoped(scope, work).unwrap();
        let all: Vec<_> = (0..workers).map(spawn).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    results.sort_by_key(|r| r.0);
    if mode == "shots" {
        let mut sheet = std::mem::take(&mut *SHEET.lock().unwrap());
        sheet.sort_by_key(|(name, _)| list.iter().position(|s| s.name == *name));
        let frames: Vec<_> = sheet.into_iter().flat_map(|(_, frames)| frames).collect();
        Screen::save_sheet(&frames, 10, "target/shots/sheet.png");
    }
    let results: Vec<_> = results.into_iter().map(|r| r.1).collect();
    let failed = results.iter().filter(|r| r.is_err()).count();
    for r in &results {
        match r {
            Ok(line) => println!("{line}"),
            Err(line) => println!("{line}  <-- FAIL"),
        }
    }
    if failed > 0 {
        std::process::exit(1);
    }
}
