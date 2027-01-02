//! My Knob: everything that's set on a phone, in one place on the knob's own
//! address. Codes on the knob lead here, or right to one part.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use core::net::Ipv4Addr;

use embassy_time::{Duration, Timer};
use shell::gfx::Code;
use shell::{Codes, Event, Module, Modules, Preferences, Watch};

use crate::departures::{self, Board};
use crate::lights::{self, Door};
use crate::link::{self, Change, Set, change, how_it_is_set, tell};
use crate::net::{Net, Whereabouts};
use crate::pages::{LIGHT, Reply, Request, face, html, icon, page};
use crate::update;
use crate::photo::{self, Kept, Studio};
use crate::place::{self, Town};
use crate::qr;
use crate::spotify::{self, Desk};

/// Where all of it is.
pub const PAGE: &str = "/";

#[derive(Clone, Copy)]
pub struct MyKnob<'a> {
    /// Nobody has to set up what they didn't choose.
    pub modules: Modules,
    /// The knob's on this network, which stays when its address changes.
    pub name: &'a str,
    pub spotify: &'a Desk,
    pub stops: &'a Board,
    pub lights: &'a Door,
    pub photo: &'a Studio,
    pub place: &'a Town,
}

/// Asked by phones to see if they can reach the knob.
const HERE: &str = "/here";

