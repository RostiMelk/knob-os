//! What leaves from the stops they chose, from Entur, which has all of public
//! transport in Norway.
//!
//! A phone chooses the stops: a code on the knob leads it to `/stops`, and that
//! page looks them up by itself.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use shell::gfx::rgb;
use shell::{Event, MAX_LEAVING, MAX_NEXT, MAX_STOPS};

use crate::assistant::pick;
use crate::form::field;
use crate::link::{News, asked, tell};
use crate::memory::{pack, unpack};
use crate::net::{Ask, Net};
use crate::pages::{Reply, Request, html, searching};
use crate::{Key, Memory, json, qr};

pub const PAGE: &str = "/stops";
const DAY: u32 = 24 * 60 * 60_000;
const TIMETABLE: &str = "https://api.entur.io/journey-planner/v3/graphql";
/// They want to know which program is asking.
const WHO: (&str, &str) = ("ET-Client-Name", "knob-os");

#[derive(Clone, PartialEq, Debug)]
pub struct Stop {
    /// `NSR:StopPlace:58366`
    pub id: String,
    pub name: String,
}

/// `shell::Departure`
#[derive(Clone, PartialEq, Debug)]
pub struct Leaves {
    /// `tram`, `bus`, `metro`, `rail`, `water`
    pub by: String,
    pub line: String,
    pub to: String,
    pub color: u16,
    pub ink: u16,
    pub at: [Option<u32>; MAX_NEXT],
}

/// Where the phone's page and the timetable meet.
pub struct Board {
    stops: Mutex<CriticalSectionRawMutex, RefCell<Vec<Stop>>>,
    changed: Signal<CriticalSectionRawMutex, ()>,
}

impl Default for Board {
    fn default() -> Board {
        Board::new()
    }
}

impl Board {
    pub const fn new() -> Board {
        Board { stops: Mutex::new(RefCell::new(Vec::new())), changed: Signal::new() }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Vec<Stop>) -> R) -> R {
        self.stops.lock(|s| f(&mut s.borrow_mut()))
    }

    pub fn names(&self) -> Vec<String> {
        self.with(|all| all.iter().map(|s| s.name.clone()).collect())
    }

    /// What leaves next, for the assistant. With no such stop it's from all of
    /// them.
    pub async fn soon(&self, net: &impl Net, name: &str) -> String {
        let mut stops = self.with(|all| all.clone());
        if let Some(one) = pick(name, stops.iter().map(|s| s.name.as_str())) {
            stops = Vec::from([stops.swap_remove(one)]);
        }
        let mut told = Vec::new();
        for stop in &stops {
            told.push(match look(net, stop).await {
                Some(all) if all.is_empty() => format!("Nothing leaves from {} for hours.", stop.name),
                Some(all) => format!("From {}: {}.", stop.name, in_words(&all)),
                None => format!("The timetable doesn't answer for {}.", stop.name),
            });
        }
        if told.is_empty() { "They haven't chosen any stops yet.".into() } else { told.join("\n") }
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match (ask.method, ask.path) {
            ("GET", PAGE) => {
                let row = |s: &Stop| format!("<li><button name=\"remove\" value=\"{}\"><span>{}</span><b>Remove</b></button></li>", s.id, html(&s.name));
                let (rows, count) = self.with(|all| (all.iter().map(row).collect::<String>(), all.len()));
                let hidden = |yes| if yes { "hidden" } else { "" };
                Reply::Page(searching(
                    &include_str!("../pages/stops.html")
                        .replace("{stops}", &rows)
                        .replace("{none}", hidden(count == 0))
                        .replace("{full}", hidden(count == MAX_STOPS)),
                ))
            }
            ("POST", PAGE) => {
                let stop = field(ask.body, "id").zip(field(ask.body, "name"));
                if let Some(id) = field(ask.body, "remove") {
                    self.with(|all| all.retain(|s| s.id != id));
                } else if let Some((id, name)) = stop.filter(|(id, name)| is_stop(id) && !name.is_empty()) {
                    self.with(|all| {
                        if all.len() < MAX_STOPS && all.iter().all(|s| s.id != id) {
                            all.push(Stop { id, name: name.chars().filter(|c| !c.is_control()).take(40).collect() });
                        }
                    });
                }
                self.changed.signal(());
                Reply::See(PAGE.into())
            }
            _ => Reply::Unknown,
        }
    }
}

/// The soonest first.
fn in_words(all: &[Leaves]) -> String {
    let mut soon: Vec<_> = all.iter().filter_map(|l| Some((l.at[0]?, l))).collect();
    // Right after midnight comes after right before it.
    let last = soon.iter().map(|(at, _)| *at).max().unwrap_or(0);
    soon.sort_by_key(|(at, _)| if last - at > DAY / 2 { at + DAY } else { *at });
    let one = |(_, l): &(u32, &Leaves)| {
        let times = l.at.iter().flatten().map(|at| format!("{:02}:{:02}", at / 3_600_000, at / 60_000 % 60));
        format!("{} {} to {} at {}", l.by, l.line, l.to, times.collect::<Vec<_>>().join(", "))
    };
    soon.iter().map(one).collect::<Vec<_>>().join("; ")
}

