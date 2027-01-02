//! Newer versions of all of this. They come from the page that installs it, and
//! nothing is installed unasked. The flash has room for two, so the one they
//! have stays until the next has shown that it works.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::Ordering;

use ed25519_compact::{PublicKey, Signature};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use sha2::{Digest, Sha256};
use shell::{Event, Power, Setback, VERSION};

use crate::link::{self, Change, Latest, News, Want, change, how_it_is_set, tell, Set};
use crate::net::{Ask, Net, piecemeal};
use crate::pages::{Reply, Request, html, part};
use crate::{Key, Memory};

/// Another place, to try a version before it's out.
const HOME: &str = match option_env!("KNOB_UPDATES") {
    Some(place) => place,
    None => "https://rostimelk.github.io/knob-os/firmware/",
};
/// `sign-update.sh` has the other half of this key. Only what that signed gets
/// installed, wherever it's from.
pub const MAKER: [u8; 32] = [
    0x6d, 0xf9, 0x77, 0xe9, 0xc7, 0xbf, 0x56, 0x5e, 0x5e, 0x5d, 0xb2, 0xcb, 0xf9, 0x25, 0x2b, 0x87, //
    0x14, 0xed, 0x0b, 0xe7, 0x6c, 0x69, 0x9d, 0x70, 0x78, 0x7a, 0xd2, 0x7e, 0x45, 0x54, 0x23, 0xbb,
];

/// Where phones read about them.
pub const PAGE: &str = "/software";
/// All there is to read about them.
const RELEASES: &str = "https://github.com/RostiMelk/knob-os/releases";

/// How long it leaves everything else to come up first.
const SETTLED: Duration = Duration::from_secs(20);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Until the next try.
const WHILE: Duration = Duration::from_secs(10 * 60);
/// How old an answer still does for whoever opens the settings.
const JUST: Duration = Duration::from_secs(30);
/// While it's on trial.
const SOON: Duration = Duration::from_secs(5);
/// Of the flash, as much as gets wiped at once.
pub const BLOCK: usize = 64 * 1024;

/// Where the next version goes, while this one runs.
pub trait Spare {
    /// This version is new, and the last one comes back at the next start unless
    /// it says that it's fine.
    fn on_trial(&self) -> bool;

    fn keep(&self);

    /// Puts a block there, and makes sure of it. Nothing else runs while that's
    /// wiped.
    fn write(&self, at: usize, some: &[u8]) -> bool;

    /// It's all there, and starts next, on trial.
    fn choose(&self) -> bool;

    fn restart(&self);
}

/// What's published, in a few lines and then the signature over them:
///
/// ```text
/// version=0.2.0
/// size=3280128
/// sha256=…
/// note=Something new
/// note=And something else
/// past=0.1.0 What that one brought
/// signature=…
/// ```
#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub latest: Latest,
    size: usize,
    sum: [u8; 32],
}

fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    let digits = text.trim().as_bytes().as_chunks::<2>();
    if digits.0.len() != N || !digits.1.is_empty() {
        return None;
    }
    for (byte, two) in bytes.iter_mut().zip(digits.0) {
        *byte = u8::from_str_radix(core::str::from_utf8(two).ok()?, 16).ok()?;
    }
    Some(bytes)
}

