#![no_std]
//! Pictures of the sky. As JPEGs all of them together take less room than one
//! does on the screen.

use gfx::{H, W};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

pub const PIXELS: usize = (W * H) as usize;

macro_rules! sky {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/skies/", $name, ".jpg"))
    };
}

pub const CLEAR_DAY: &[u8] = sky!("clear-day");
pub const CLEAR_NIGHT: &[u8] = sky!("clear-night");
pub const PARTLY_DAY: &[u8] = sky!("partly-day");
pub const CLOUDY_DAY: &[u8] = sky!("cloudy-day");
pub const CLOUDY_NIGHT: &[u8] = sky!("cloudy-night");
pub const FOG: &[u8] = sky!("fog");
pub const RAIN_DAY: &[u8] = sky!("rain-day");
pub const RAIN_NIGHT: &[u8] = sky!("rain-night");
pub const THUNDER: &[u8] = sky!("thunder");
pub const SNOW_DAY: &[u8] = sky!("snow-day");
pub const SNOW_NIGHT: &[u8] = sky!("snow-night");

/// Each pixel's place in the order they round up in, so that a slow change of
/// color doesn't turn into bands.
const ORDER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// `out` is `PIXELS` long.
pub fn paint(jpeg: &[u8], out: &mut [u16]) -> Option<()> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgb = d.decode().ok()?;
    if d.dimensions()? != (W as usize, H as usize) || out.len() != PIXELS {
        return None;
    }
    for (i, (to, px)) in out.iter_mut().zip(rgb.as_chunks::<3>().0).enumerate() {
        let lift = ORDER[i / W as usize % 4][i % W as usize % 4] as u32 * 2 + 1;
        // Up by less than one step of what the screen can show.
        let part = |v: u8, most: u32| (v as u32 * most * 32 + lift * 255) / (255 * 32);
        *to = (part(px[0], 31) << 11 | part(px[1], 63) << 5 | part(px[2], 31)) as u16;
    }
    Some(())
}