fn is_stop(id: &str) -> bool {
    id.strip_prefix("NSR:StopPlace:").is_some_and(|n| (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The question, for one stop.
pub fn question(id: &str) -> String {
    format!(
        "{{\"query\":\"{{stopPlace(id:\\\"{id}\\\"){{estimatedCalls(numberOfDepartures:120,\
         numberOfDeparturesPerLineAndDestinationDisplay:{MAX_NEXT},timeRange:21600){{expectedDepartureTime cancellation \
         destinationDisplay{{frontText}} serviceJourney{{line{{publicCode transportMode presentation{{colour textColour}}}}}}}}}}}}\"}}"
    )
}

/// One of each line and where it goes, by the line's number. The app puts the
/// soonest first, and keeps this order for those that leave at the same time.
pub fn parse(answer: &str) -> Option<Vec<Leaves>> {
    let mut all = Vec::<Leaves>::new();
    for call in json::items(json::inside(answer, "estimatedCalls")?) {
        let line = json::text(call, "publicCode").unwrap_or_default();
        let to = json::text(call, "frontText").unwrap_or_default();
        let Some(at) = json::text(call, "expectedDepartureTime").and_then(|t| time(&t)) else { continue };
        if json::value(call, "cancellation").is_some_and(|v| v.starts_with("true")) || to.is_empty() {
            continue;
        }
        // The soonest come first.
        if let Some(l) = all.iter_mut().find(|l| l.line == line && l.to == to) {
            if let Some(free) = l.at.iter_mut().find(|t| t.is_none()) {
                *free = Some(at);
            }
        } else if all.len() < MAX_LEAVING {
            let color = |name| json::text(call, name).and_then(|c| u32::from_str_radix(&c, 16).ok()).map(rgb);
            let (color, ink) = color("colour").zip(color("textColour")).unwrap_or((rgb(0x48484a), rgb(0xffffff)));
            let mut times = [None; MAX_NEXT];
            times[0] = Some(at);
            let by = json::text(call, "transportMode").unwrap_or_default();
            all.push(Leaves { by, line, to, color, ink, at: times });
        }
    }
    all.sort_by(|a, b| number(&a.line).cmp(&number(&b.line)).then_with(|| a.to.cmp(&b.to)));
    Some(all)
}

/// `9` comes before `10`, and `FB5` after both.
fn number(line: &str) -> (u32, &str) {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (line[..digits].parse().unwrap_or(u32::MAX), &line[digits..])
}

/// Milliseconds since midnight, from `2026-12-30T18:48:31+01:00`.
fn time(text: &str) -> Option<u32> {
    let mut parts = text.split_once('T')?.1.get(..8)?.split(':').map(|n| n.parse::<u32>().ok());
    let (hour, minute, second) = (parts.next()??, parts.next()??, parts.next()??);
    Some(((hour * 60 + minute) * 60 + second) * 1000)
}

async fn look(net: &impl Net, stop: &Stop) -> Option<Vec<Leaves>> {
    let body = question(&stop.id);
    let ask = Ask {
        method: "POST",
        headers: &[WHO, ("Content-Type", "application/json")],
        body: body.as_bytes(),
        wait: Duration::from_secs(12),
        ..Ask::get(TIMETABLE)
    };
    let answer = net.fetch(&ask).await.ok().filter(|a| a.ok())?;
    parse(answer.text())
}

async fn tell_stops(board: &Board) {
    tell(News::Stops(board.with(|all| all.iter().map(|s| s.name.clone()).collect()))).await;
}

/// Looks things up whenever someone looks at the knob, and not otherwise.
pub async fn run(net: &impl Net, memory: impl Memory, board: &Board) -> ! {
    let known = unpack(&memory.get(Key::Stops).unwrap_or_default());
    board.with(|all| *all = known.into_iter().map(|[id, name]| Stop { id, name }).collect());
    tell_stops(board).await;
    let mut lead = qr::Lead::new(PAGE);
    loop {
        if let Some(code) = lead.new_one(net) {
            tell(Event::StopsAt(code)).await;
        }
        match select3(asked(), board.changed.wait(), Timer::after(Duration::from_secs(5))).await {
            Either3::First(which) => {
                let Some(stop) = board.with(|all| all.get(which as usize).cloned()) else { continue };
                tell(News::Leaving(which, look(net, &stop).await)).await;
            }
            Either3::Second(()) => {
                memory.set(Key::Stops, &pack(board.with(|all| all.clone()).into_iter().map(|s| [s.id, s.name])));
                tell_stops(board).await;
            }
            Either3::Third(()) => {}
        }
    }
}
