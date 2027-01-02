//! What the knob remembers.
//!
//! The radio's settings are only ever read, and from a copy in memory: that
//! firmware stays installed, and expects them as it left them. Ours are at the
//! very end of the flash.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_time::Timer;
use embedded_storage::nor_flash::{ErrorType, NorFlash, NorFlashError, NorFlashErrorKind, ReadNorFlash};
use esp_hal::flash::Flash;
use esp_hal::peripherals::FLASH;
use esp_hal::{Blocking, rom};
use esp_nvs::mem_flash::MemFlash;
use esp_nvs::platform::Crc;
use esp_nvs::{Get, Nvs};
use esp_println::println;
use house::memory::{Network, learn};
use house::photo::Album;
use house::{Key, Memory};
use shell::assets::STATIONS as USUAL;
use shell::{Modules, Station, stations};

const RADIO: (usize, usize) = (0x9000, 0x6000);
const OURS: (usize, usize) = (0xff_0000, 0x1_0000);
/// Where the web page that installs knob-os writes what was chosen there, a line
/// each: `apps=radio,sonos,timer`, `spotify.client_id=1234`. It has one sector
/// to itself.
const CHOSEN: u32 = 0xfe_f000;
/// And its list of radio stations, if it made one: see `shell::stations`.
const STATIONS: u32 = 0xf0_0000;
/// The photo behind the clock: how long it is, and a sum to check it by, in the
/// first 16 bytes. The radio has nothing there, and neither do the stations.
const PHOTO: u32 = 0xfc_0000;
const PHOTO_ROOM: u32 = 0x2_0000;
/// What people type there for each app, in the manifests' own words.
const TYPED: [(&str, Key); 3] =
    [("spotify.client_id", Key::SpotifyApp), ("assistant.api_key", Key::Openai), ("coffee.token", Key::Sanity)];
const SPACE: esp_nvs::Key = named("knob");

const fn named(name: &str) -> esp_nvs::Key {
    esp_nvs::Key::from_str(name)
}

struct Chosen(String);

impl Chosen {
    fn read(chip: &mut Chip) -> Chosen {
        let mut sector = [0xff; 1024];
        let _ = chip.read(CHOSEN, &mut sector);
        let text = sector.split(|b| *b == 0xff).next().unwrap_or_default();
        Chosen(String::from_utf8(text.into()).unwrap_or_default())
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
    }

    fn modules(&self) -> Modules {
        self.get("apps").map_or(Modules::FINISHED, Modules::from_ids)
    }
}

/// How `esp_nvs` gets at the flash. The chip only copies whole words to and
/// from its own memory.
#[derive(Clone)]
pub struct Chip(pub Rc<RefCell<Flash<'static, Blocking>>>);

#[derive(Debug)]
pub struct Refused;

impl NorFlashError for Refused {
    fn kind(&self) -> NorFlashErrorKind {
        NorFlashErrorKind::Other
    }
}

impl ErrorType for Chip {
    type Error = Refused;
}

impl ReadNorFlash for Chip {
    const READ_SIZE: usize = 4;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Refused> {
        let mut words = [0u32; 64];
        for (i, some) in bytes.chunks_mut(256).enumerate() {
            let words = &mut words[..some.len().div_ceil(4)];
            self.0.borrow_mut().read(offset + i as u32 * 256, words).map_err(|_| Refused)?;
            for (to, word) in some.chunks_mut(4).zip(words) {
                to.copy_from_slice(&word.to_le_bytes()[..to.len()]);
            }
        }
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.0.borrow().capacity()
    }
}

/// Where the settings and the photo may be written.
fn ours(from: u32, to: u32) -> bool {
    from as usize >= OURS.0 || from >= PHOTO && to <= PHOTO + PHOTO_ROOM
}

impl NorFlash for Chip {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;

    fn erase(&mut self, from: u32, to: u32) -> Result<(), Refused> {
        if !ours(from, to) {
            return Err(Refused);
        }
        // SAFETY: nothing runs from there or is mapped there.
        unsafe { self.0.borrow_mut().erase(from, to) }.map_err(|_| Refused)
    }

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Refused> {
        if !ours(offset, offset + bytes.len() as u32) {
            return Err(Refused);
        }
        let mut words = [0u32; 64];
        for (i, some) in bytes.chunks(256).enumerate() {
            for (word, from) in words.iter_mut().zip(some.as_chunks::<4>().0) {
                *word = u32::from_le_bytes(*from);
            }
            // SAFETY: as above.
            unsafe { self.0.borrow_mut().write(offset + i as u32 * 256, &words[..some.len() / 4]) }.map_err(|_| Refused)?;
        }
        Ok(())
    }
}

impl Crc for Chip {
    fn crc32(init: u32, data: &[u8]) -> u32 {
        rom::crc::crc32_le(init, data)
    }
}

fn stations(chip: &mut Chip) -> &'static [Station] {
    let mut lines = vec![0xff; stations::LINES];
    if chip.read(STATIONS, &mut lines).is_err() || stations::length(&lines) == 0 {
        return USUAL;
    }
    let words = Box::leak(vec![0u32; stations::length(&lines) / 4].into_boxed_slice());
    // SAFETY: any four bytes are a word.
    let list = unsafe { core::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 4) };
    if chip.read(STATIONS, list).is_err() {
        return USUAL;
    }
    stations::read(list, Box::leak(Box::new([USUAL[0]; stations::MOST_STATIONS])))
}

