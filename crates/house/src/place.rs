//! Where the knob is, for the weather and the clock.
//!
//! A phone says so: it knows its own time zone, which is named after a city, and
//! on `/place` someone can choose another town. That page looks it up by itself.

use alloc::format;
use alloc::string::{String, ToString};
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use shell::of_sky;

use crate::form::field;
use crate::link::how_it_is_set;
use crate::memory::{pack, unpack};
use crate::pages::{Reply, Request, html, searching};
use crate::zone::{self, Zone};
use crate::{Key, Memory};

pub const PAGE: &str = "/place";

#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub name: String,
    /// `Europe/Oslo`
    zone: String,
    /// Degrees north and east.
    pub at: (f32, f32),
}

impl Place {
    fn new(name: &str, zone: String, north: &str, east: &str) -> Option<Place> {
        let within = |v: &str, most: f32| v.parse().ok().filter(|v: &f32| v.abs() <= most);
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        zone::find(&zone).filter(|_| !name.trim().is_empty())?;
        Some(Place { name, zone, at: (within(north, 90.0)?, within(east, 180.0)?) })
    }

    /// The town they chose. A phone may have said since then that it's in
    /// another zone, and then it's the city that one is named after.
    pub fn read(memory: &impl Memory) -> Place {
        let zone = memory.get(Key::Zone).filter(|z| zone::find(z).is_some()).unwrap_or_else(|| zone::HOME.into());
        let chosen = unpack(&memory.get(Key::Place).unwrap_or_default()).into_iter().next();
        let chosen = chosen.filter(|[of, _, _, _]| *of == zone).and_then(|[of, name, north, east]| Place::new(&name, of, &north, &east));
        chosen.unwrap_or_else(|| {
            let city = zone.rsplit('/').next().unwrap_or_default().replace('_', " ");
            let at = zone::find(&zone).map_or((0.0, 0.0), |z| z.place);
            Place { name: city, zone, at }
        })
    }

    pub fn save(&self, memory: &impl Memory) {
        let (north, east) = self.at;
        memory.set(Key::Place, &pack([[self.zone.clone(), self.name.clone(), north.to_string(), east.to_string()]]));
        memory.set(Key::Zone, &self.zone);
    }

    pub fn zone(&self) -> Zone {
        zone::find(&self.zone).or_else(|| zone::find(zone::HOME)).expect("it's in the list")
    }
}

/// Where phones say it.
pub struct Town {
    /// Its name, and its zone.
    at: Mutex<CriticalSectionRawMutex, RefCell<[String; 2]>>,
    moved: Signal<CriticalSectionRawMutex, Place>,
    /// What the weather is going to be like there.
    ahead: Mutex<CriticalSectionRawMutex, RefCell<String>>,
}

impl Default for Town {
    fn default() -> Town {
        Town::new()
    }
}

impl Town {
    pub const fn new() -> Town {
        Town { at: Mutex::new(RefCell::new([const { String::new() }; 2])), moved: Signal::new(), ahead: Mutex::new(RefCell::new(String::new())) }
    }

    /// What the page says it is now.
    pub fn show(&self, place: &Place) {
        self.at.lock(|at| *at.borrow_mut() = [place.name.clone(), place.zone.clone()]);
    }

    pub fn name(&self) -> String {
        self.at.lock(|at| at.borrow()[0].clone())
    }

    pub fn expect(&self, ahead: String) {
        self.ahead.lock(|a| *a.borrow_mut() = ahead);
    }

    pub fn ahead(&self) -> String {
        self.ahead.lock(|a| a.borrow().clone())
    }

    pub async fn moved(&self) -> Place {
        self.moved.wait().await
    }

    pub fn answer(&self, ask: &Request) -> Reply {
        match ask.method {
            "GET" => {
                let [name, zone] = self.at.lock(|at| at.borrow().clone());
                let sky = how_it_is_set().weather.map_or(String::new(), |w| format!("{}, {}°", of_sky(w.sky, w.night).1, w.degrees));
                let page = include_str!("../pages/place.html").replace("{zone}", &zone).replace("{sky}", &sky).replace("{name}", &html(&name));
                Reply::Page(searching(&page))
            }
            "POST" => {
                let get = |name| field(ask.body, name).unwrap_or_default();
                match Place::new(&get("name"), get("zone"), &get("north"), &get("east")) {
                    Some(place) => {
                        self.show(&place);
                        self.moved.signal(place);
                        Reply::See(PAGE.into())
                    }
                    None => Reply::Bad("The knob doesn\u{2019}t know what time it is there.".into()),
                }
            }
            _ => Reply::Unknown,
        }
    }
}
