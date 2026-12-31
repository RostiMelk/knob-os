//! `house::update::Spare`, on the knob: whichever of the two places in the flash
//! isn't in use. The bootloader goes back to the last version by itself if the
//! next start finds one that's still on trial.

use alloc::boxed::Box;
use alloc::vec;
use core::cell::RefCell;

use esp_bootloader_esp_idf::ota::OtaImageState;
use esp_bootloader_esp_idf::ota_updater::OtaUpdater;
use esp_bootloader_esp_idf::partitions::{Error, PARTITION_TABLE_MAX_LEN};
use esp_hal::peripherals::RTC_TIMER;
use esp_hal::rtc_cntl::{Rtc, Rwdt, RwdtStage};
use esp_hal::time::Duration;
use esp_println::println;
use house::update::{BLOCK, Spare};

use crate::store::Chip;

/// How long a new version has to show that it works.
const TRIAL: Duration = Duration::from_secs(180);

pub struct Other {
    chip: Option<Chip>,
    /// Only on trial.
    dog: RefCell<Option<Rwdt>>,
}

/// Starts the knob again in a while, even if both cores hang. Call it before
/// anything can go wrong: only `Other` knows whether this is a trial.
pub fn watch(timer: RTC_TIMER<'static>) -> Rwdt {
    let mut dog = Rtc::new(timer).rwdt;
    dog.enable();
    dog.set_timeout(RwdtStage::Stage0, TRIAL);
    dog
}

impl Other {
    pub fn new(chip: Option<Chip>, mut dog: Rwdt) -> Other {
        let other = Other { chip, dog: RefCell::new(None) };
        if other.with(|flash| flash.current_ota_state()) == Some(OtaImageState::PendingVerify) {
            println!("on trial");
            other.dog.replace(Some(dog));
        } else {
            dog.disable();
        }
        other
    }

    fn with<T>(&self, f: impl FnOnce(&mut OtaUpdater) -> Result<T, Error>) -> Option<T> {
        let mut table = Box::new([0; PARTITION_TABLE_MAX_LEN]);
        let mut flash = self.chip.as_ref()?.0.borrow_mut();
        let done = OtaUpdater::new(&mut flash, &mut table).and_then(|mut updater| f(&mut updater));
        done.inspect_err(|e| println!("the other version: {e:?}")).ok()
    }
}

impl Spare for Other {
    fn on_trial(&self) -> bool {
        self.dog.borrow().is_some()
    }

    fn keep(&self) {
        if self.with(|flash| flash.set_current_ota_state(OtaImageState::Valid)).is_some()
            && let Some(mut dog) = self.dog.take()
        {
            dog.disable();
            println!("this version stays");
        }
    }

    fn write(&self, at: usize, some: &[u8]) -> bool {
        // The image comes in whole words.
        let mut there = vec![0; some.len()];
        let written = self.with(|flash| {
            let (mut place, _) = flash.next_partition()?;
            let at = at as u32;
            place.erase(at, at + BLOCK as u32)?;
            place.write(at, some)?;
            place.read(at, &mut there)
        });
        written.is_some() && there == some
    }

    fn choose(&self) -> bool {
        self.with(|flash| {
            flash.activate_next_partition()?;
            flash.set_current_ota_state(OtaImageState::New)
        })
        .is_some()
    }

    fn restart(&self) {
        esp_hal::system::software_reset()
    }
}
