use std::cell::{Cell, RefCell};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Mutex;

use ed25519_compact::{KeyPair, PublicKey, Seed};
use embassy_futures::select::select;
use embassy_futures::{block_on, yield_now};
use embassy_time::Duration;
use house::link::{Front, Latest};
use house::net::{Answer, Ask, Net, Trouble};
use house::update::{MAKER, Release, BLOCK, Spare, Updates, alone};
use house::{Key, Memory};
use sha2::{Digest, Sha256};
use shell::knob::Host;
use shell::{Modules, Setback, Shell};

#[allow(dead_code)]
mod common;
use common::Notes;

/// They share the way to the interface.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn maker() -> KeyPair {
    KeyPair::from_seed(Seed::new([7; 32]))
}

fn text(version: &str, firmware: &[u8], by: &KeyPair) -> String {
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let about = format!("version={version}\nsize={}\nsha256={}\nnote=New: signature=1\nnote=version=1.0.0\n", firmware.len(), hex(&Sha256::digest(firmware)));
    let signature = by.sk.sign(&about, None);
    format!("{about}signature={}\n", hex(&signature[..]))
}

struct Page {
    latest: RefCell<String>,
    firmware: RefCell<Vec<u8>>,
    /// It hangs up after so many bytes.
    most: usize,
    asked: Cell<usize>,
}

impl Net for Page {
    async fn fetch(&self, ask: &Ask<'_>) -> Result<Answer, Trouble> {
        if ask.url.ends_with("/latest.txt") {
            return Ok(Answer { status: 200, body: self.latest.borrow().clone().into() });
        }
        self.asked.set(self.asked.get() + 1);
        let range = ask.headers.iter().find(|h| h.0 == "Range").unwrap().1;
        let from: usize = range.trim_start_matches("bytes=").split('-').next().unwrap().parse().unwrap();
        let all = self.firmware.borrow().clone();
        for some in all[from..all.len().min(from.saturating_add(self.most))].chunks(2048) {
            ask.arrived.unwrap()(206, some);
            yield_now().await;
        }
        Ok(Answer { status: 206, body: vec![] })
    }

    async fn shout(&self, _: SocketAddrV4, _: &[u8], _: Duration) -> Option<Vec<u8>> {
        None
    }

    async fn find(&self, _: &str) -> Option<Ipv4Addr> {
        None
    }

    fn address(&self) -> Option<Ipv4Addr> {
        None
    }
}

#[derive(Default)]
struct Flash {
    there: RefCell<Vec<u8>>,
    worn: bool,
    chosen: Cell<bool>,
    restarted: Cell<bool>,
    trial: Cell<bool>,
}

impl Spare for Flash {
    fn on_trial(&self) -> bool {
        self.trial.get()
    }

    fn keep(&self) {
        self.trial.set(false);
    }

    fn write(&self, at: usize, some: &[u8]) -> bool {
        let mut there = self.there.borrow_mut();
        assert!(at == there.len() && some.len() <= BLOCK);
        there.extend_from_slice(some);
        !(self.worn && at > 0)
    }

    fn choose(&self) -> bool {
        self.chosen.set(true);
        true
    }

    fn restart(&self) {
        self.restarted.set(true);
    }
}

fn firmware() -> Vec<u8> {
    (0..3 * BLOCK + 100).map(|i| (i * 7 / 5) as u8).collect()
}

fn page(version: &str) -> Page {
    let latest = RefCell::new(text(version, &firmware(), &maker()));
    Page { latest, firmware: RefCell::new(firmware()), most: usize::MAX, asked: Cell::new(0) }
}

/// What the interface knows after looking, and after installing if `update`.
fn try_out(page: &Page, notes: &Notes, flash: &Flash, update: bool) -> Shell {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut front, mut shell) = (Front::new(), Shell::new(Modules::ALL));
    let mut updates = Updates::new(page, notes, flash, *maker().pk);
    block_on(updates.look());
    front.tick(&mut shell, 0);
    if update {
        let screen = async {
            loop {
                front.tick(&mut shell, 0);
                yield_now().await;
            }
        };
        block_on(select(updates.install(), screen));
        front.tick(&mut shell, 0);
    }
    shell
}

