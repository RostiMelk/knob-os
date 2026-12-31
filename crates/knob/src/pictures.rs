//! The pictures that come with it, unpacked once when it starts.

use alloc::boxed::Box;
use alloc::vec;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF};
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};
use shell::assets::{PACKED, PICTURES, unpacked};

/// Needs memory outside of the chip.
pub fn unpack() {
    // Drawing is quickest from a multiple of 16.
    let room: &'static mut [u128] = vec![0; (PICTURES * 2).div_ceil(16)].leak();
    // SAFETY: it's as large, more than aligned, and any bytes are a pixel.
    let px = unsafe { &mut *room.as_mut_ptr().cast::<[u16; PICTURES]>() };
    let bytes = unsafe { core::slice::from_raw_parts_mut(px.as_mut_ptr().cast::<u8>(), PICTURES * 2) };
    let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (how, _, n) = decompress(&mut Box::<DecompressorOxide>::default(), PACKED, bytes, 0, flags);
    assert!(how == TINFLStatus::Done && n == PICTURES * 2, "the pictures don't unpack: {how:?}, {n} bytes");
    unpacked(px);
}