fn number(version: &str) -> Option<[u16; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

impl Release {
    /// Nothing if it isn't from that maker.
    pub fn read(text: &str, maker: &PublicKey) -> Option<Release> {
        let (about, signature) = text.rsplit_once("signature=")?;
        maker.verify(about, &Signature::new(hex(signature)?)).ok()?;
        let all = |name: &'static str| about.lines().filter_map(|l| l.split_once('=')).filter(move |(n, _)| *n == name).map(|(_, value)| value);
        let get = |name| all(name).next();
        let mut skipped: Vec<(String, Vec<String>)> = Vec::new();
        for (version, note) in all("past").filter_map(|past| past.split_once(' ')) {
            match skipped.last_mut().filter(|(last, _)| last == version) {
                Some((_, notes)) => notes.push(note.into()),
                None => skipped.push((version.into(), vec![note.into()])),
            }
        }
        let latest = Latest { version: get("version")?.into(), notes: all("note").map(String::from).collect(), skipped };
        Some(Release { latest, size: get("size")?.parse().ok()?, sum: hex(get("sha256")?)? })
    }

    /// Compared to the one that runs.
    fn age(&self) -> Option<Ordering> {
        Some(number(&self.latest.version)?.cmp(&number(VERSION)?))
    }
}

/// What the latest one brings, and a way to it.
pub fn answer(ask: &Request) -> Reply {
    let Set { latest, progress, preferences, power, .. } = how_it_is_set();
    let short = !power.is_enough();
    if ask.method == "POST" {
        if short {
            return Reply::Bad("Charge the knob to update.".into());
        }
        let done = latest.is_some_and(|l| l.version != VERSION) && change(Change::Update);
        return if done { Reply::Json("{}".into()) } else { Reply::Bad("There\u{2019}s no update to install.".into()) };
    }
    let newer = latest.as_ref().is_some_and(|l| l.version != VERSION);
    if ask.query == "so-far" {
        let part = progress.map_or("null".into(), |p| format!("{p}"));
        let newer = latest.filter(|_| newer).map_or("false".into(), |l| format!("\"{}\"", l.version));
        return Reply::Json(format!("{{\"part\":{part},\"newer\":{newer},\"short\":{short}}}"));
    }
    link::look_for_newer();
    let known = latest.is_some();
    let Latest { version, notes, skipped } = latest.unwrap_or_else(|| Latest { version: VERSION.into(), notes: Vec::new(), skipped: Vec::new() });
    let about = match newer {
        true if short => format!("Charge the knob to at least {}% to update.", Power::ENOUGH),
        true => format!("You have version {VERSION}."),
        false => "The knob checks for updates every day.".into(),
    };
    let list = |notes: &[String]| -> String { notes.iter().map(|note| format!("<li>{}</li>", html(note))).collect() };
    let older: String = skipped.iter().map(|(version, notes)| format!("<h2>New in {}</h2><ul class=\"rows notes\">{}</ul>", html(version), list(notes))).collect();
    let more = if skipped.is_empty() { format!("{RELEASES}/tag/v{version}") } else { RELEASES.into() };
    let hidden = |yes| if yes { "hidden" } else { "" };
    let page = include_str!("../pages/software.html")
        .replace("{version}", &version)
        .replace("{state}", if newer { "is ready" } else if known { "is the latest" } else { "is installed" })
        .replace("{part}", if newer { "0" } else { "100" })
        .replace("{busy}", if progress.is_some() { "true" } else { "false" })
        .replace("{about}", &about)
        .replace("{auto}", if preferences.updates { "checked" } else { "" })
        .replace("{newer}", hidden(!newer))
        .replace("{short}", if short { "disabled" } else { "" })
        .replace("{any}", hidden(notes.is_empty()))
        .replace("{release}", &more)
        .replace("{notes}", &list(&notes))
        .replace("{older}", &older);
    Reply::Page(part(&page))
}

/// It doesn't matter if one of these gets lost.
fn progress(percent: usize) {
    link::mention(Event::Updating(percent as u8));
}

pub struct Updates<'a, N, M, S> {
    net: &'a N,
    memory: &'a M,
    spare: &'a S,
    maker: PublicKey,
    /// What there is to install.
    next: Option<Release>,
}

impl<'a, N: Net, M: Memory, S: Spare> Updates<'a, N, M, S> {
    pub fn new(net: &'a N, memory: &'a M, spare: &'a S, maker: [u8; 32]) -> Self {
        Updates { net, memory, spare, maker: PublicKey::new(maker), next: None }
    }

    /// Whether it could find out what the latest version is.
    pub async fn look(&mut self) -> bool {
        let Ok(answer) = self.net.fetch(&Ask::get(&format!("{HOME}latest.txt"))).await else { return false };
        let Some(latest) = Release::read(answer.text(), &self.maker).filter(|_| answer.ok()) else {
            log::warn!("can't make sense of the latest version: {}", answer.status);
            return false;
        };
        log::info!("the latest version is {}", latest.latest.version);
        if self.spare.on_trial() {
            // It's online and can get the next one. The interface runs as well
            // if it has heard all there was to say.
            link::heard().await;
            self.spare.keep();
            self.memory.set(Key::Alone, "");
        }
        let age = latest.age();
        if matches!(age, Some(Ordering::Greater | Ordering::Equal)) {
            // Once it's installed, that's since the one they had.
            let had = if age == Some(Ordering::Equal) { self.memory.get(Key::Before) } else { Some(VERSION.into()) };
            let had = had.and_then(|version| number(&version));
            let mut latest = latest.latest.clone();
            latest.skipped.retain(|(version, _)| had.is_some_and(|had| number(version).is_some_and(|version| version > had)));
            tell(News::Latest(latest)).await;
        }
        self.next = Some(latest).filter(|_| age == Some(Ordering::Greater));
        if let Some(next) = &self.next
            && self.memory.get(Key::Tried).as_ref() == Some(&next.latest.version)
        {
            tell(Event::NotUpdated(Setback::Undone)).await;
        }
        true
    }

    /// Has the newer version start next, if there's one. They asked for it, and
    /// watch.
    pub async fn install(&self) {
        let Some(next) = &self.next else { return tell(Event::NotUpdated(Setback::Lost)).await };
        if self.bring(next, true).await.is_none() {
            log::warn!("version {} didn't make it", next.latest.version);
            return tell(Event::NotUpdated(Setback::Lost)).await;
        }
        tell(Event::Updating(100)).await;
        // So they can read that.
        Timer::after(Duration::from_secs(2)).await;
        self.spare.restart();
    }

