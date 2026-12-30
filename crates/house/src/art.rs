//! Covers, from a JPEG to what the renderer draws.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use shell::gfx::Image;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// As wide and high as a cover is drawn.
pub const SIZE: usize = shell::TILE as usize;
const THUMB: usize = shell::THUMB as usize;

/// How large a cover is wanted.
#[derive(Clone, Copy, PartialEq)]
pub enum Size {
    Large,
    /// As in a list.
    Small,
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

/// Covers of songs. More than are ever on the screen, so what's drawn over is
/// long gone from it.
#[derive(Default)]
pub struct Sleeves {
    all: Vec<Sleeve>,
    /// Those that play, and played before: they can be on the screen for hours.
    kept: [String; 2],
    clock: u32,
}

const SLEEVES: usize = 96;

struct Sleeve {
    name: String,
    used: u32,
    small: Pixels,
    large: Pixels,
}

#[derive(Default)]
struct Pixels {
    px: Option<&'static mut [u16]>,
    filled: bool,
}

impl Pixels {
    fn draw(&mut self, picture: &Picture, side: usize) {
        let px = self.px.get_or_insert_with(|| Box::leak(vec![0; side * side].into_boxed_slice()));
        picture.shrink(side, px);
        self.filled = true;
    }
}

impl Sleeves {
    pub fn keep(&mut self, name: &str) {
        if self.kept[0] != name {
            self.kept.swap(0, 1);
            self.kept[0] = name.into();
        }
    }

    pub fn find(&mut self, name: &str, size: Size) -> Option<Image> {
        let s = self.all.iter_mut().find(|s| s.name == name)?;
        let (pixels, side) = match size {
            Size::Large => (&s.large, SIZE),
            Size::Small => (&s.small, THUMB),
        };
        let px = pixels.px.as_deref().filter(|_| pixels.filled)?;
        self.clock += 1;
        s.used = self.clock;
        Some(image(px, side))
    }

    /// Keeps the cover in a JPEG, in as many sizes as it's good for.
    pub fn put(&mut self, name: &str, jpeg: &[u8]) -> Option<()> {
        let picture = decode(jpeg)?;
        let i = self.all.iter().position(|s| s.name == name).unwrap_or_else(|| {
            let old = (self.all.iter().enumerate()).filter(|(_, s)| !self.kept.contains(&s.name)).min_by_key(|(_, s)| s.used);
            let i = match old {
                Some((i, _)) if self.all.len() >= SLEEVES => i,
                _ => {
                    self.all.push(Sleeve { name: String::new(), used: 0, small: Pixels::default(), large: Pixels::default() });
                    self.all.len() - 1
                }
            };
            let s = &mut self.all[i];
            s.name = name.into();
            (s.small.filled, s.large.filled) = (false, false);
            i
        });
        let s = &mut self.all[i];
        self.clock += 1;
        s.used = self.clock;
        if !s.small.filled {
            s.small.draw(&picture, THUMB);
        }
        if !s.large.filled && picture.w.min(picture.h) >= SIZE {
            s.large.draw(&picture, SIZE);
        }
        Some(())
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
/// without a secret handshake for something that isn't secret: that takes five
/// times as long as the picture.
pub fn lighter(url: &str, size: Size) -> String {
    // What Spotify calls an album's cover starts with how large it is.
    const ALBUM: &str = "/image/ab67616d0000";
    let Some((host, path)) = url.strip_prefix("https://").or(url.strip_prefix("http://")).and_then(|u| u.split_at_checked(u.find('/')?)) else {
        return url.into();
    };
    if !(host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com")) {
        return url.into();
    }
    let side = if size == Size::Small { "4851" } else { "1e02" };
    match path.strip_prefix(ALBUM).and_then(|rest| rest.get(4..)) {
        Some(id) => alloc::format!("http://{host}{ALBUM}{side}{id}"),
        None => alloc::format!("http://{host}{path}"),
    }
}
