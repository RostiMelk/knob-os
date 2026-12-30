//! An ESP32-S3 core in software: it runs the firmware's own Xtensa machine
//! code and counts the cycles it would take, so rendering cost can be measured
//! and optimized without a board on the desk.
//!
//! Timing follows published measurements (see `Timing`). Instructions issue in
//! order, one per cycle, waiting for operands that aren't ready yet; external
//! memory goes through modeled caches. Not modeled: contention with the other
//! core, with Wi-Fi, or between DMA and the CPU for internal SRAM.

pub mod cache;
mod cpu;
pub mod decode;
pub mod elf;
pub mod pie;

pub use cpu::{Cpu, Fault, Stats, Timing};
