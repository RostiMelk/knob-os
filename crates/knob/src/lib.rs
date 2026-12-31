//! What both programs for the knob need: `main.rs`, which is knob-os, and
//! `bin/measure.rs`, which only times frames.

#![no_std]

extern crate alloc;

pub mod panel;
pub mod pictures;
mod panel_init;
pub mod screen;

use esp_hal::peripherals::{CPU_CTRL, Peripherals};
use esp_hal::system::{CpuControl, Stack};

esp_hal::assign_resources! {
    /// How the board is wired.
    pub Parts<'d> {
        light: Light<'d> {
            pwm: LEDC,
            pin: GPIO47,
        },
        screen: Screen<'d> {
            spi: SPI2,
            dma: DMA_CH0,
            clock: GPIO13,
            select: GPIO14,
            data0: GPIO15,
            data1: GPIO16,
            data2: GPIO17,
            data3: GPIO18,
            reset: GPIO21,
        },
        ring: Ring<'d> {
            right: GPIO8,
            left: GPIO7,
        },
        skin: Skin<'d> {
            i2c: I2C0,
            data: GPIO11,
            clock: GPIO12,
            signal: GPIO9,
            reset: GPIO10,
        },
        cable: Cable<'d> {
            usb: USB_DEVICE,
            plus: GPIO20,
            minus: GPIO19,
            uart: UART0,
            receive: GPIO44,
        },
        timers: Timers<'d> {
            group: TIMG0,
        },
        system: System<'d> {
            timer: SYSTIMER,
            watch: RTC_TIMER,
        },
        battery: Battery<'d> {
            adc: ADC1,
            pin: GPIO1,
        },
        ears: Ears<'d> {
            i2s: I2S0,
            dma: DMA_CH1,
            clock: GPIO45,
            data: GPIO46,
        },
        chip: Chip<'d> {
            cores: CPU_CTRL,
            memory: PSRAM,
            flash: FLASH,
            wifi: WIFI,
        },
    }
}

pub fn parts(p: Peripherals) -> Parts<'static> {
    split_resources!(p)
}

/// The interface has this core to itself: nothing the network does can take its
/// time.
pub fn on_second_core(cores: CPU_CTRL<'static>, run: impl FnOnce() + Send + 'static) {
    static mut STACK: Stack<{ 24 * 1024 }> = Stack::new();
    // SAFETY: there's only one `CPU_CTRL`, so this happens once.
    let stack = unsafe { &mut *&raw mut STACK };
    let running = CpuControl::new(cores).start_app_core(stack, run);
    // Dropping it would stop the core.
    core::mem::forget(running);
}

/// After a crash, once it has said why.
#[unsafe(no_mangle)]
extern "Rust" fn custom_halt() -> ! {
    // The cable takes a moment.
    esp_hal::delay::Delay::new().delay_millis(100);
    esp_hal::system::software_reset()
}