    /// The same with nobody there. This can be dropped at any point: once the new
    /// one is chosen, it starts.
    pub async fn install_alone(&self) {
        let Some(next) = &self.next else { return };
        // It didn't stay, and wouldn't the next time.
        if self.memory.get(Key::Tried).as_ref() == Some(&next.latest.version) {
            return;
        }
        log::info!("installing {} while nobody is there", next.latest.version);
        if self.bring(next, false).await.is_some() {
            return self.spare.restart();
        }
        log::warn!("version {} didn't make it", next.latest.version);
    }

    /// `watched` is whether someone is there to see how far it is.
    async fn bring(&self, next: &Release, watched: bool) -> Option<()> {
        let pour = RefCell::new(Pour::new(self.spare, next.size)?);
        let so_far = || pour.borrow().so_far();
        let more = |some: &[u8]| {
            let percent = || so_far() * 100 / next.size;
            let before = percent();
            pour.borrow_mut().take(some);
            if watched && percent() != before {
                progress(percent());
            }
        };
        // Each version has an address of its own, or something on the way might
        // still give out the one before.
        let url = format!("{HOME}knob.bin?{}", next.latest.version);
        let arrived = piecemeal(self.net, &url, next.size, &so_far, &more).await;
        let pour = pour.into_inner();
        if !arrived || pour.worn || pour.sum.finalize()[..] != next.sum {
            log::warn!("{} of {} bytes came{}", pour.written, next.size, if pour.worn { ", and the flash is worn" } else { "" });
            return None;
        }
        self.memory.set(Key::Tried, &next.latest.version);
        self.memory.set(Key::Before, VERSION);
        // Nothing waits from here on, so nobody can come back in between.
        self.memory.set(Key::Alone, if watched { "" } else { &next.latest.version });
        let chosen = self.spare.choose();
        if !chosen {
            self.memory.set(Key::Alone, "");
        }
        chosen.then_some(())
    }
}

/// Takes a version as it comes, and has it written block by block: in a knob
/// that's been on for days, there's no room in memory for all of it. Nothing
/// starts from there before its hash is known to be right.
struct Pour<'a, S> {
    spare: &'a S,
    size: usize,
    written: usize,
    block: Vec<u8>,
    sum: Sha256,
    /// The flash didn't keep some of it.
    worn: bool,
}

impl<'a, S: Spare> Pour<'a, S> {
    fn new(spare: &'a S, size: usize) -> Option<Self> {
        let mut block = Vec::new();
        block.try_reserve_exact(BLOCK).ok()?;
        Some(Pour { spare, size, written: 0, block, sum: Sha256::new(), worn: false })
    }

    fn so_far(&self) -> usize {
        self.written + self.block.len()
    }

    fn take(&mut self, mut some: &[u8]) {
        while !some.is_empty() {
            let (now, later) = some.split_at(some.len().min(BLOCK - self.block.len()));
            self.block.extend_from_slice(now);
            some = later;
            if self.block.len() == BLOCK || self.so_far() == self.size {
                self.sum.update(&self.block);
                self.worn = self.worn || !self.spare.write(self.written, &self.block);
                self.written += self.block.len();
                self.block.clear();
            }
        }
    }
}

/// Whether it restarted for an update while nobody was there, and if so, whether
/// this is the new version. To be asked first of all.
pub fn alone(memory: &impl Memory) -> Option<bool> {
    memory.get(Key::Alone).filter(|version| !version.is_empty()).map(|version| version == VERSION)
}

/// Looks for a newer version now and then, and installs it when they say so.
pub async fn run(net: &impl Net, memory: &impl Memory, spare: &impl Spare) -> ! {
    let mut updates = Updates::new(net, memory, spare, MAKER);
    if !spare.on_trial() {
        // Whatever became of that, it has been said.
        memory.set(Key::Alone, "");
        Timer::after(SETTLED).await;
    }
    loop {
        let found = updates.look().await;
        tell(Event::Looked(found)).await;
        let again = match found {
            true => DAY,
            false if spare.on_trial() => SOON,
            false => WHILE,
        };
        let looked = Instant::now();
        loop {
            match select(Timer::at(looked + again), link::wanted()).await {
                Either::Second(Want::Update) => updates.install().await,
                Either::Second(Want::Unattended(true)) => {
                    if let Either::Second(Want::Update) = select(updates.install_alone(), link::back()).await {
                        updates.install().await;
                    }
                }
                Either::Second(Want::Unattended(false)) => {}
                Either::Second(Want::Look) if found && looked.elapsed() < JUST => tell(Event::Looked(true)).await,
                _ => break,
            }
        }
    }
}
