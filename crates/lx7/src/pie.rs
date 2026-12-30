//! PIE (the ESP32-S3's 128-bit vector extension): decoding and lane
//! arithmetic. Match/mask pairs were read back from Espressif's assembler.

use crate::decode::{Insn, Op};

const fn pick(w: u32, bits: [u32; 3]) -> u8 {
    ((w >> bits[0] & 1) | (w >> bits[1] & 1) << 1 | (w >> bits[2] & 1) << 2) as u8
}

const QU: [u32; 3] = [15, 20, 21];

pub fn decode24(w: u32) -> Option<Insn> {
    let w = w & 0xff_ffff;
    let a = (w >> 4 & 15) as u8;
    let i = |op, r, s, t, imm| Some(Insn { op, len: 3, r, s, t, imm });
    let imm8 = |scale: i32| ((((w >> 8 & 0x7f) | (w >> 22 & 1) << 7) << 24) as i32 >> 24) * scale;
    let qu = pick(w, QU);

    let load = match w & 0x8f_000f {
        0x83_0004 => Some((Op::Vld128ip, 16)),
        0x8a_0004 => Some((Op::Vst128ip, 16)),
        0x89_0004 => Some((Op::VldL64ip, 8)),
        0x88_0004 => Some((Op::VldH64ip, 8)),
        0x84_0004 => Some((Op::VstL64ip, 8)),
        0x81_0004 => Some((Op::Ld128usarip, 16)),
        _ => None,
    };
    if let Some((op, scale)) = load {
        return i(op, qu, a, 0, imm8(scale));
    }
    if w & 0xcf_000f == 0x85_0004 {
        return i(Op::Vldbc16ip, qu, a, 0, ((w >> 8 & 0x7f) * 2) as i32);
    }
    if w & 0xcf_7f0f == 0xcd_7304 {
        return i(Op::Vldbc16, qu, a, 0, 0);
    }
    if w & 0xcf_0f8f == 0xcc_0304 {
        return i(Op::SrcQ, pick(w, [4, 5, 6]), pick(w, [12, 13, 14]), qu, 0);
    }
    if w & 0xcf_7fff == 0xcd_7fa4 {
        return i(Op::ZeroQ, qu, 0, 0, 0);
    }
    let (lx, ly) = (pick(w, [4, 6, 7]), pick(w, [5, 10, 11]));
    if w & 0xcf_7f2f == 0xcd_7f04 {
        return i(Op::Notq, qu, lx, 0, 0);
    }
    match w & 0xcf_730f {
        0xcd_3004 => return i(Op::Andq, qu, lx, ly, 0),
        0xcd_7004 => return i(Op::Orq, qu, lx, ly, 0),
        0xcd_3104 => return i(Op::Xorq, qu, lx, ly, 0),
        0xcd_3204 => return i(Op::Movi32Q, qu, a, 0, (w >> 10 & 3) as i32),
        _ => {}
    }
    let (qx, qy) = (pick(w, [8, 9, 10]), pick(w, [11, 12, 14]));
    match w & 0xcf_20ff {
        0x8e_20a4 => return i(Op::VmulU16, qu, qx, qy, 0),
        0x8e_2084 => return i(Op::VmulS16, qu, qx, qy, 0),
        0x8e_0064 => return i(Op::VaddsS16, qu, qx, qy, 0),
        0x8e_20d4 => return i(Op::VsubsS16, qu, qx, qy, 0),
        0x8e_2054 => return i(Op::VminS16, qu, qx, qy, 0),
        _ => {}
    }
    let q0 = pick(w, [12, 13, 14]);
    match w & 0xcf_0fff {
        0xcc_03d4 => return i(Op::Vzip8, q0, 0, qu, 0),
        0xcc_03a4 => return i(Op::Vunzip8, q0, 0, qu, 0),
        0xcc_03b4 => return i(Op::Vzip16, q0, 0, qu, 0),
        0xcc_0384 => return i(Op::Vunzip16, q0, 0, qu, 0),
        _ => {}
    }
    if w & 0xff_a0ff == 0x1a_0084 {
        return i(Op::VmulasS16Accx, 0, qx, qy, 0);
    }
    (w == 0x25_0804).then_some(Insn { op: Op::ZeroAccx, len: 3, ..Insn::default() })
}

/// The 32-bit fused forms aren't used by the renderer.
pub fn decode32(_w: u32) -> Option<Insn> {
    None
}

pub fn lanes16(q: u128) -> [u16; 8] {
    core::array::from_fn(|i| (q >> (16 * i)) as u16)
}

pub fn from16(l: [u16; 8]) -> u128 {
    l.iter().rev().fold(0, |acc, &v| acc << 16 | v as u128)
}

pub fn map16(a: u128, b: u128, f: impl Fn(u16, u16) -> u16) -> u128 {
    let (a, b) = (lanes16(a), lanes16(b));
    from16(core::array::from_fn(|i| f(a[i], b[i])))
}

pub fn zip8(a: u128, b: u128) -> (u128, u128) {
    let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
    let all: [u8; 32] = core::array::from_fn(|i| if i & 1 == 0 { a[i / 2] } else { b[i / 2] });
    split(all)
}

pub fn unzip8(a: u128, b: u128) -> (u128, u128) {
    let mut all = [0u8; 32];
    all[..16].copy_from_slice(&a.to_le_bytes());
    all[16..].copy_from_slice(&b.to_le_bytes());
    split(core::array::from_fn(|i| if i < 16 { all[i * 2] } else { all[(i - 16) * 2 + 1] }))
}

pub fn zip16(a: u128, b: u128) -> (u128, u128) {
    let (a, b) = (lanes16(a), lanes16(b));
    let at = |i: usize| if i & 1 == 0 { a[i / 2] } else { b[i / 2] };
    (from16(core::array::from_fn(at)), from16(core::array::from_fn(|i| at(i + 8))))
}

pub fn unzip16(a: u128, b: u128) -> (u128, u128) {
    let (a, b) = (lanes16(a), lanes16(b));
    let at = |i: usize| if i < 8 { a[i] } else { b[i - 8] };
    (from16(core::array::from_fn(|i| at(i * 2))), from16(core::array::from_fn(|i| at(i * 2 + 1))))
}

fn split(b: [u8; 32]) -> (u128, u128) {
    let half = |o: usize| u128::from_le_bytes(core::array::from_fn(|i| b[o + i]));
    (half(0), half(16))
}
