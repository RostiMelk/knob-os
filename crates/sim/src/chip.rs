//! The emulated ESP32-S3 with a panel on the end of its SPI bus.

use gfx::Rect;
use gfx::engine::{FRAME_US, WIRE_MHZ};
use image::scenarios::Scenario;
use lx7::{Cpu, elf::Elf};
use shell::{Input, Module};

use crate::Screen;

const MHZ: f64 = 240.0;
const BYTES_PER_US: f64 = WIRE_MHZ as f64 / 2.0;
/// Setting the panel's window and queueing the transfer.
const WINDOW_US: f64 = 60.0;
/// What a knob does besides, in every frame: keep the panel in step. This one
/// and the one above make the model agree with `./try-on-knob.sh measure`.
const UPKEEP_US: f64 = 200.0;
const LIMIT: u64 = 200_000_000;

pub struct Frame {
    /// From starting on the frame until there's time for the next one.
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
    buffer: u32,
    /// How long the last tile is still on its way when the next frame starts.
    leaving: f64,
}

impl Chip {
    /// A fresh one, about to play this.
    pub fn start(s: &Scenario) -> Result<Chip, String> {
        let mut chip = Chip::load()?;
        if s.app == Module::Coffee {
            shell::assets::paint_cups().for_each(drop);
            let at = chip.call("knob_cups", &[]);
            let maps = shell::assets::cups().expect("they were just painted");
            let bytes: Vec<u8> = maps.as_flattened().as_flattened().iter().flat_map(|px| px.to_le_bytes()).collect();
            chip.cpu.put(at, &bytes);
        }
        chip.call("knob_start", &[s.data as u32, s.apps().bits(), s.calm as u32, s.app as u32]);
        Ok(chip)
    }

    fn load() -> Result<Chip, String> {
        let bytes = std::fs::read("target/image.elf")
            .map_err(|e| format!("target/image.elf: {e}; run ./build-image.sh first"))?;
        let elf = Elf::parse(Box::leak(bytes.into_boxed_slice()))?;
        let find = |n: &str| elf.find(n).ok_or(format!("the image has no {n}"));
        let (frame, render, buffer) = (find("knob_frame")?, find("knob_render")?, find("knob_buffer")?);
        let cpu = Cpu::new(&elf)?;
        Ok(Chip { cpu, frame, render, buffer, leaving: 0.0, elf })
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

    /// A tile is drawn while the one before it is sent. The last one may still
    /// be on its way in the next frame.
    pub fn frame(&mut self, now: u32, mut screen: Option<&mut Screen>) -> Frame {
        let (count, plan_us) = self.run(self.frame, &[now]);
        let mut cpu_us = plan_us + UPKEEP_US;
        let mut clock = cpu_us;
        let mut wire_us = 0.0;
        let mut wire_free = self.leaving;
        let mut pixels = 0;
        for i in 0..count {
            let (at, us) = self.run(self.render, &[i]);
            let rect: Vec<i32> =
                self.cpu.bytes(at, 16).chunks(4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).collect();
            let r = Rect { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] };
            clock = f64::max(clock + us, wire_free) + WINDOW_US;
            cpu_us += us;
            let send = r.area() as f64 * 2.0 / BYTES_PER_US;
            wire_us += send;
            wire_free = clock + send;
            pixels += r.area();
            if let Some(s) = &mut screen {
                let px = self.run(self.buffer, &[i]).0;
                let px: Vec<u16> = self
                    .cpu
                    .bytes(px, r.area() as usize * 2)
                    .chunks(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect();
                s.put(r, &px);
            }
        }
        let next = (clock / FRAME_US as f64).ceil() * FRAME_US as f64;
        self.leaving = f64::max(wire_free - next, 0.0);
        Frame { us: clock, cpu_us, wire_us, pixels, tiles: count }
    }

    pub fn start_profile(&mut self) {
        self.cpu.start_profile();
    }

    /// Where the cycles go and how many per frame, for a look at the code next
    /// to them.
    pub fn places(&self, frames: u64) -> String {
        self.cpu.profile_places().map(|(at, cycles)| format!("{at:08x} {}\n", cycles / frames)).collect()
    }

    pub fn profile(&self, frames: u64) -> String {
        let report = self.cpu.profile_report(&self.elf);
        let total: u64 = report.iter().map(|r| r.1).sum();
        let mut out = format!("{:>8.2} ms per frame\n", total as f64 / frames as f64 / MHZ / 1000.0);
        for (name, cycles) in report.iter().take(40) {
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
