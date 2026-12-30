//! Covers, from a JPEG to what the renderer draws.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use shell::gfx::Image;
use shell::services::Cover;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// As wide and high as a cover is drawn.
pub const SIZE: usize = shell::TILE as usize;
const THUMB: usize = shell::THUMB as usize;
/// The one shown, the two next to it, and those they're replacing.
const KEPT: usize = 6;

/// Pixels the interface may be reading. A place is only used again once
/// several covers have come after it.
pub struct Album {
    places: [Option<&'static mut [u16]>; KEPT],
    names: [String; KEPT],
    next: usize,
}

impl Default for Album {
    fn default() -> Self {
        Album { places: [const { None }; KEPT], names: [const { String::new() }; KEPT], next: 0 }
    }
}

impl Album {
    fn image(&self, i: usize) -> Option<Image> {
        Some(image(self.places[i].as_deref()?, SIZE))
    }

    pub fn find(&self, name: &str) -> Option<Image> {
        self.image(self.names.iter().position(|n| n == name)?)
    }

    /// Keeps the cover in a JPEG, cut to a square.
    pub fn add(&mut self, name: &str, jpeg: &[u8]) -> Option<Image> {
        let i = self.next;
        let px = self.places[i].get_or_insert_with(|| Box::leak(vec![0; SIZE * SIZE].into_boxed_slice()));
        // Half drawn is still not the old one.
        self.names[i].clear();
        shrink(jpeg, px)?;
        self.names[i] = name.into();
        self.next = (i + 1) % KEPT;
        self.image(i)
    }
}

/// The covers of everything there is to choose from.
#[derive(Default)]
pub struct Shelf(Vec<(String, &'static mut [u16])>);

impl Shelf {
    /// Keeps the cover in a JPEG, in place of one that isn't `wanted`.
    pub fn put(&mut self, name: &str, jpeg: &[u8], wanted: &[&str]) -> Option<Image> {
        let free = self.0.iter().position(|(n, _)| !wanted.contains(&n.as_str()));
        let i = free.unwrap_or_else(|| {
            self.0.push((String::new(), Box::leak(vec![0; SIZE * SIZE].into_boxed_slice())));
            self.0.len() - 1
        });
        let (n, px) = &mut self.0[i];
        n.clear();
        shrink(jpeg, px)?;
        n.push_str(name);
        self.find(name)
    }

    pub fn find(&self, name: &str) -> Option<Image> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, px)| image(px, SIZE))
    }
}

/// Covers of songs someone looks through, large and small.
#[derive(Default)]
pub struct Sleeves(Vec<Sleeve>);

struct Sleeve {
    name: String,
    large: &'static mut [u16],
    small: &'static mut [u16],
}

impl Sleeves {
    pub fn find(&self, name: &str) -> Option<Cover> {
        let s = self.0.iter().find(|s| s.name == name)?;
        Some(Cover { large: image(s.large, SIZE), small: image(s.small, THUMB) })
    }

    /// Keeps the cover in a JPEG, in place of one that isn't `wanted`.
    pub fn put(&mut self, name: &str, jpeg: &[u8], wanted: &[String]) -> Option<Cover> {
        let i = self.0.iter().position(|s| !wanted.contains(&s.name)).unwrap_or_else(|| {
            let some = |side: usize| Box::leak(vec![0; side * side].into_boxed_slice());
            self.0.push(Sleeve { name: String::new(), large: some(SIZE), small: some(THUMB) });
            self.0.len() - 1
        });
        let s = &mut self.0[i];
        s.name.clear();
        let picture = decode(jpeg)?;
        picture.shrink(SIZE, s.large);
        picture.shrink(THUMB, s.small);
        s.name.push_str(name);
        self.find(name)
    }
}

/// `px` is never given back, though it can be drawn over.
fn image(px: &[u16], side: usize) -> Image {
    // SAFETY: the same memory.
    let px = unsafe { core::slice::from_raw_parts(px.as_ptr().cast::<u8>(), px.len() * 2) };
    Image::new(side as u16, side as u16, px)
}

fn shrink(jpeg: &[u8], out: &mut [u16]) -> Option<()> {
    decode(jpeg)?.shrink(SIZE, out);
    Some(())
}

struct Picture {
    rgb: Vec<u8>,
    w: usize,
    h: usize,
}

fn decode(jpeg: &[u8]) -> Option<Picture> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB).set_max_width(2048).set_max_height(2048);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgb = d.decode().ok()?;
    let (w, h) = d.dimensions()?;
    Some(Picture { rgb, w, h })
}

impl Picture {
    /// Its middle, `to` px wide and high. Every new pixel is the average of
    /// what it covers.
    fn shrink(&self, to: usize, out: &mut [u16]) {
        let Picture { rgb, w, h } = self;
        let (w, h) = (*w, *h);
        let side = w.min(h);
        let (left, top) = ((w - side) / 2, (h - side) / 2);
        // From where to where a new pixel goes, in 256ths of an old one.
        let span = |i: usize| (i * side * 256 / to, ((i + 1) * side * 256 / to).max(i * side * 256 / to + 1));
        let covered = |(from, to): (usize, usize), i: usize| (to.min((i + 1) * 256) - from.max(i * 256)) as u32;
        for (y, row) in out.chunks_exact_mut(to).enumerate() {
            let ys = span(y);
            for (x, px) in row.iter_mut().enumerate() {
                let xs = span(x);
                let (mut sum, mut weight) = ([0u32; 3], 0);
                for sy in ys.0 / 256..ys.1.div_ceil(256) {
                    for sx in xs.0 / 256..xs.1.div_ceil(256) {
                        let part = covered(ys, sy) * covered(xs, sx) / 256;
                        let at = ((top + sy) * w + left + sx) * 3;
                        (0..3).for_each(|c| sum[c] += rgb[at + c] as u32 * part);
                        weight += part;
                    }
                }
                let [r, g, b] = sum.map(|c| c / weight.max(1));
                *px = shell::gfx::rgb(r << 16 | g << 8 | b);
            }
        }
    }
}

/// Where to get the same picture with less to download and decode, and
/// without a secret handshake for something that isn't secret.
pub fn lighter(url: &str) -> String {
    match url.strip_prefix("https://i.scdn.co/image/ab67616d0000b273") {
        Some(id) => alloc::format!("http://i.scdn.co/image/ab67616d00001e02{id}"),
        None => url.into(),
    }
}
