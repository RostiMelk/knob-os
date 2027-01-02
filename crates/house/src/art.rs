//! Covers, from a JPEG to what the renderer draws.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use shell::Cover;
use shell::gfx::{BAYER, Image, rgb};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::aside::aside;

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

/// Pixels the interface can look at for as long as it likes: they're never
/// given back, though they can be drawn over.
pub struct Frame {
    px: &'static mut [u16],
    side: usize,
}

impl Frame {
    pub fn new(side: usize) -> Frame {
        Frame { px: Box::leak(vec![0; side * side].into_boxed_slice()), side }
    }

    pub fn px(&mut self) -> &mut [u16] {
        self.px
    }

    pub fn image(&self) -> Image {
        // SAFETY: the same memory, which stays.
        let px = unsafe { core::slice::from_raw_parts(self.px.as_ptr(), self.px.len()) };
        Image::new(self.side as u16, self.side as u16, px)
    }
}

/// The covers of everything there is to choose from, or everyone's faces.
pub struct Shelf {
    all: Vec<(String, Vec<Frame>)>,
    sides: &'static [usize],
}

impl Default for Shelf {
    fn default() -> Shelf {
        Shelf { all: Vec::new(), sides: &[SIZE] }
    }
}

impl Shelf {
    /// Has them as small as in a list, too.
    pub fn of_faces() -> Shelf {
        Shelf { sides: &[SIZE, THUMB], ..Shelf::default() }
    }

    /// Keeps the cover in a JPEG, in place of one that isn't `wanted`.
    pub fn put(&mut self, name: &str, jpeg: &[u8], wanted: &[&str]) -> Option<Image> {
        let picture = decode(jpeg)?;
        let free = self.all.iter().position(|(n, _)| !wanted.contains(&n.as_str()));
        let i = free.unwrap_or_else(|| {
            self.all.push((String::new(), self.sides.iter().map(|side| Frame::new(*side)).collect()));
            self.all.len() - 1
        });
        let (n, frames) = &mut self.all[i];
        *n = name.into();
        frames.iter_mut().for_each(|frame| picture.shrink(frame));
        self.find(name)
    }

    fn sizes(&self, name: &str) -> Option<&[Frame]> {
        self.all.iter().find(|(n, _)| n == name).map(|(_, frames)| frames.as_slice())
    }

    pub fn find(&self, name: &str) -> Option<Image> {
        self.sizes(name)?.first().map(Frame::image)
    }

    pub fn face(&self, name: &str) -> Option<Cover> {
        let [large, small] = self.sizes(name)? else { return None };
        Some(Cover { small: small.image(), large: Some(large.image()) })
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
/// Of those, as many as also have a large one: they take eight times the room.
/// Still more than the interface can hold on to.
const LARGE: usize = shell::MAX_SONGS + 8;

struct Sleeve {
    name: String,
    used: u32,
    small: Pixels,
    large: Pixels,
}

#[derive(Default)]
struct Pixels {
    frame: Option<Frame>,
    filled: bool,
}

impl Pixels {
    fn draw(&mut self, picture: &Picture, side: usize) {
        picture.shrink(self.frame.get_or_insert_with(|| Frame::new(side)));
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
        let pixels = match size {
            Size::Large => &s.large,
            Size::Small => &s.small,
        };
        let image = pixels.frame.as_ref().filter(|_| pixels.filled)?.image();
        self.clock += 1;
        s.used = self.clock;
        Some(image)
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
        let large = picture.w.min(picture.h) >= SIZE;
        if large && self.all[i].large.frame.is_none() {
            self.all[i].large.frame = self.spare_large();
        }
        let s = &mut self.all[i];
        self.clock += 1;
        s.used = self.clock;
        if !s.small.filled {
            s.small.draw(&picture, THUMB);
        }
        if !s.large.filled && large {
            s.large.draw(&picture, SIZE);
        }
        Some(())
    }

    /// The one that wasn't looked at for longest, once there are enough.
    fn spare_large(&mut self) -> Option<Frame> {
        if self.all.iter().filter(|s| s.large.frame.is_some()).count() < LARGE {
            return None;
        }
        let old = self.all.iter_mut().filter(|s| s.large.frame.is_some() && !self.kept.contains(&s.name)).min_by_key(|s| s.used)?;
        core::mem::take(&mut old.large).frame
    }
}

/// One as large as each frame, for looking at from up close: the few colors the
/// screen has are mixed, or a sky would show stripes.
pub fn photo(jpeg: &[u8], frames: [&mut Frame; 2]) -> Option<()> {
    let picture = decode(jpeg)?;
    for frame in frames {
        picture.fill(frame, |x, y, c| {
            let dot = BAYER[y & 3][x & 3] as u32;
            let [r, g, b] = [(c[0], 2), (c[1], 4), (c[2], 2)].map(|(v, part)| (v + dot / part).min(255));
            rgb(r << 16 | g << 8 | b)
        });
    }
    Some(())
}

struct Picture {
    rgb: Vec<u8>,
    w: usize,
    h: usize,
}

fn decode(jpeg: &[u8]) -> Option<Picture> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB).set_max_width(2048).set_max_height(2048);
    aside(|| {
        let mut d = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
        let rgb = d.decode().ok()?;
        let (w, h) = d.dimensions()?;
        Some(Picture { rgb, w, h })
    })
}

impl Picture {
    fn shrink(&self, frame: &mut Frame) {
        self.fill(frame, |_, _, [r, g, b]| rgb(r << 16 | g << 8 | b));
    }

    /// Its middle, as large as the frame. `color` gets where each pixel goes, and
    /// how much there is of red, green and blue.
    fn fill(&self, frame: &mut Frame, color: impl Fn(usize, usize, [u32; 3]) -> u16) {
        let to = frame.side;
        let Picture { rgb, w, h } = self;
        let (w, h) = (*w, *h);
        let side = w.min(h);
        let (left, top) = ((w - side) / 2, (h - side) / 2);
        // From where to where a new pixel goes, in 256ths of an old one.
        let span = |i: usize| (i * side * 256 / to, ((i + 1) * side * 256 / to).max(i * side * 256 / to + 1));
        let covered = |(from, to): (usize, usize), i: usize| (to.min((i + 1) * 256) - from.max(i * 256)) as u32;
        for (y, row) in frame.px.chunks_exact_mut(to).enumerate() {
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
                *px = color(x, y, sum.map(|c| c / weight.max(1)));
            }
        }
    }
}
