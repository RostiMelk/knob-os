//! One color for a whole picture.

use gfx::Image;

use crate::stage::PLAIN;

/// Of a picture of the sky, which is mostly one color.
pub fn average(image: &Image) -> u16 {
    let (mut sum, mut n) = ([0u32; 3], 0);
    for px in image.px.as_chunks::<2>().0.iter().step_by(61) {
        let c = u16::from_ne_bytes(*px) as u32;
        (0..3).for_each(|i| sum[i] += [c >> 11, c >> 5 & 63, c & 31][i]);
        n += 1;
    }
    let [r, g, b] = sum.map(|v| (v / n.max(1)) as u16);
    r << 11 | g << 5 | b
}

/// The most vivid color there's a good amount of, as dark as the stations'.
pub fn tint(art: &Image) -> u16 {
    let colors = || {
        art.px.as_chunks::<2>().0.iter().step_by(3).filter_map(|px| {
            let c = u16::from_ne_bytes(*px) as u32;
            let rgb = [c >> 11, c >> 6 & 31, c & 31];
            let (most, least) = (*rgb.iter().max()?, *rgb.iter().min()?);
            // Nearly black says nothing. A red logo on a white sleeve is red.
            let kind = rgb.iter().fold(0, |k, v| k << 3 | v >> 2) as usize;
            (most >= 3).then_some((kind, rgb, 1 + (most - least) * 8))
        })
    };
    let mut weights = [0u32; 512];
    colors().for_each(|(kind, _, weight)| weights[kind] += weight);
    let best = (0..512).max_by_key(|k| weights[*k]).unwrap_or(0);
    let mut sum = [0; 3];
    colors().filter(|c| c.0 == best).for_each(|(_, rgb, weight)| (0..3).for_each(|i| sum[i] += rgb[i] * weight));
    let most = sum.into_iter().max().unwrap_or(0) / 0x28;
    if most == 0 {
        return PLAIN;
    }
    let [r, g, b] = sum.map(|v| (v / most).min(0x28));
    gfx::rgb(r << 16 | g << 8 | b)
}
