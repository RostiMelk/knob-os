//! What the assistant can do on the knob, all of it as if someone had tapped
//! there. So this runs where the interface does.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use shell::alarms::{Alarm, Days, MOST_ALARMS, next};
use shell::app::{Ability, Role, Tool};
use shell::{DAYS, Dim, Event, Order, Preferences, Shell, Sound, Source, State};

use super::names::pick;
use crate::json;
use crate::lights::Lamp;

/// What it has to know before anyone says a word.
#[derive(Clone, PartialEq, Debug)]
pub struct Brief {
    /// What it can do, as OpenAI wants to have it.
    pub tools: String,
    /// How things are.
    pub about: String,
    /// There's a speaker to answer on.
    pub aloud: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Errand {
    /// One of the tools in the apps' manifests, with what goes with it as JSON.
    Tool { name: String, with: String },
    /// Something that was found on the network, by its number.
    Play { id: u32, source: Source, title: String, by: String },
}

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// It's done, and this says so on the screen.
    Done(String),
    /// The assistant has to make something of this.
    Told(String),
}

use Outcome::{Done, Told};

/// One of the texts that go with a tool. It could also be a number.
pub fn part(with: &str, name: &str) -> String {
    let value = json::own(with, name).unwrap_or_default();
    json::plain(value).unwrap_or_else(|| value.into()).trim().into()
}

fn tool(t: &Tool) -> String {
    let each = |quote: fn(&(&str, &str)) -> String| t.parameters.iter().map(quote).collect::<Vec<_>>().join(",");
    format!(
        "{{\"type\":\"function\",\"name\":{},\"description\":{},\"parameters\":{{\"type\":\"object\",\"properties\":{{{}}},\"required\":[{}]}}}}",
        json::quoted(t.name),
        json::quoted(t.about),
        each(|(name, about)| format!("{}:{{\"type\":\"string\",\"description\":{}}}", json::quoted(name), json::quoted(about))),
        each(|(name, _)| json::quoted(name))
    )
}

/// `Lamp in Room`, or only `Room`.
fn lamp_names(lamps: &[Lamp]) -> Vec<String> {
    let mut room = "";
    let name = |l| {
        let Lamp { name, inside, .. }: &Lamp = l;
        if *inside {
            return format!("{name} in {room}");
        }
        room = name;
        name.clone()
    };
    lamps.iter().map(name).collect()
}

fn at(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

pub fn brief(shell: &Shell, lamps: &[Lamp]) -> Brief {
    let s = &shell.services;
    let p = &s.playback;
    let mut about = String::new();
    let mut say = |text: String| about = core::mem::take(&mut about) + &text + "\n";
    let list = |all: &mut dyn Iterator<Item = &str>| all.collect::<Vec<_>>().join("; ");
    if let Some(clock) = s.clock {
        let minute = (s.time().unwrap_or(0) / 60_000) as u16;
        let day = s.week().unwrap_or(0) / (24 * 60 * 60_000);
        say(format!("It's {} the {}., {}, in {}.", DAYS[day as usize % 7], clock.day, at(minute), s.system.place.as_str()));
    }
    if let Some(w) = s.weather {
        say(format!(
            "Outside right now: {:?}, {}°C, wind {} m/s. The next day from {} to {}°C.",
            w.sky, w.degrees, w.wind, w.low, w.high
        ));
    }
    let rooms = &p.rooms[..p.room_count];
    if s.has_rooms() {
        say(format!("Rooms with a speaker: {}.", list(&mut rooms.iter().map(|r| r.as_str()))));
        let on = rooms.iter().enumerate().filter(|(i, _)| p.group >> i & 1 == 1).map(|(_, r)| r.as_str());
        say(format!("Playing together: {}. The volume is {}%.", list(&mut { on }), p.volume));
        if let Some(home) = p.home.and_then(|i| rooms.get(i as usize)) {
            say(format!("The knob is in {}.", home.as_str()));
        }
        let state = match p.state {
            State::Stopped => "Nothing is on.".into(),
            state => format!("{} \"{}\" by \"{}\".", if state.is_on() { "On now:" } else { "Paused:" }, p.title.as_str(), p.by.as_str()),
        };
        say(state);
        say(format!("Radio stations: {}.", list(&mut s.stations.iter().map(|s| s.name))));
        say(format!("Sounds: {}.", list(&mut Sound::ALL.iter().map(|s| s.name()))));
    }
    if lamps.is_empty() {
        say("The knob can't switch any lights yet.".into());
    } else {
        let how = |(l, name): (&Lamp, String)| match l {
            Lamp { there: false, .. } => format!("{name} (no answer)"),
            Lamp { on: false, .. } => format!("{name} (off)"),
            Lamp { level: Some(level), .. } => format!("{name} ({level}%)"),
            _ => format!("{name} (on)"),
        };
        say(format!("Lights: {}.", lamps.iter().zip(lamp_names(lamps)).map(how).collect::<Vec<_>>().join("; ")));
    }
    if s.timer.left > 0 {
        say(format!("The timer has {} left.", long(s.timer.seconds_left())));
    }
    let alarms = s.preferences.alarms.iter().flatten().filter(|a| a.on);
    let alarms = alarms.map(|a| format!("{} {}", at(a.minute), a.days.name())).collect::<Vec<_>>();
    if !alarms.is_empty() && s.modules.acting_as(Role::Alarm).is_some() {
        say(format!("Alarms: {}.", alarms.join("; ")));
    }
    let tools = s.modules.iter().flat_map(|m| m.manifest().tools).map(tool).collect::<Vec<_>>();
    Brief { tools: format!("[{}]", tools.join(",")), about, aloud: s.modules.offers(Ability::Speakers) && p.home.is_some() }
}

/// `1 h 30 min`
fn long(seconds: u32) -> String {
    let parts = [(seconds / 3600, "h"), (seconds / 60 % 60, "min"), (seconds % 60, "s")];
    parts.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n} {unit}")).collect::<Vec<_>>().join(" ")
}

