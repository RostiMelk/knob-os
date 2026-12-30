//! Trying things from a computer, one command a line:
//!
//! ```text
//! m, 1, 2      play all scenarios, or half of them, and measure
//! i KIND A B   what a hand does: see `image::Knob::input`. From then on nothing
//!              reaches the speakers, until the knob starts over.
//! p            a picture of the screen
//! r            start over
//! f            how much memory is free
//! ```

use esp_hal::Blocking;
use esp_hal::uart::UartRx;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;
use gfx::Rect;

pub enum Command {
    Measure { from: usize, every: usize },
    Input(u32, i32, i32),
    Picture,
    Restart,
    Free,
}

pub struct Cable {
    usb: UsbSerialJtag<'static, Blocking>,
    /// Which of the two the cable reaches depends on the board.
    other: UartRx<'static, Blocking>,
    line: [u8; 32],
    n: usize,
}

impl Cable {
    pub fn new(usb: UsbSerialJtag<'static, Blocking>, other: UartRx<'static, Blocking>) -> Cable {
        Cable { usb, other, line: [0; 32], n: 0 }
    }

    pub fn command(&mut self) -> Option<Command> {
        loop {
            let mut c = [0];
            let some = self.usb.read_buffered(&mut c).unwrap_or(0) + self.other.read_buffered(&mut c).unwrap_or(0);
            if some == 0 {
                return None;
            }
            if c == *b"\n" {
                let n = core::mem::take(&mut self.n);
                return parse(core::str::from_utf8(&self.line[..n]).ok()?);
            }
            if self.n < self.line.len() {
                self.line[self.n] = c[0];
                self.n += 1;
            }
        }
    }

    /// A part of the picture, after a line that says where it goes.
    pub fn send(&mut self, r: Rect, px: &[u16]) {
        esp_println::println!("tile {} {} {} {}", r.x0, r.y0, r.x1, r.y1);
        // SAFETY: pixels are plain numbers.
        let mut bytes = unsafe { core::slice::from_raw_parts(px.as_ptr().cast::<u8>(), r.area() as usize * 2) };
        while !bytes.is_empty() {
            match self.usb.write(bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(_) => return,
            }
        }
        _ = self.usb.flush();
    }
}

fn parse(line: &str) -> Option<Command> {
    let mut words = line.split(' ');
    Some(match words.next()? {
        "m" => Command::Measure { from: 0, every: 1 },
        "1" => Command::Measure { from: 0, every: 2 },
        "2" => Command::Measure { from: 1, every: 2 },
        "p" => Command::Picture,
        "r" => Command::Restart,
        "f" => Command::Free,
        "i" => {
            let mut number = || words.next()?.parse::<i32>().ok();
            Command::Input(number()? as u32, number()?, number()?)
        }
        _ => return None,
    })
}