/// Saving stops both cores for as long as the flash is busy, up to 50 ms when
/// it has to clean up. So it's for things that rarely change.
pub struct Store {
    settings: Option<RefCell<Nvs<Chip>>>,
    pub chip: Option<Chip>,
}

impl Store {
    pub fn open(flash: FLASH<'static>) -> (Store, Modules, &'static [Station]) {
        let Ok(flash) = Flash::new(flash, Default::default()) else {
            return (Store { settings: None, chip: None }, Chosen(String::new()).modules(), USUAL);
        };
        let mut chip = Chip(Rc::new(RefCell::new(flash)));
        let chosen = Chosen::read(&mut chip);
        let stations = stations(&mut chip);
        let mut radio = vec![0; RADIO.1];
        let radio = chip.read(RADIO.0 as u32, &mut radio).is_ok().then_some(radio);
        let nvs = Nvs::new(OURS.0, OURS.1, chip.clone()).inspect_err(|e| println!("no settings: {e:?}")).ok();
        let store = Store { settings: nvs.map(RefCell::new), chip: Some(chip) };
        if let Some(radio) = radio
            && store.get(Key::Moved).is_none()
        {
            store.move_in(radio);
        }
        let typed = format!("{:08x}", Chip::crc32(0, chosen.0.as_bytes()));
        if store.get(Key::Typed).as_ref() != Some(&typed) {
            for (setting, key) in TYPED {
                if let Some(value) = chosen.get(setting) {
                    store.set(key, value);
                }
            }
            store.set(Key::Typed, &typed);
        }
        (store, chosen.modules(), stations)
    }

    /// Starts out with what the radio knew.
    fn move_in(&self, radio: Vec<u8>) {
        let Ok(mut nvs) = Nvs::new(0, RADIO.1, MemFlash::from_bytes(radio)) else { return };
        let mut text = |key: &str| Get::<String>::get(&mut nvs, &named("radio"), &named(key)).ok();
        let numbered = (0..10).map(|i| (format!("ws{i}"), format!("wp{i}")));
        let all = numbered.chain([("wifi_ssid".into(), "wifi_pass".into())]);
        for (name, password) in all.collect::<Vec<_>>().into_iter().rev() {
            if let (Some(name), Some(password)) = (text(&name), text(&password)) {
                learn(self, Network { name, password });
            }
        }
        for (theirs, ours) in [("speaker_ip", Key::Speaker), ("openai_key", Key::Openai)] {
            if let Some(value) = text(theirs) {
                self.set(ours, &value);
            }
        }
        self.set(Key::Moved, "1");
    }
}

impl Memory for Store {
    fn get(&self, key: Key) -> Option<String> {
        let bytes: Vec<u8> = self.settings.as_ref()?.borrow_mut().get(&SPACE, &named(key.name())).ok()?;
        String::from_utf8(bytes).ok()
    }

    fn set(&self, key: Key, value: &str) {
        if self.get(key).as_deref() == Some(value) {
            return;
        }
        let Some(nvs) = &self.settings else { return };
        if let Err(e) = nvs.borrow_mut().set(&SPACE, &named(key.name()), value.as_bytes()) {
            println!("couldn't save {key:?}: {e:?}");
        }
    }
}

impl Album for Store {
    fn load(&self) -> Option<Vec<u8>> {
        let mut chip = self.chip.clone()?;
        let mut head = [0; 8];
        chip.read(PHOTO, &mut head).ok()?;
        let [length, sum] = *head.as_chunks::<4>().0 else { return None };
        let length = Some(u32::from_le_bytes(length)).filter(|n| *n <= PHOTO_ROOM - 16)?;
        let mut photo = vec![0; length as usize];
        chip.read(PHOTO + 16, &mut photo).ok()?;
        (Chip::crc32(0, &photo) == u32::from_le_bytes(sum)).then_some(photo)
    }

    async fn save(&self, photo: &[u8]) {
        let Some(mut chip) = self.chip.clone().filter(|_| photo.len() as u32 <= PHOTO_ROOM - 16) else { return };
        let mut padded = photo.to_vec();
        padded.resize(photo.len().next_multiple_of(4), 0);
        let end = PHOTO + 16 + padded.len() as u32;
        for sector in (PHOTO..end).step_by(4096) {
            if chip.erase(sector, sector + 4096).is_err() {
                return;
            }
            // Nothing else runs meanwhile, so it takes turns.
            Timer::after_millis(20).await;
        }
        for (at, some) in (PHOTO + 16..).step_by(1024).zip(padded.chunks(1024)) {
            _ = chip.write(at, some);
            Timer::after_millis(2).await;
        }
        // Last, or half of it would pass for all of it after a power cut.
        let head = [(photo.len() as u32).to_le_bytes(), Chip::crc32(0, photo).to_le_bytes()];
        _ = chip.write(PHOTO, head.as_flattened());
    }
}
