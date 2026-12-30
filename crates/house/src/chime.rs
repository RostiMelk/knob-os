//! The timer's sound, made up on the spot: a marimba going up a chord and
//! resting, over and over. A WAV, because every speaker plays those.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use shell::RING_MS;

pub const PATH: &str = "/timer.wav";

/// Where a speaker gets it from a knob at that address.
pub fn address(knob: Ipv4Addr) -> String {
    format!("http://{knob}{PATH}")
}

const RATE: usize = 22_050;
/// When each note starts, in milliseconds, and its pitch in Hz.
const NOTES: [(usize, u32); 7] =
    [(0, 523), (140, 659), (280, 784), (420, 1047), (840, 784), (980, 1047), (1120, 1319)];
const ROUND_MS: usize = 2_400;
pub const ROUNDS: usize = RING_MS as usize / ROUND_MS;
const NOTE_MS: usize = 1_100;

const fn samples(ms: usize) -> usize {
    ms * RATE / 1000
}

pub const LENGTH: usize = 44 + samples(ROUND_MS) * ROUNDS * 2;

pub fn head() -> [u8; 44] {
    wav(RATE, LENGTH)
}

/// The start of a WAV of that many bytes, up to where the sound begins. One
/// channel, 16 bits.
pub fn wav(rate: usize, length: usize) -> [u8; 44] {
    let mut h = *b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\0\0\0\0\0\0\0\0\x02\0\x10\0data\0\0\0\0";
    let mut put = |at: usize, v: usize| h[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
    put(4, length - 8);
    put(24, rate);
    put(28, rate * 2);
    put(40, length - 44);
    h
}

/// One time through, as 16-bit samples. Send it `ROUNDS` times.
pub fn round() -> Vec<u8> {
    let mut mix = alloc::vec![0i32; samples(ROUND_MS)];
    for (at, pitch) in NOTES {
        // A bar rings at its pitch, and briefly at close to four times that.
        for (times, loud, fades) in [(1, 9_000, 7), (4, 2_600, 9), (10, 700, 10)] {
            let step = (pitch as u64 * times * 65_536 * 256 / RATE as u64) as u32;
            let (mut turn, mut level) = (0u32, loud << 12);
            for (i, out) in mix.iter_mut().skip(samples(at)).take(samples(NOTE_MS)).enumerate() {
                // In over a millisecond or so, or it clicks.
                let soft = (i as i32).min(32);
                *out += (shell::gfx::trig::sin((turn >> 8) as u16) as i32 * (level >> 12) >> 14) * soft >> 5;
                turn = turn.wrapping_add(step);
                if i & 15 == 0 {
                    level -= level >> fades;
                }
            }
        }
    }
    mix.iter().flat_map(|s| ((*s).clamp(-32_768, 32_767) as i16).to_le_bytes()).collect()
}
