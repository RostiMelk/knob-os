//! An app is a folder in `apps/`:
//!
//! - `app.toml`: this manifest
//! - `icon.svg`: square and opaque; everything cuts it to a disc
//! - `app.rs`: a `pub struct AppMain` that implements `App`, unless the app
//!   has no screen
//!
//! The build reads the manifests to make the launcher, the installer page and
//! the list of things the assistant can do. Nothing else has to be edited to
//! add an app.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The folder's name. It's what gets stored on a knob, so it can't change.
    #[serde(skip_deserializing)]
    pub id: String,
    pub name: String,
    /// Under the name in the launcher, when the app has nothing to report.
    pub tagline: String,
    /// On the installer page, where one line has space for about 40 characters.
    pub about: String,
    /// As in `#2b93ff`. Of its icon, and a little of what's behind it.
    pub color: String,
    /// What it stands under there. Only an app that can be left out has one.
    #[serde(default)]
    pub group: Option<Group>,
    /// Lower comes first in the launcher.
    #[serde(default = "last")]
    pub order: u32,
    /// Part of the OS; can't be left out.
    #[serde(default)]
    pub system: bool,
    /// It only pretends so far, so it's in the simulator and on the page but
    /// not on knobs.
    #[serde(default)]
    pub pretends: bool,
    /// Only some people have a use for it. The page shows it to those whose link
    /// asks for it, and it's off unless someone chose it.
    #[serde(default)]
    pub unlisted: bool,
    /// Without one it isn't in the launcher: it only gives other apps something.
    #[serde(default = "yes")]
    pub screen: bool,
    /// What other apps can count on when this one is installed.
    #[serde(default)]
    pub gives: Vec<Ability>,
    /// What some other installed app has to give for this one to work.
    #[serde(default)]
    pub needs: Vec<Ability>,
    /// Comes to the front when this starts playing, also when it wasn't started
    /// here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shows: Option<Shows>,
    /// What it is to the rest of the interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// What the installer page asks for.
    #[serde(default)]
    pub settings: Vec<Setting>,
    /// The app whose settings it goes by, too. They're only asked for once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares: Option<String>,
    /// What the assistant may do with this app.
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(skip)]
    pub folder: PathBuf,
    #[serde(skip)]
    text: String,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    Listen,
    Time,
    /// The home and what's outside it.
    Around,
    Play,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Ability {
    /// Plays what it's told to, and has a volume to turn.
    Speakers,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Shows {
    Stations,
    Spotify,
    Podcasts,
    Sounds,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Where someone sets the timer, and sees how far it is. A swipe down lays it
    /// over any other app.
    Timer,
    /// Where someone sets alarms. Without it none of them rings.
    Alarm,
    /// Opens when someone holds the screen for a moment, wherever they are.
    Assistant,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    Network,
    Microphone,
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// The page saves the answer for the knob as `app.key`. `TYPED` in
    /// `crates/knob/src/store.rs` says what becomes of it there.
    pub key: String,
    pub label: String,
    pub kind: SettingKind,
    #[serde(default)]
    pub help: String,
    /// Shown in the field while it's empty.
    #[serde(default)]
    pub example: String,
    /// How many characters it has, if that never varies.
    #[serde(default)]
    pub length: Option<usize>,
    /// How to get one. A web address becomes a link, and `this` something to copy.
    #[serde(default)]
    pub steps: Vec<String>,
    /// Can wait: the knob asks for it once it's needed.
    #[serde(default)]
    pub optional: bool,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum SettingKind {
    Text,
    /// Never shown again once saved.
    Secret,
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub about: String,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
}

fn yes() -> bool {
    true
}

fn last() -> u32 {
    1000
}

/// Every app, in launcher order. The error names the file and what's wrong.
pub fn load(apps: &Path) -> Result<Vec<Manifest>, String> {
    let mut all = vec![];
    let entries = fs::read_dir(apps).map_err(|e| format!("{}: {e}", apps.display()))?;
    for folder in entries.map(|e| e.unwrap().path()).filter(|p| p.is_dir()) {
        let file = folder.join("app.toml");
        let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
        let text = fs::read_to_string(&file).map_err(|e| wrong(&e))?;
        let mut m: Manifest = toml::from_str(&text).map_err(|e| wrong(&e))?;
        m.id = folder.file_name().unwrap().to_string_lossy().into_owned();
        (m.folder, m.text) = (folder.clone(), text);
        m.check().map_err(|e| wrong(&e))?;
        all.push(m);
    }
    all.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));

    let mut tools: Vec<_> = all.iter().flat_map(|m| &m.tools).map(|t| &t.name).collect();
    tools.sort();
    if let Some(w) = tools.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("two apps have a tool called {}", w[0]));
    }
    for m in &all {
        if let Some(id) = m.shares.as_ref().filter(|id| !all.iter().any(|o| o.id == **id)) {
            return Err(format!("{} shares settings with {id}, which isn't there", m.id));
        }
        if let Some(a) = m.needs.iter().find(|a| !all.iter().any(|o| o.gives.contains(a))) {
            return Err(format!("{} needs {a:?}, which no app gives", m.id));
        }
    }
    for (i, m) in all.iter().enumerate() {
        if all[..i].iter().any(|o| m.shows.is_some() && o.shows == m.shows || m.role.is_some() && o.role == m.role) {
            return Err(format!("{} wants what another app already has: {:?} {:?}", m.id, m.shows, m.role));
        }
    }
    if !all.iter().any(|m| m.system && m.screen) {
        return Err("no app with a screen is marked system = true".into());
    }
    if all.len() > 32 {
        return Err("at most 32 apps fit in the installed set".into());
    }
    Ok(all)
}

/// All of the manifests as they're written, to see whether something was made
/// from these.
pub fn texts(all: &[Manifest]) -> String {
    all.iter().map(|m| format!("# {}\n{}\n", m.id, m.text)).collect()
}

impl Manifest {
    fn check(&self) -> Result<(), String> {
        let word = |s: &str| {
            s.starts_with(|c: char| c.is_ascii_lowercase())
                && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        };
        if !word(&self.id) {
            return Err("the folder name has to be lowercase letters, digits and _".into());
        }
        // These widths are what fits between the launcher's icons.
        if self.name.is_empty() || self.name.chars().count() > 12 {
            return Err("name has to be 1 to 12 characters".into());
        }
        if self.tagline.is_empty() || self.tagline.chars().count() > 16 {
            return Err("tagline has to be 1 to 16 characters".into());
        }
        if self.rgb().is_none() {
            return Err("color has to be like #2b93ff".into());
        }
        if self.group.is_none() != self.system {
            return Err("needs either a group or system = true".into());
        }
        for file in ["icon.svg", "app.rs"] {
            if (self.screen || file != "app.rs") && !self.folder.join(file).is_file() {
                return Err(format!("{file} is missing from the folder"));
            }
        }
        if let Some(bad) = self.tools.iter().map(|t| &t.name).chain(self.settings.iter().map(|s| &s.key)).find(|n| !word(n)) {
            return Err(format!("{bad} has to be lowercase letters, digits and _"));
        }
        Ok(())
    }

    /// Its color, as `0xRRGGBB`.
    pub fn rgb(&self) -> Option<u32> {
        let digits = self.color.strip_prefix('#').filter(|d| d.len() == 6)?;
        u32::from_str_radix(digits, 16).ok()
    }

    /// `radio` becomes `Radio`, for the generated code.
    pub fn ident(&self) -> String {
        self.id.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect()
    }
}
