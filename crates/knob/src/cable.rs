//! Trying things from a computer, one command a line:
//!
//! ```text
//! turn 3         what a hand does: also `down 180 180`, `move 180 60` and `up`.
//!                From then on nothing reaches the speakers, until the knob
//!                starts over.
//! picture        of the screen
//! memory         how much of it is free
//! restart
//! ```

use esp_hal::Blocking;
use esp_hal::uart::UartRx;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;
use gfx::Rect;
use shell::Input;

pub enum Command {
    Input(Input),
    Picture,
    Memory,
    Restart,
}

pub struct Cable {
    usb: UsbSerialJtag<'static, Blocking>,
    /// Which of the two the cable reaches depends on the board.
    other: UartRx<'static, Blocking>,
    line: [u8; 32],
    n: usize,
}

impl Cable {
    pub fn new(p: crate::Cable<'static>) -> Cable {
        let usb = UsbSerialJtag::new(p.usb, p.plus, p.minus, Default::default()).unwrap();
        let other = UartRx::new(p.uart, Default::default()).unwrap().with_rx(p.receive);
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
    let what = words.next()?;
    let mut number = || words.next()?.parse::<i32>().ok();
    Some(match what {
        "turn" => Command::Input(Input::Turn(number()?)),
        "down" => Command::Input(Input::Down { x: number()?, y: number()? }),
        "move" => Command::Input(Input::Move { x: number()?, y: number()? }),
        "up" => Command::Input(Input::Up),
        "picture" => Command::Picture,
        "memory" => Command::Memory,
        "restart" => Command::Restart,
        _ => return None,
    })
}