fn number(text: &str) -> Option<u32> {
    let n = text.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f32>().ok()?;
    (n >= 0.0).then_some(n as u32)
}

/// `7:30`, or only `7`.
fn minute(text: &str) -> Option<u16> {
    let (hour, minute) = text.split_once([':', '.']).unwrap_or((text, "0"));
    let (hour, minute) = (hour.trim().parse::<u16>().ok()?, minute.trim().parse::<u16>().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn days(text: &str) -> Days {
    let text = text.to_lowercase();
    let has = |word: &str| text.contains(word);
    match () {
        _ if has("weekday") => Days::WEEKDAYS,
        _ if has("weekend") => Days::WEEKENDS,
        _ if has("daily") || has("every") => Days::DAILY,
        _ => Days::from_bits(DAYS.iter().enumerate().map(|(i, day)| (has(&day.to_lowercase()) as u8) << i).sum()),
    }
}

fn play(shell: &mut Shell, source: Source, title: &str, by: &str, order: Order) -> Outcome {
    if let Some(why) = shell.services.silent() {
        return Told(why.into());
    }
    if matches!(source, Source::Spotify | Source::Podcast) {
        shell.services.queue.clear();
    }
    shell.event(Event::Track { source, title, by, art: None, state: State::Loading });
    shell.services.act(order);
    Done(format!("Playing {title}"))
}

fn unknown(what: &str) -> Outcome {
    Told(format!("There's no such {what}. Say which there are."))
}

pub fn run(shell: &mut Shell, lamps: &[Lamp], errand: &Errand) -> Outcome {
    let (name, with) = match errand {
        Errand::Tool { name, with } => (name.as_str(), with),
        Errand::Play { id, source, title, by } => return play(shell, *source, title, by, Order::PlayList(*id)),
    };
    let part = |name| part(with, name);
    let installed = shell.services.modules.iter().any(|m| m.manifest().tools.iter().any(|t| t.name == name));
    if !installed {
        return Told("The knob has no app for that.".into());
    }
    let s = &mut shell.services;
    match name {
        "play_station" => {
            let Some(i) = pick(&part("station"), s.stations.iter().map(|s| s.name)) else { return unknown("station") };
            let title = s.stations[i].name;
            play(shell, Source::Station(i), title, "", Order::PlayStation(i))
        }
        "play_sound" => {
            let Some(i) = pick(&part("sound"), Sound::ALL.iter().map(|s| s.name())) else { return unknown("sound") };
            let sound = Sound::ALL[i];
            let minutes = number(&part("minutes")).filter(|m| *m > 0).unwrap_or(60).min(8 * 60);
            match play(shell, Source::Sound(sound), sound.name(), "", Order::PlaySound { sound, minutes: minutes as u16 }) {
                Done(_) => Done(format!("{} for {}", sound.name(), long(minutes * 60))),
                told => told,
            }
        }
        "set_volume" | "group_rooms" | "pause" | "resume" | "skip" if !s.has_rooms() => Told(s.silent().unwrap_or("No speakers").into()),
        "set_volume" => {
            let Some(volume) = number(&part("percent")) else { return Told("How loud? It takes 0 to 100.".into()) };
            s.playback.volume = volume.min(100) as u8;
            s.act(Order::Volume(s.playback.volume));
            Done(format!("Volume {}%", s.playback.volume))
        }
        "group_rooms" => {
            let rooms = s.playback.rooms;
            let names = || rooms[..s.playback.room_count].iter().map(|r| r.as_str());
            let wanted = part("rooms");
            let mut group = 0;
            for one in wanted.split([',', ';']).filter(|one| !one.trim().is_empty()) {
                let Some(i) = pick(one, names()) else { return unknown("room") };
                group |= 1 << i;
            }
            if group == 0 {
                return unknown("room");
            }
            let on = names().enumerate().filter(|(i, _)| group >> i & 1 == 1).map(|(_, r)| r).collect::<Vec<_>>().join(", ");
            s.playback.group = group;
            s.act(Order::Group(group));
            Done(format!("Playing in {on}"))
        }
        "pause" if s.playback.state.is_on() => {
            s.toggle();
            Done("Paused".into())
        }
        "resume" if s.playback.state == State::Paused => {
            s.toggle();
            Done(format!("Playing {}", s.playback.title.as_str()))
        }
        "pause" | "resume" => Told("Nothing is playing or paused.".into()),
        "skip" if s.queue.of < 2 => Told("There's no other song lined up.".into()),
        "skip" => {
            let back = part("way").starts_with("prev");
            s.act(Order::Skip(if back { -1 } else { 1 }));
            Done(if back { "Previous song" } else { "Next song" }.into())
        }
        "set_timer" => {
            let Some(seconds) = number(&part("seconds")).filter(|s| (1..=24 * 3600).contains(s)) else {
                return Told("How long? It takes 1 second to 24 hours.".into());
            };
            shell.event(Event::SetTimer(seconds));
            Done(format!("Timer for {}", long(seconds)))
        }
        "cancel_timer" if s.timer.left == 0 => Told("No timer is running.".into()),
        "cancel_timer" => {
            s.timer.dismiss();
            Done("Timer off".into())
        }
        "set_alarm" => {
            let Some(minute) = minute(&part("time")) else { return Told("At what time?".into()) };
            let days = days(&part("days"));
            let mut set = s.preferences.alarms;
            // The one that rings then already, or a free place, or one that's off.
            let free = set.iter().position(|a| a.is_some_and(|a| a.minute == minute));
            let free = free.or(set.iter().position(Option::is_none)).or(set.iter().position(|a| a.is_some_and(|a| !a.on)));
            let Some(free) = free else { return Told(format!("There are {MOST_ALARMS} alarms already, and that's the most.")) };
            set[free] = Some(Alarm { minute, days, on: true });
            s.prefer(Preferences { alarms: set, ..s.preferences });
            let when = if days == Days::ONCE { String::new() } else { format!(", {}", days.name().to_lowercase()) };
            Done(format!("Alarm at {}{when}", at(minute)))
        }
        "cancel_alarm" => {
            let mut set = s.preferences.alarms;
            let Some(ms) = next(&set, s.week().unwrap_or(0)) else { return Told("No alarm is on.".into()) };
            let soonest = ((s.week().unwrap_or(0) + ms) / 60_000 % (24 * 60)) as u16;
            let minute = minute(&part("time")).unwrap_or(soonest);
            let Some(alarm) = set.iter_mut().flatten().find(|a| a.on && a.minute == minute) else { return unknown("alarm") };
            alarm.on = false;
            s.prefer(Preferences { alarms: set, ..s.preferences });
            Done(format!("Alarm at {} is off", at(minute)))
        }
        "set_lights" if lamps.is_empty() => Told("The knob knows no lights yet.".into()),
        "set_lights" => {
            let names = lamp_names(lamps);
            let how = part("how");
            let (dim, now) = match number(&how) {
                Some(0) => (Dim::To(0), "off".into()),
                Some(percent) => (Dim::To(percent.min(100) as u8), format!("{}%", percent.min(100))),
                None if how == "off" => (Dim::To(0), "off".into()),
                None => (Dim::On, String::from("on")),
            };
            let mut which = Vec::new();
            for one in part("lights").split([',', ';']).filter(|one| !one.trim().is_empty()) {
                let Some(i) = pick(one, names.iter().map(String::as_str)) else { return unknown("light") };
                which.push(i);
            }
            if which.is_empty() {
                return unknown("light");
            }
            which.iter().for_each(|i| s.act(shell::Action::Lamp(*i as u8, dim)));
            Done(format!("{}: {now}", which.iter().map(|i| names[*i].as_str()).collect::<Vec<_>>().join(", ")))
        }
        _ => Told(format!("{name} doesn't work yet.")),
    }
}
