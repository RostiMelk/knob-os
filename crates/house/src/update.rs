//! Newer versions of all of this. They come from the page that installs it, and
//! nothing is installed unasked. The flash has room for two, so the one they
//! have stays until the next has shown that it works.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::Ordering;

use ed25519_compact::{PublicKey, Signature};
use embassy_futures::select::{Either, select};
use embassy_futures::yield_now;
use embassy_time::{Duration, Instant, Timer};
use sha2::{Digest, Sha256};
use shell::{Event, Setback, VERSION};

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
/// All there is to read about one.
const RELEASES: &str = "https://github.com/RostiMelk/knob-os/releases/tag/v";

/// How long it leaves everything else to come up first.
const SETTLED: Duration = Duration::from_secs(20);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Until the next try, and how old an answer still does for Settings.
const WHILE: Duration = Duration::from_secs(10 * 60);
/// While it's on trial.
const SOON: Duration = Duration::from_secs(5);
/// Of the flash, as much as gets wiped at once.
pub const BLOCK: usize = 64 * 1024;
/// In percent of all the time it takes: the rest is for writing it.
const ARRIVES: usize = 25;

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
        let latest = Latest { version: get("version")?.into(), notes: all("note").map(String::from).collect() };
        Some(Release { latest, size: get("size")?.parse().ok()?, sum: hex(get("sha256")?)? })
    }

    /// Compared to the one that runs.
    fn age(&self) -> Option<Ordering> {
        Some(number(&self.latest.version)?.cmp(&number(VERSION)?))
    }
}

/// What the latest one brings, and a way to it.
pub fn answer(ask: &Request) -> Reply {
    let Set { latest, progress, .. } = how_it_is_set();
    if ask.method == "POST" {
        let done = latest.is_some_and(|l| l.version != VERSION) && change(Change::Update);
        return if done { Reply::Json("{}".into()) } else { Reply::Bad("There\u{2019}s nothing to install.".into()) };
    }
    let newer = latest.as_ref().is_some_and(|l| l.version != VERSION);
    if ask.query == "so-far" {
        let part = progress.map_or("null".into(), |p| format!("{p}"));
        let newer = latest.filter(|_| newer).map_or("false".into(), |l| format!("\"{}\"", l.version));
        return Reply::Json(format!("{{\"part\":{part},\"newer\":{newer}}}"));
    }
    link::look_for_newer();
    let known = latest.is_some();
    let Latest { version, notes } = latest.unwrap_or_else(|| Latest { version: VERSION.into(), notes: Vec::new() });
    let about = match newer {
        true => format!("The knob has {VERSION} now."),
        false => "The knob looks for a new version every day, and when you open this.".into(),
    };
    let rows: String = notes.iter().map(|note| format!("<li>{}</li>", html(note))).collect();
    let hidden = |yes| if yes { "hidden" } else { "" };
    let page = include_str!("../pages/software.html")
        .replace("{version}", &version)
        .replace("{state}", if newer { "is ready" } else if known { "is the latest" } else { "is installed" })
        .replace("{part}", if newer { "0" } else { "100" })
        .replace("{busy}", if progress.is_some() { "true" } else { "false" })
        .replace("{about}", &about)
        .replace("{newer}", hidden(!newer))
        .replace("{any}", hidden(notes.is_empty()))
        .replace("{release}", &format!("{RELEASES}{version}"))
        .replace("{notes}", &rows);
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
        }
        let age = latest.age();
        if matches!(age, Some(Ordering::Greater | Ordering::Equal)) {
            tell(News::Latest(latest.latest.clone())).await;
        }
        self.next = Some(latest).filter(|_| age == Some(Ordering::Greater));
        if let Some(next) = &self.next
            && self.memory.get(Key::Tried).as_ref() == Some(&next.latest.version)
        {
            tell(Event::NotUpdated(Setback::Undone)).await;
        }
        true
    }

    /// Has the newer version start next, if there's one.
    pub async fn install(&self) {
        let Some(next) = &self.next else { return };
        if self.bring(next).await.is_none() {
            log::warn!("version {} didn't make it", next.latest.version);
            return tell(Event::NotUpdated(Setback::Lost)).await;
        }
        tell(Event::Updating(100)).await;
        // So they can read that.
        Timer::after(Duration::from_secs(2)).await;
        self.spare.restart();
    }

    async fn bring(&self, next: &Release) -> Option<()> {
        let firmware = self.download(next).await?;
        for (i, some) in firmware.chunks(BLOCK).enumerate() {
            self.spare.write(i * BLOCK, some).then_some(())?;
            progress(ARRIVES + i * BLOCK * (100 - ARRIVES) / firmware.len());
            // Everyone else gets a turn.
            Timer::after(Duration::from_millis(10)).await;
        }
        self.memory.set(Key::Tried, &next.latest.version);
        self.spare.choose().then_some(())
    }

    /// To memory first: what's in the flash stays until this is known to be
    /// right.
    async fn download(&self, next: &Release) -> Option<Vec<u8>> {
        let here = RefCell::new(Vec::new());
        here.borrow_mut().try_reserve_exact(next.size).ok()?;
        let so_far = || here.borrow().len();
        let more = |some: &[u8]| {
            let percent = || so_far() * ARRIVES / next.size;
            let before = percent();
            here.borrow_mut().extend_from_slice(some);
            if percent() != before {
                progress(percent());
            }
        };
        // Each version has an address of its own, or something on the way might
        // still give out the one before.
        let url = format!("{HOME}knob.bin?{}", next.latest.version);
        piecemeal(self.net, &url, next.size, &so_far, &more).await.then_some(())?;
        let here = here.into_inner();
        let mut sum = Sha256::new();
        for some in here.chunks(16 * 1024) {
            sum.update(some);
            yield_now().await;
        }
        (sum.finalize()[..] == next.sum).then_some(here)
    }
}

/// Looks for a newer version now and then, and installs it when they say so.
pub async fn run(net: &impl Net, memory: &impl Memory, spare: &impl Spare) -> ! {
    let mut updates = Updates::new(net, memory, spare, MAKER);
    if !spare.on_trial() {
        Timer::after(SETTLED).await;
    }
    loop {
        let found = updates.look().await;
        let again = match found {
            true => DAY,
            false if spare.on_trial() => SOON,
            false => WHILE,
        };
        let looked = Instant::now();
        loop {
            match select(Timer::at(looked + again), link::wanted()).await {
                Either::Second(Want::Update) => updates.install().await,
                Either::Second(Want::Look) if found && looked.elapsed() < WHILE => {}
                _ => break,
            }
        }
    }
}