impl MyKnob<'_> {
    /// `us` is where that phone reached the knob.
    pub fn answer(&self, ask: &Request, us: Ipv4Addr) -> Reply {
        let lit = |page: Cow<str>| page.replace(LIGHT, &self.look(how_it_is_set().preferences.watch).1).into();
        match self.part(ask, us) {
            Reply::Page(page) => Reply::Page(lit(page)),
            Reply::Bad(page) => Reply::Bad(lit(page)),
            other => other,
        }
    }

    fn part(&self, ask: &Request, us: Ipv4Addr) -> Reply {
        match (ask.method, ask.path) {
            ("GET", PAGE) => Reply::Page(self.page()),
            ("POST", PAGE) => match self.wanted(ask.body) {
                Some(what) if change(what) => Reply::Json("{}".into()),
                _ => Reply::Bad("The knob doesn\u{2019}t support that setting.".into()),
            },
            // It is.
            ("GET", HERE) => Reply::Json("{}".into()),
            (_, update::PAGE) => update::answer(ask),
            (_, departures::PAGE) => self.stops.answer(ask),
            (_, lights::PAGE) => self.lights.answer(ask),
            ("GET", photo::PICTURE) => self.photo.picture(),
            (_, photo::PAGE) => self.photo.answer(ask),
            (_, place::PAGE) => self.place.answer(ask),
            _ => self.spotify.answer(ask, us),
        }
    }

    /// `rest=60`
    fn wanted(&self, body: &str) -> Option<Change> {
        let (name, value) = body.split_once('=')?;
        let number = value.parse::<u16>();
        match name {
            "light" => number.ok().filter(|v| (5..=100).contains(v)).map(|v| Change::Light(v as u8)),
            "calm" => number.ok().map(|v| Change::Calm(v == 1)),
            "updates" => number.ok().map(|v| Change::Updates(v == 1)),
            "watch" => self.watches().find(|w| w.name() == value).map(Change::Watch),
            "rest" => number.ok().filter(|v| Preferences::RESTS.contains(v)).map(Change::Rest),
            "room" => number.ok().map(|v| Change::Room(v as u8)),
            _ => None,
        }
    }

    /// The one for photos only once there's one.
    fn watches(&self) -> impl Iterator<Item = Watch> {
        Watch::ALL.into_iter().filter(|w| *w != Watch::Photo || self.photo.kept().is_some())
    }

    /// Where its picture is, and the color of its light.
    fn look(&self, watch: Watch) -> (String, String) {
        match (face(watch), self.photo.kept()) {
            (Some((at, light)), _) => (at.into(), light.into()),
            (None, Some(Kept { at, ink: [r, g, b], .. })) => (at, format!("oklch(from rgb({r},{g},{b}) .6 calc(c*3) h)")),
            (None, None) => Default::default(),
        }
    }

    fn page(&self) -> Cow<'static, str> {
        link::look_for_newer();
        let Set { preferences: now, rooms, home, wifi, latest, .. } = how_it_is_set();
        let options = |all: &mut dyn Iterator<Item = (String, String, bool)>| -> String {
            all.map(|(value, name, chosen)| format!("<option value=\"{value}\"{}>{}</option>", if chosen { " selected" } else { "" }, html(&name))).collect()
        };
        let kept = self.photo.kept();
        let watches: String = self
            .watches()
            .map(|w| {
                let ((at, light), name, chosen) = (self.look(w), w.name(), if w == now.watch { " checked" } else { "" });
                format!("<label style=\"--light:{light}\"><input type=\"radio\" name=\"watch\" value=\"{name}\"{chosen}><img src=\"{at}\" alt=\"\"><span>{name}</span></label>")
            })
            .collect();
        let (shows, _) = self.look(now.watch);
        let rests = options(&mut Preferences::RESTS.into_iter().map(|rest| {
            let name = match rest {
                0..60 => format!("{rest} seconds"),
                60 => "1 minute".into(),
                _ => format!("{} minutes", rest / 60),
            };
            (rest.to_string(), name, rest == now.rest)
        }));
        let nowhere = home.is_none().then(|| (String::new(), "Choose".into(), true));
        let each = rooms.iter().enumerate().map(|(i, name)| (i.to_string(), name.clone(), home == Some(i as u8)));
        let in_rooms = options(&mut nowhere.into_iter().chain(each));

        let or = |text: String, none: &str| -> String { if text.is_empty() { none.into() } else { text } };
        let apps: String = [
            (Module::Spotify, spotify::PAGE, or(self.spotify.names().join(", "), "Not signed in")),
            // It has the same people.
            (Module::Podcasts, spotify::PAGE, or(self.spotify.names().join(", "), "Not signed in")),
            (Module::Lights, lights::PAGE, or(self.lights.about(), "Not connected")),
            (Module::Departures, departures::PAGE, or(self.stops.names().join(", "), "No stops")),
        ]
        .into_iter()
        .filter(|(app, ..)| self.modules.has(*app) && (*app != Module::Podcasts || !self.modules.has(Module::Spotify)))
        .map(|(app, page, now)| {
            let about = app.manifest();
            format!(
                "<li><a class=\"row\" href=\"{page}\"><img src=\"{}\" alt=\"\"><span>{}</span><span class=\"now\">{}</span></a></li>",
                icon(app), about.name, html(&now)
            )
        })
        .collect();

        let software = match latest {
            Some(latest) if latest.version != shell::VERSION => format!("{} is ready", latest.version),
            _ => shell::VERSION.into(),
        };
        let hidden = |yes| if yes { "hidden" } else { "" };
        // What people typed comes last, so nothing in it is taken for a place to
        // fill in.
        page(
            &include_str!("../baked/my-knob.html")
                .replace("{name}", self.name)
                .replace("{software}", &software)
                .replace("{watches}", &watches)
                .replace("{rests}", &rests)
                .replace("{light}", &now.light.to_string())
                .replace("{calm}", if now.calm { "checked" } else { "" })
                .replace("{photo}", if now.watch == Watch::Photo { "photo" } else { "" })
                .replace("{low}", if kept.as_ref().is_some_and(|k| k.low) { "low" } else { "" })
                .replace("{ink}", &kept.as_ref().map_or(String::new(), |Kept { ink: [r, g, b], .. }| format!("rgb({r},{g},{b})")))
                .replace("{new}", if kept.is_some() { "New photo" } else { "Photo" })
                .replace("{face}", &shows)
                .replace("{speakers}", hidden(rooms.is_empty()))
                .replace("{apps}", hidden(apps.is_empty()))
                .replace("{owned}", &apps)
                .replace("{rooms}", &in_rooms)
                .replace("{place}", &html(&self.place.name()))
                .replace("{wifi}", &html(&wifi)),
        )
    }
}

/// Leads phones here, wherever the knob is.
pub async fn run(net: &impl Net) -> ! {
    let mut at = Whereabouts::default();
    loop {
        if let Some(us) = at.changed(net) {
            // Leaked, as the interface may keep it. It's rarely a new address.
            let to = |page| -> &'static Code { Box::leak(Box::new(qr::draw(&format!("http://{us}{page}")))) };
            tell(Event::Codes(Codes {
                all: to(PAGE),
                spotify: to(spotify::PAGE),
                stops: to(departures::PAGE),
                lamps: to(lights::PAGE),
                place: to(place::PAGE),
                photo: to(photo::PAGE),
            }))
            .await;
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}
