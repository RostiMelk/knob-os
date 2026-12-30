//! What a phone's camera can read.

use alloc::boxed::Box;
use alloc::format;
use core::net::Ipv4Addr;

use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};
use shell::gfx::Code;

use crate::net::Net;

/// "Join this network."
pub fn network(name: &str, key: &str) -> Code {
    draw(&format!("WIFI:T:WPA;S:{name};P:{key};;"))
}

/// Leads phones to one of the knob's own pages, wherever the knob is.
pub struct Lead {
    page: &'static str,
    at: Option<Ipv4Addr>,
}

impl Lead {
    pub fn new(page: &'static str) -> Lead {
        Lead { page, at: None }
    }

    /// Another code, if the knob got another address.
    pub fn new_one(&mut self, net: &impl Net) -> Option<&'static Code> {
        let us = net.address().filter(|us| self.at != Some(*us))?;
        self.at = Some(us);
        // Leaked, as the interface may keep it. It's rarely a new address.
        Some(Box::leak(Box::new(draw(&format!("http://{us}{}", self.page)))))
    }
}

/// For our own texts, which are short.
pub fn draw(text: &str) -> Code {
    const V: Version = Version::new(6);
    let (mut a, mut b) = ([0; V.buffer_len()], [0; V.buffer_len()]);
    let code = QrCode::encode_text(text, &mut a, &mut b, QrCodeEcc::Medium, Version::MIN, V, None, true)
        .expect("it's short");
    let side = code.size();
    let mut rows = [0; 41];
    for (y, row) in rows.iter_mut().enumerate().take(side as usize) {
        *row = (0..side).filter(|x| code.get_module(*x, y as i32)).fold(0, |row, x| row | 1 << x);
    }
    Code { side: side as u8, rows }
}
