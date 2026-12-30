//! Pictures of the sky, painted by `scripts/gen_weather_art.py`: as JPEGs all
//! of them together take less room than one does on the screen.

use shell::gfx::{H, W};
use shell::services::Sky;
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

/// Several kinds of weather share one.
pub fn picture(sky: Sky, night: bool) -> &'static [u8] {
    match (sky, night) {
        (Sky::Clear | Sky::Fair, false) => sky!("clear-day"),
        (Sky::Clear | Sky::Fair, true) => sky!("clear-night"),
        (Sky::Partly, false) => sky!("partly-day"),
        (Sky::Cloudy, false) => sky!("cloudy-day"),
        (Sky::Partly | Sky::Cloudy, true) => sky!("cloudy-night"),
        (Sky::Fog, _) => sky!("fog"),
        (Sky::Drizzle | Sky::Rain | Sky::Showers, false) => sky!("rain-day"),
        (Sky::Drizzle | Sky::Rain | Sky::Showers, true) => sky!("rain-night"),
        (Sky::Thunder, _) => sky!("thunder"),
        (Sky::Snow | Sky::SnowShowers | Sky::Sleet, false) => sky!("snow-day"),
        (Sky::Snow | Sky::SnowShowers | Sky::Sleet, true) => sky!("snow-night"),
    }
}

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
