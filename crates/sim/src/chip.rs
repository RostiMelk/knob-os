//! The emulated ESP32-S3 with a panel on the end of its SPI bus.

use gfx::Rect;
use gfx::engine::WIRE_MHZ;
use image::scenarios::Scenario;
use lx7::{Cpu, elf::Elf};
use shell::Input;

use crate::Screen;

const MHZ: f64 = 240.0;
const BYTES_PER_US: f64 = WIRE_MHZ as f64 / 2.0;
/// Setting the panel's window and queueing the transfer, measured on a knob.
const WINDOW_US: f64 = 43.0;
const LIMIT: u64 = 200_000_000;

pub struct Frame {
    /// From starting on the frame until its last byte is on the panel.
    pub us: f64,
    pub cpu_us: f64,
    pub wire_us: f64,
    pub pixels: i32,
    pub tiles: u32,
}

pub struct Chip {
    cpu: Cpu,
    elf: Elf<'static>,
    frame: u32,
    render: u32,
    buffers: [u32; 2],
}

impl Chip {
    /// A fresh one, about to play this.
    pub fn start(s: &Scenario) -> Result<Chip, String> {
        let mut chip = Chip::load()?;
        chip.call("knob_start", &[s.data as u32, s.apps().bits(), s.calm as u32, s.app as u32]);
        Ok(chip)
    }

    fn load() -> Result<Chip, String> {
        let bytes = std::fs::read("target/image.elf")
            .map_err(|e| format!("target/image.elf: {e}; run ./build-image.sh first"))?;
        let elf = Elf::parse(Box::leak(bytes.into_boxed_slice()))?;
        let find = |n: &str| elf.find(n).ok_or(format!("the image has no {n}"));
        let (frame, render, buffer) = (find("knob_frame")?, find("knob_render")?, find("knob_buffer")?);
        let mut cpu = Cpu::new(&elf)?;
        let mut at = |i| cpu.call(buffer, &[i], LIMIT).map_err(|f| format!("{f:?}"));
        let buffers = [at(0)?, at(1)?];
        Ok(Chip { cpu, frame, render, buffers, elf })
    }

    pub fn call(&mut self, name: &str, args: &[u32]) -> u32 {
        let entry = self.elf.find(name).unwrap_or_else(|| panic!("the image has no {name}"));
        self.run(entry, args).0
    }

    /// Returns the result and how many microseconds it took.
    fn run(&mut self, entry: u32, args: &[u32]) -> (u32, f64) {
        let before = self.cpu.cycles;
        let r = self.cpu.call(entry, args, LIMIT).unwrap_or_else(|f| panic!("the chip crashed: {f:?}"));
        (r, (self.cpu.cycles - before) as f64 / MHZ)
    }

    pub fn input(&mut self, input: Input) {
        match input {
            Input::Turn(by) => self.call("knob_turn", &[by as u32]),
            Input::Down { x, y } => self.call("knob_down", &[x as u32, y as u32]),
            Input::Move { x, y } => self.call("knob_move", &[x as u32, y as u32]),
            Input::Up => self.call("knob_up", &[]),
        };
    }

    /// Two buffers take turns: a tile is drawn while the one before it is
    /// sent, but has to wait for its buffer to come back first.
    pub fn frame(&mut self, now: u32, mut screen: Option<&mut Screen>) -> Frame {
        let (count, plan_us) = self.run(self.frame, &[now]);
        let mut cpu_us = plan_us;
        let mut clock = plan_us;
        let mut wire_us = 0.0;
        let mut wire_free = 0.0;
        let mut buffer_free = [0.0f64; 2];
        let mut pixels = 0;
        for i in 0..count {
            let (at, us) = self.run(self.render, &[i]);
            let rect: Vec<i32> =
                self.cpu.bytes(at, 16).chunks(4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).collect();
            let r = Rect { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] };
            let which = i as usize & 1;
            clock = f64::max(clock, buffer_free[which]) + us;
            cpu_us += us;
            let send = WINDOW_US + r.area() as f64 * 2.0 / BYTES_PER_US;
            wire_us += send;
            wire_free = f64::max(clock, wire_free) + send;
            buffer_free[which] = wire_free;
            pixels += r.area();
            if let Some(s) = &mut screen {
                let px: Vec<u16> = self
                    .cpu
                    .bytes(self.buffers[which], r.area() as usize * 2)
                    .chunks(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect();
                s.put(r, &px);
            }
        }
        Frame { us: f64::max(clock, wire_free), cpu_us, wire_us, pixels, tiles: count }
    }

    pub fn start_profile(&mut self) {
        self.cpu.start_profile();
    }

    pub fn profile(&self, frames: u64) -> String {
        let report = self.cpu.profile_report(&self.elf);
        let total: u64 = report.iter().map(|r| r.1).sum();
        let mut out = format!("{:>8.2} ms per frame\n", total as f64 / frames as f64 / MHZ / 1000.0);
        for (name, cycles) in report.iter().take(16) {
            out += &format!(
                "{:>8.2} ms {:>5.1}%  {name}\n",
                *cycles as f64 / frames as f64 / MHZ / 1000.0, *cycles as f64 * 100.0 / total as f64
            );
        }
        let cpu = &self.cpu;
        out += &format!(
            "whole run: {:.2} cycles per instruction, {:.0}% waiting for memory, {} data and {} code misses\n",
            cpu.cycles as f64 / cpu.instructions as f64, cpu.memory_stall as f64 * 100.0 / cpu.cycles as f64,
            cpu.dcache.missed, cpu.icache.missed
        );
        out
    }
}
