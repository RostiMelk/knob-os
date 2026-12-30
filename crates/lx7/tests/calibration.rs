//! Runs Espressif's own esp-dsp kernels through the model and compares with
//! the ESP32-S3 cycle counts they publish:
//! https://docs.espressif.com/projects/esp-dsp/en/latest/esp32/esp-dsp-benchmarks.html
//!
//! The assembly kernels are the same instructions Espressif timed, so they
//! must land close. The C ones were compiled by a different GCC and are a
//! looser check of ordinary compiled code. `SLACK` covers the call and the
//! cycle counter reads inside Espressif's figures.

use lx7::{Cpu, elf::Elf};

const SLACK: f64 = 15.0;
const IN: u32 = 0x3fc9_0000;

struct Case {
    name: &'static str,
    args: &'static [u32],
    published: f64,
    tolerance: f64,
}

#[rustfmt::skip]
const CASES: &[Case] = &[
    Case { name: "dsps_dotprod_f32_ae32", args: &[IN, IN + 4096, IN + 16384, 256], published: 1047.0, tolerance: 0.05 },
    Case { name: "dsps_biquad_f32_ae32", args: &[IN, IN + 4096, 1024, IN + 16384, IN + 16500], published: 17442.0, tolerance: 0.05 },
    Case { name: "dspm_mult_3x3x3_f32_ae32", args: &[IN, IN + 4096, IN + 16384], published: 200.0, tolerance: 0.05 },
    Case { name: "dspm_mult_f32_ae32", args: &[IN, IN + 4096, IN + 16384, 16, 16, 16], published: 24659.0, tolerance: 0.05 },
    Case { name: "dsps_dotprod_f32_ansi", args: &[IN, IN + 4096, IN + 16384, 256], published: 1311.0, tolerance: 0.25 },
    Case { name: "dsps_biquad_f32_ansi", args: &[IN, IN + 4096, 1024, IN + 16384, IN + 16500], published: 26651.0, tolerance: 0.25 },
    Case { name: "dsps_dotprod_s16_ansi", args: &[IN, IN + 4096, IN + 16384, 256, 0], published: 3635.0, tolerance: 0.25 },
];

#[test]
fn matches_published_cycle_counts() {
    let elf = Elf::parse(include_bytes!("fixtures/esp-dsp.elf")).unwrap();
    let mut off = vec![];
    for c in CASES {
        let mut cpu = Cpu::new(&elf).unwrap();
        cpu.call(elf.find(c.name).unwrap(), c.args, 10_000_000).unwrap();
        let error = cpu.cycles as f64 / c.published - 1.0;
        println!("{:26} {:6} cycles, published {:6} ({:+.1}%)", c.name, cpu.cycles, c.published, error * 100.0);
        if (cpu.cycles as f64 - c.published).abs() > c.published * c.tolerance + SLACK {
            off.push(c.name);
        }
    }
    assert!(off.is_empty(), "timing model is off for {off:?}");
}
