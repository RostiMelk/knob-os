//! What a phone's camera can read.

use alloc::format;

use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};
use shell::gfx::Code;

/// "Join this network."
pub fn network(name: &str, key: &str) -> Code {
    draw(&format!("WIFI:T:WPA;S:{name};P:{key};;"))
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
