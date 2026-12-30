//! Uses the knob by hand, one line at a time, and gives back what it showed.

use demo::Data;
use image::Knob;
use shell::{Input, Modules};

use crate::{STEP_MS, Screen, native_frame};

pub const HELP: &str = "\
sim play <folder> <steps...>

Starts a fresh knob, does the steps, and saves pictures to the folder. The same
steps always give the same result, so to go on, run it again with more of them.

  turn 3          three clicks clockwise; negative is the other way
  turn 1x5        five separate clicks, 80 ms apart
  tap             in the middle, or `tap 180,300` for a place (0,0 is top left, 359,359 bottom right)
  hold 700        a finger stays in the middle for this many ms, then lifts
  down 180,180    puts a finger down and leaves it there
  move 180,60     slides it there in 150 ms, or `move 180,60,400` in 400
  up              lifts it
  swipe up        also down, left and right
  wait 500        lets time pass, in ms
  shot            saves what the screen shows now
  film 400        saves every frame of the next 400 ms side by side

And before any of those, how it starts:

  home crowded    long names and many rooms; also `empty`, `new` and `stranger`
  apps radio,timer      what's installed (Settings always is)

Every step but `down` is followed by 32 ms, so add `wait` to see it settle.
Example: sim play /tmp/me shot turn 2 wait 400 shot tap wait 1500 shot";

struct Player {
    knob: Box<Knob>,
    screen: Screen,
    now: u32,
    finger: (i32, i32),
    folder: String,
    saved: u32,
}

impl Player {
    fn run(&mut self, ms: u32, mut each: impl FnMut(&Screen)) {
        for _ in 0..ms.div_ceil(STEP_MS) {
            native_frame(&mut self.knob, self.now, &mut self.screen);
            self.now += STEP_MS;
            each(&self.screen);
        }
    }

    fn wait(&mut self, ms: u32) {
        self.run(ms, |_| {});
    }

    fn down(&mut self, at: (i32, i32)) {
        self.finger = at;
        self.knob.shell.input(Input::Down { x: at.0, y: at.1 });
        self.wait(STEP_MS);
    }

    fn slide(&mut self, to: (i32, i32), ms: u32) {
        let from = self.finger;
        let steps = (ms / STEP_MS).max(1) as i32;
        for i in 1..=steps {
            self.finger = (from.0 + (to.0 - from.0) * i / steps, from.1 + (to.1 - from.1) * i / steps);
            self.knob.shell.input(Input::Move { x: self.finger.0, y: self.finger.1 });
            self.wait(STEP_MS);
        }
    }

    fn up(&mut self) {
        self.knob.shell.input(Input::Up);
    }

    fn path(&mut self, kind: &str) -> String {
        self.saved += 1;
        format!("{}/{:02}-{kind}-{}ms.png", self.folder, self.saved, self.now)
    }
}

pub fn play(args: &[String]) -> Result<(), String> {
    let [folder, steps @ ..] = args else { return Err(HELP.into()) };
    std::fs::create_dir_all(folder).map_err(|e| format!("{folder}: {e}"))?;
    let mut p = Player {
        knob: Box::new(image::knob()),
        screen: Screen::new(),
        now: 0,
        finger: (180, 180),
        folder: folder.clone(),
        saved: 0,
    };
    let words: Vec<&str> = steps.iter().flat_map(|s| s.split_whitespace()).collect();
    let (mut data, mut apps, mut i) = (Data::Normal, Modules::ALL, 0);
    while let Some((&how, &what)) = words.get(i).zip(words.get(i + 1)) {
        match how {
            "home" => {
                let named = |d: &Data| format!("{d:?}").eq_ignore_ascii_case(what);
                data = Data::ALL.into_iter().find(named).ok_or(format!("there's no `{what}` home\n\n{HELP}"))?;
            }
            "apps" => apps = Modules::from_ids(what),
            _ => break,
        }
        i += 2;
    }
    p.knob.host.start(&mut p.knob.shell, data, apps, false, apps.first());
    p.wait(400);
    while let Some(&word) = words.get(i) {
        i += 1;
        // Only what belongs to this step: the next word may be another step.
        let next = words.get(i).copied();
        let wrong = |what: &str| format!("`{word}` needs {what}\n\n{HELP}");
        let place = |w: Option<&str>| -> Option<Vec<i32>> { w?.split(',').map(|n| n.parse().ok()).collect() };
        match word {
            "turn" => {
                let w = next.ok_or(wrong("a number"))?;
                let (by, times) = w.split_once('x').unwrap_or((w, "1"));
                let (Ok(by), Ok(times)) = (by.parse(), times.parse::<u32>()) else { return Err(wrong("a number")) };
                for k in 0..times {
                    if k > 0 {
                        p.wait(80);
                    }
                    p.knob.shell.input(Input::Turn(by));
                }
                i += 1;
            }
            "tap" => {
                let at = place(next).filter(|v| v.len() == 2);
                i += at.is_some() as usize;
                p.down(at.map_or((180, 180), |v| (v[0], v[1])));
                p.wait(64);
                p.up();
            }
            "hold" | "wait" | "film" => {
                let ms = next.and_then(|w| w.parse().ok()).ok_or(wrong("a time in ms"))?;
                i += 1;
                if word == "hold" {
                    p.down((180, 180));
                    p.wait(ms);
                    p.up();
                } else if word == "wait" {
                    p.wait(ms);
                } else {
                    let mut frames = vec![];
                    p.run(ms, |s| frames.push(s.clone()));
                    let path = p.path("film");
                    Screen::save_sheet(&frames, 6, &path);
                    println!("{path}  ({} frames, 16 ms apart, left to right, 6 to a row)", frames.len());
                    continue;
                }
            }
            "down" | "move" => {
                let at = place(next).filter(|v| v.len() == 2 || word == "move" && v.len() == 3);
                let at = at.ok_or(wrong("a place like 180,180"))?;
                i += 1;
                if word == "down" {
                    p.down((at[0], at[1]));
                    continue;
                }
                p.slide((at[0], at[1]), at.get(2).map_or(150, |ms| *ms as u32));
            }
            "up" => p.up(),
            "swipe" => {
                let (dx, dy) = match next {
                    Some("up") => (0, -80),
                    Some("down") => (0, 80),
                    Some("left") => (-80, 0),
                    Some("right") => (80, 0),
                    _ => return Err(wrong("up, down, left or right")),
                };
                i += 1;
                p.down((180 - dx / 2, 180 - dy / 2));
                p.slide((180 + dx / 2, 180 + dy / 2), 160);
                p.up();
            }
            "shot" => {
                let path = p.path("shot");
                p.screen.save(&path);
                println!("{path}");
                continue;
            }
            _ => return Err(format!("no step called `{word}`\n\n{HELP}")),
        }
        p.wait(32);
    }
    Ok(())
}
