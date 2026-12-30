//! The only wire to the battery comes from the line that feeds everything,
//! halved. Its charger has none, so nobody can tell when it's done.

use embassy_time::{Duration, Timer};
use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, AdcPin, Attenuation};
use esp_hal::peripherals::{ADC1, GPIO1};
use esp_hal::Blocking;
use house::link::tell;
use house::power::Meter;
use shell::{Event, Power};

pub struct Gauge {
    adc: Adc<'static, ADC1<'static>, Blocking>,
    pin: AdcPin<GPIO1<'static>, ADC1<'static>, AdcCalCurve<ADC1<'static>>>,
}

impl Gauge {
    pub fn new(knob::Battery { adc, pin }: knob::Battery<'static>) -> Gauge {
        let mut config = AdcConfig::new();
        let pin = config.enable_pin_with_cal(pin, Attenuation::_11dB).expect("the pin can measure");
        Gauge { adc: Adc::new(adc, config).expect("nobody else has it"), pin }
    }

    /// In mV. Wi-Fi pulls it down for moments, so it's the middle of a few.
    async fn read(&mut self) -> u32 {
        let mut all = [0; 9];
        for mv in &mut all {
            *mv = self.adc.read_blocking(&mut self.pin).map_or(0, |mv| mv as u32 * 2);
            Timer::after(Duration::from_millis(7)).await;
        }
        all.sort_unstable();
        all[all.len() / 2]
    }
}

#[embassy_executor::task]
pub async fn watch(mut gauge: Gauge) {
    let mut meter = Meter::default();
    let mut told = Power::Unknown;
    loop {
        let now = meter.read(gauge.read().await);
        if now != told {
            told = now;
            tell(Event::Power(now)).await;
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}