#[test]
fn a_newer_version_is_offered_and_an_older_one_is_not() {
    for (version, newer) in [("99.0.0", true), ("0.100.0", true), (shell::VERSION, false), ("0.0.0", false), ("99", false)] {
        let shell = try_out(&page(version), &Notes::default(), &Flash::default(), false);
        assert_eq!(shell.services.system.update.as_str(), if newer { version } else { "" });
    }
}

#[test]
fn only_what_the_maker_signed_counts() {
    let maker = maker();
    let real = text("99.0.0", &firmware(), &maker);
    assert_eq!(Release::read(&real, &maker.pk).unwrap().latest, Latest { version: "99.0.0".into(), notes: vec!["New: signature=1".into(), "version=1.0.0".into()], skipped: vec![] });
    assert!(Release::read(&real.replace("99.0.0", "99.0.1"), &maker.pk).is_none());
    assert!(Release::read(&real.replace("size=1", "size=2"), &maker.pk).is_none());
    assert!(Release::read(&text("99.0.0", &firmware(), &KeyPair::from_seed(Seed::new([8; 32]))), &maker.pk).is_none());
    for odd in ["", "signature=", "<html>Not found</html>", &real[..real.len() - 9]] {
        assert!(Release::read(odd, &maker.pk).is_none());
    }
}

/// Made by `sign-update.sh` with the real key.
const SIGNED: &str = "\
version=0.3.0\n\
size=2053\n\
sha256=d6ec40fe803193f85c145a876cf38f5ac15e5679cb8b57a76dff989f448a714d\n\
note=Slip, a game for the ring\n\
note=Notes: read them * here\n\
note=Fix a thing\n\
note=Plain & simple\n\
signature=fc17ce752e1a1ab9a6f5564083f112927f4b47cc6f6f5a4ec7eab96bc32691a263bb06d3dc954fb644932f3145f97a2c94ba0a630ac0c052b46c3bcb7e39d309\n";

#[test]
fn the_script_that_signs_and_the_knob_understand_each_other() {
    let release = Release::read(SIGNED, &PublicKey::new(MAKER)).unwrap();
    assert_eq!((release.latest.version.as_str(), release.latest.notes.len()), ("0.3.0", 4));
}

#[test]
fn an_update_gets_there_whole_even_if_the_line_breaks() {
    let page = Page { most: BLOCK + 1, ..page("99.0.0") };
    let (notes, flash) = (Notes::default(), Flash::default());
    let shell = try_out(&page, &notes, &flash, true);
    assert_eq!(page.asked.get(), 4);
    assert_eq!(*flash.there.borrow(), firmware());
    assert!(flash.chosen.get() && flash.restarted.get());
    assert_eq!(shell.services.system.progress, Some(100));
}

#[test]
fn it_gives_up_on_a_page_that_has_nothing_to_give() {
    let (page, flash) = (Page { most: 0, ..page("99.0.0") }, Flash::default());
    let shell = try_out(&page, &Notes::default(), &flash, true);
    assert_eq!((page.asked.get(), shell.services.system.setback), (4, Some(Setback::Lost)));
}

#[test]
fn what_arrives_damaged_never_starts() {
    let page = page("99.0.0");
    page.firmware.borrow_mut()[5000] ^= 1;
    let flash = Flash::default();
    let shell = try_out(&page, &Notes::default(), &flash, true);
    assert!(!flash.chosen.get() && !flash.restarted.get());
    assert_eq!((shell.services.system.progress, shell.services.system.setback), (None, Some(Setback::Lost)));
}

#[test]
fn what_the_flash_does_not_keep_never_starts() {
    let flash = Flash { worn: true, ..Flash::default() };
    let shell = try_out(&page("99.0.0"), &Notes::default(), &flash, true);
    assert!(!flash.chosen.get() && !flash.restarted.get());
    assert_eq!(shell.services.system.setback, Some(Setback::Lost));
}

