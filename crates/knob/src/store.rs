//! What the knob remembers.
//!
//! The radio's settings are only ever read, and from a copy in memory: that
//! firmware stays installed, and expects them as it left them. Ours are at the
//! very end of the flash.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embedded_storage::nor_flash::{ErrorType, NorFlash, NorFlashError, NorFlashErrorKind, ReadNorFlash};
use esp_hal::flash::Flash;
use esp_hal::peripherals::FLASH;
use esp_hal::{Blocking, rom};
use esp_nvs::mem_flash::MemFlash;
use esp_nvs::platform::Crc;
use esp_nvs::{Get, Key, Nvs};
use esp_println::println;
use house::Memory;
use shell::Modules;

const RADIO: (usize, usize) = (0x9000, 0x6000);
const OURS: (usize, usize) = (0xff_0000, 0x1_0000);
/// Where the web page that installs knob-os writes what was chosen there, a line
/// each: `apps=radio,sonos,timer`, `spotify.client_id=1234`. It has one sector
/// to itself.
const CHOSEN: u32 = 0xfe_f000;
/// All that work so far.
const APPS: &str = "radio,sonos,spotify,timer";
const SPACE: Key = Key::from_str("knob");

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
        Modules::from_ids(self.get("apps").unwrap_or(APPS))
    }
}

/// How `esp_nvs` gets at the flash. The chip only copies whole words to and
/// from its own memory.
pub struct Chip(Flash<'static, Blocking>);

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
            self.0.read(offset + i as u32 * 256, words).map_err(|_| Refused)?;
            for (to, word) in some.chunks_mut(4).zip(words) {
                to.copy_from_slice(&word.to_le_bytes()[..to.len()]);
            }
        }
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.0.capacity()
    }
}

impl NorFlash for Chip {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;

    fn erase(&mut self, from: u32, to: u32) -> Result<(), Refused> {
        if (from as usize) < OURS.0 {
            return Err(Refused);
        }
        // SAFETY: nothing runs from there or is mapped there.
        unsafe { self.0.erase(from, to) }.map_err(|_| Refused)
    }

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Refused> {
        if (offset as usize) < OURS.0 {
            return Err(Refused);
        }
        let mut words = [0u32; 64];
        for (i, some) in bytes.chunks(256).enumerate() {
            for (word, from) in words.iter_mut().zip(some.as_chunks::<4>().0) {
                *word = u32::from_le_bytes(*from);
            }
            // SAFETY: as above.
            unsafe { self.0.write(offset + i as u32 * 256, &words[..some.len() / 4]) }.map_err(|_| Refused)?;
        }
        Ok(())
    }
}

impl Crc for Chip {
    fn crc32(init: u32, data: &[u8]) -> u32 {
        rom::crc::crc32_le(init, data)
    }
}

pub struct Network {
    pub name: String,
    pub password: String,
}

/// Saving stops both cores for as long as the flash is busy, up to 50 ms when
/// it has to clean up. So it's for things that rarely change.
pub struct Store(Option<RefCell<Nvs<Chip>>>);

impl Store {
    pub fn open(flash: FLASH<'static>) -> (Store, Modules) {
        let Ok(flash) = Flash::new(flash, Default::default()) else { return (Store(None), Chosen(String::new()).modules()) };
        let mut chip = Chip(flash);
        let chosen = Chosen::read(&mut chip);
        let mut radio = alloc::vec![0; RADIO.1];
        let radio = chip.read(RADIO.0 as u32, &mut radio).is_ok().then_some(radio);
        let nvs = Nvs::new(OURS.0, OURS.1, chip).inspect_err(|e| println!("no settings: {e:?}")).ok();
        let store = Store(nvs.map(RefCell::new));
        if let Some(radio) = radio
            && store.get("moved").is_none()
        {
            store.move_in(radio);
        }
        if let Some(id) = chosen.get("spotify.client_id") {
            store.set("spotify_app", id);
        }
        (store, chosen.modules())
    }

    /// Starts out with what the radio knew.
    fn move_in(&self, radio: Vec<u8>) {
        let Ok(mut nvs) = Nvs::new(0, RADIO.1, MemFlash::from_bytes(radio)) else { return };
        let mut text = |key: &str| Get::<String>::get(&mut nvs, &Key::from_str("radio"), &Key::from_str(key)).ok();
        let numbered = (0..10).map(|i| (format!("ws{i}"), format!("wp{i}")));
        let all = numbered.chain([("wifi_ssid".into(), "wifi_pass".into())]);
        for (name, password) in all.collect::<Vec<_>>().into_iter().rev() {
            if let (Some(name), Some(password)) = (text(&name), text(&password)) {
                self.learn(&name, &password);
            }
        }
        for (theirs, ours) in [("speaker_ip", "speaker"), ("openai_key", "openai")] {
            if let Some(value) = text(theirs) {
                self.set(ours, &value);
            }
        }
        self.set("moved", "1");
    }

    /// The one that worked last comes first.
    pub fn networks(&self) -> Vec<Network> {
        let known = self.get("networks").unwrap_or_default();
        let mut parts = known.split('\0');
        let mut out = Vec::new();
        while let (Some(name), Some(password)) = (parts.next(), parts.next()) {
            out.push(Network { name: name.into(), password: password.into() });
        }
        out
    }

    pub fn learn(&self, name: &str, password: &str) {
        let mut all = format!("{name}\0{password}");
        for n in self.networks().iter().filter(|n| n.name != name).take(7) {
            all += &format!("\0{}\0{}", n.name, n.password);
        }
        if !name.is_empty() {
            self.set("networks", &all);
        }
    }
}

impl Memory for Store {
    fn get(&self, key: &str) -> Option<String> {
        let bytes: Vec<u8> = self.0.as_ref()?.borrow_mut().get(&SPACE, &Key::from_str(key)).ok()?;
        String::from_utf8(bytes).ok()
    }

    fn set(&self, key: &str, value: &str) {
        if self.get(key).as_deref() == Some(value) {
            return;
        }
        let Some(nvs) = &self.0 else { return };
        if let Err(e) = nvs.borrow_mut().set(&SPACE, &Key::from_str(key), value.as_bytes()) {
            println!("couldn't save {key}: {e:?}");
        }
    }
}
