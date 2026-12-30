//! Bytes as letters.

use alloc::string::String;
use alloc::vec::Vec;

const USUAL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const IN_ADDRESSES: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn letters(bytes: &[u8], all: &[u8; 64]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for some in bytes.chunks(3) {
        let n = some.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - some.len()));
        (0..=some.len()).for_each(|i| out.push(all[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

pub fn encode(bytes: &[u8]) -> String {
    let mut out = letters(bytes, USUAL);
    while out.len() % 4 != 0 {
        out.push('=');
    }
    out
}

/// The kind that can be in an address.
pub fn for_address(bytes: &[u8]) -> String {
    letters(bytes, IN_ADDRESSES)
}

/// Adds what's in there to `out`, up to the first letter that can't be.
pub fn decode(text: &str, out: &mut Vec<u8>) {
    let (mut n, mut bits) = (0u32, 0);
    for b in text.bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return,
        };
        (n, bits) = (n << 6 | value as u32, bits + 6);
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
}