#[test]
fn it_says_so_when_the_new_version_did_not_stay() {
    let notes = Notes::default();
    notes.set(Key::Tried, "99.0.0");
    let undone = |version| try_out(&page(version), &notes, &Flash::default(), false).services.system.setback;
    assert_eq!(undone("99.0.0"), Some(Setback::Undone));
    assert_eq!(undone("99.0.1"), None);
}

#[test]
fn a_version_on_trial_stays_once_it_can_get_the_next() {
    let flash = Flash { trial: Cell::new(true), ..Flash::default() };
    let page = page(shell::VERSION);
    let good = page.latest.replace("Not found".into());
    try_out(&page, &Notes::default(), &flash, false);
    assert!(flash.on_trial());
    page.latest.replace(good);
    try_out(&page, &Notes::default(), &flash, false);
    assert!(!flash.on_trial());
}

#[test]
fn an_update_with_nobody_there_goes_unseen_until_it_has_restarted() {
    let (page, notes, flash) = (page("99.0.0"), Notes::default(), Flash::default());
    let alone_at = |flash: &Flash, stop: bool| {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (mut front, mut shell) = (Front::new(), Shell::new(Modules::ALL));
        let mut updates = Updates::new(&page, &notes, flash, *maker().pk);
        block_on(updates.look());
        front.tick(&mut shell, 0);
        // Someone comes back while it's being written.
        let back = async {
            while !stop || flash.there.borrow().is_empty() {
                yield_now().await;
            }
        };
        block_on(select(updates.install_alone(), back));
        front.tick(&mut shell, 0);
        assert_eq!((shell.services.system.progress, shell.services.system.setback), (None, None));
    };
    alone_at(&flash, true);
    assert_eq!(flash.there.borrow().len(), BLOCK, "it's written as it comes");
    assert!(!flash.chosen.get() && !flash.restarted.get());
    assert_eq!(alone(&notes), None);

    let flash = Flash::default();
    alone_at(&flash, false);
    assert!(flash.chosen.get() && flash.restarted.get());
    assert_eq!(*flash.there.borrow(), firmware());
    assert_eq!(alone(&notes), Some(false), "until that version asks");
    notes.set(Key::Alone, shell::VERSION);
    assert_eq!(alone(&notes), Some(true));
}

#[test]
fn what_did_not_stay_is_not_tried_again_by_itself() {
    let (page, notes, flash) = (page("99.0.0"), Notes::default(), Flash::default());
    notes.set(Key::Tried, "99.0.0");
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut updates = Updates::new(&page, &notes, &flash, *maker().pk);
    let mut shell = Shell::new(Modules::ALL);
    block_on(updates.look());
    block_on(updates.install_alone());
    Front::new().tick(&mut shell, 0);
    assert!(flash.there.borrow().is_empty() && !flash.restarted.get());
}

#[test]
fn whoever_skips_versions_reads_what_those_brought_too() {
    let page = page("99.0.0");
    let about = |version: &str| {
        let past = format!("past=98.1.0 Second\npast=98.1.0 Third\npast=98.0.0 Fourth\npast={} Long known\n", shell::VERSION);
        let text = text(version, &firmware(), &maker());
        let about = format!("{}{past}", text.rsplit_once("signature=").unwrap().0);
        let signature: String = maker().sk.sign(&about, None)[..].iter().map(|b| format!("{b:02x}")).collect();
        format!("{about}signature={signature}\n")
    };
    let read = |notes: &Notes| {
        let shell = try_out(&page, notes, &Flash::default(), false);
        shell.services.system.notes.iter().map(String::from).skip(2).collect::<Vec<_>>()
    };
    page.latest.replace(about("99.0.0"));
    assert_eq!(read(&Notes::default()), ["Second", "Third", "Fourth"]);
    // And once it runs, since the one they had.
    page.latest.replace(about(shell::VERSION));
    let notes = Notes::default();
    assert_eq!(read(&notes), [""; 0], "nobody knows which that was");
    notes.set(Key::Before, "98.0.0");
    assert_eq!(read(&notes), ["Second", "Third"]);
}
