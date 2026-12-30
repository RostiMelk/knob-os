//! Xtensa LX7 decoder: the subset LLVM emits for the ESP32-S3 plus the PIE
//! vector instructions the renderer's kernels use. `tests/objdump.rs` checks
//! it against Espressif's own disassembler over a whole firmware image.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
#[rustfmt::skip]
pub enum Op {
    #[default] Undecoded, Illegal,
    L32r, L8ui, L16ui, L16si, L32i, S8i, S16i, S32i, Movi, Addi, Addmi, S32c1i,
    Lsi, Ssi, Lsiu, Ssiu, Lsx, Ssx, Lsxu, Ssxu,
    Call0, Call4, Call8, Call12, Callx0, Callx4, Callx8, Callx12, J, Jx, Ret, Retw, Entry, Movsp,
    Beqz, Bnez, Bltz, Bgez, Beqi, Bnei, Blti, Bgei, Bltui, Bgeui, Bf, Bt,
    Loop, Loopnez, Loopgtz,
    Bnone, Beq, Blt, Bltu, Ball, Bbc, Bbci, Bany, Bne, Bge, Bgeu, Bnall, Bbs, Bbsi,
    And, Or, Xor, Add, Addx2, Addx4, Addx8, Sub, Subx2, Subx4, Subx8, Neg, Abs,
    Ssr, Ssl, Ssa8l, Ssa8b, Ssai, Nsa, Nsau,
    Slli, Srai, Srli, Src, Srl, Sll, Sra, Mul16u, Mul16s,
    Salt, Saltu, Mull, Muluh, Mulsh, Quou, Quos, Remu, Rems,
    Rsr, Wsr, Xsr, Rur, Wur, Sext, Clamps, Min, Max, Minu, Maxu,
    Moveqz, Movnez, Movltz, Movgez, Movf, Movt, Extui, Mov, Nop, Memw, Break, Rsil,
    AddS, SubS, MulS, MaddS, MsubS, RoundS, TruncS, FloorS, CeilS, FloatS, UfloatS, UtruncS,
    MovS, AbsS, NegS, ConstS, Rfr, Wfr, UnS, OeqS, UeqS, OltS, UltS, OleS, UleS,
    MoveqzS, MovnezS, MovltzS, MovgezS,
    // PIE, 128-bit
    Vld128ip, Vst128ip, Vldbc16, Vldbc16ip, VldL64ip, VldH64ip, VstL64ip, Ld128usarip, SrcQ,
    Andq, Orq, Xorq, Notq, ZeroQ, VmulU16, VmulS16, VaddsS16, VsubsS16, VminS16, Vzip8, Vunzip8, Vzip16, Vunzip16,
    VmulasS16Accx, ZeroAccx, Movi32Q,
}

/// Fields are named for their role, not their position in the encoding:
/// `r` is the destination of three-operand forms, `s` the base or first source.
#[derive(Clone, Copy, Default, Debug)]
pub struct Insn {
    pub op: Op,
    pub len: u8,
    pub r: u8,
    pub s: u8,
    pub t: u8,
    pub imm: i32,
}

const B4: [i32; 16] = [-1, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 32, 64, 128, 256];
const B4U: [i32; 16] = [32768, 65536, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 32, 64, 128, 256];

const fn sext(v: u32, bits: u32) -> i32 {
    ((v << (32 - bits)) as i32) >> (32 - bits)
}

/// Decodes the instruction at `pc` from the four bytes there, of which it may
/// be only the first two or three. Branch and literal targets come out as
/// absolute addresses in `imm`.
pub fn decode(pc: u32, w: u32) -> Insn {
    let op0 = w & 15;
    let w = if op0 < 14 { w & 0xff_ffff } else { w };
    let (t, s, r) = ((w >> 4) & 15, (w >> 8) & 15, (w >> 12) & 15);
    let imm8 = (w >> 16) & 255;
    let i = |op, len, r: u32, s: u32, t: u32, imm: i32| Insn {
        op, len, r: r as u8, s: s as u8, t: t as u8, imm,
    };
    let near = |off: i32| pc.wrapping_add(4).wrapping_add(off as u32) as i32;
    let ill = i(Op::Illegal, 3, 0, 0, 0, w as i32);
    match op0 {
        0 => qrst(w, ill),
        1 => {
            let off = 0xfffc_0000 | (((w >> 8) & 0xffff) << 2);
            i(Op::L32r, 3, t, 0, 0, ((pc + 3) & !3).wrapping_add(off) as i32)
        }
        2 => match r {
            0 => i(Op::L8ui, 3, t, s, 0, imm8 as i32),
            1 => i(Op::L16ui, 3, t, s, 0, (imm8 << 1) as i32),
            2 | 11 => i(Op::L32i, 3, t, s, 0, (imm8 << 2) as i32),
            4 => i(Op::S8i, 3, 0, s, t, imm8 as i32),
            5 => i(Op::S16i, 3, 0, s, t, (imm8 << 1) as i32),
            6 | 15 => i(Op::S32i, 3, 0, s, t, (imm8 << 2) as i32),
            9 => i(Op::L16si, 3, t, s, 0, (imm8 << 1) as i32),
            10 => i(Op::Movi, 3, t, 0, 0, sext(s << 8 | imm8, 12)),
            12 => i(Op::Addi, 3, t, s, 0, sext(imm8, 8)),
            13 => i(Op::Addmi, 3, t, s, 0, sext(imm8, 8) << 8),
            14 => i(Op::S32c1i, 3, t, s, t, (imm8 << 2) as i32),
            _ => ill,
        },
        3 => match r {
            0 => i(Op::Lsi, 3, t, s, 0, (imm8 << 2) as i32),
            4 => i(Op::Ssi, 3, 0, s, t, (imm8 << 2) as i32),
            8 => i(Op::Lsiu, 3, t, s, 0, (imm8 << 2) as i32),
            12 => i(Op::Ssiu, 3, 0, s, t, (imm8 << 2) as i32),
            _ => ill,
        },
        4 => crate::pie::decode24(w).unwrap_or(ill),
        5 => {
            let off = sext(w >> 6 & 0x3ffff, 18) << 2;
            let target = (pc & !3).wrapping_add(4).wrapping_add(off as u32) as i32;
            let op = [Op::Call0, Op::Call4, Op::Call8, Op::Call12][(t & 3) as usize];
            i(op, 3, 0, 0, 0, target)
        }
        6 => {
            let (n, m) = (t & 3, t >> 2);
            match n {
                0 => i(Op::J, 3, 0, 0, 0, near(sext(w >> 6 & 0x3ffff, 18))),
                1 => {
                    let op = [Op::Beqz, Op::Bnez, Op::Bltz, Op::Bgez][m as usize];
                    i(op, 3, 0, s, 0, near(sext(w >> 12, 12)))
                }
                2 => {
                    // The compared constant rides in r/t as an index.
                    let op = [Op::Beqi, Op::Bnei, Op::Blti, Op::Bgei][m as usize];
                    i(op, 3, r, s, 0, near(sext(imm8, 8)))
                }
                _ => match m {
                    0 => i(Op::Entry, 3, 0, s, 0, ((w >> 12) << 3) as i32),
                    1 => match r {
                        0 => i(Op::Bf, 3, 0, s, 0, near(sext(imm8, 8))),
                        1 => i(Op::Bt, 3, 0, s, 0, near(sext(imm8, 8))),
                        8 => i(Op::Loop, 3, 0, s, 0, near(imm8 as i32)),
                        9 => i(Op::Loopnez, 3, 0, s, 0, near(imm8 as i32)),
                        10 => i(Op::Loopgtz, 3, 0, s, 0, near(imm8 as i32)),
                        _ => ill,
                    },
                    2 => i(Op::Bltui, 3, r, s, 0, near(sext(imm8, 8))),
                    _ => i(Op::Bgeui, 3, r, s, 0, near(sext(imm8, 8))),
                },
            }
        }
        7 => {
            let to = near(sext(imm8, 8));
            let bit = t | (r & 1) << 4;
            match r {
                0 => i(Op::Bnone, 3, 0, s, t, to),
                1 => i(Op::Beq, 3, 0, s, t, to),
                2 => i(Op::Blt, 3, 0, s, t, to),
                3 => i(Op::Bltu, 3, 0, s, t, to),
                4 => i(Op::Ball, 3, 0, s, t, to),
                5 => i(Op::Bbc, 3, 0, s, t, to),
                6 | 7 => i(Op::Bbci, 3, bit, s, 0, to),
                8 => i(Op::Bany, 3, 0, s, t, to),
                9 => i(Op::Bne, 3, 0, s, t, to),
                10 => i(Op::Bge, 3, 0, s, t, to),
                11 => i(Op::Bgeu, 3, 0, s, t, to),
                12 => i(Op::Bnall, 3, 0, s, t, to),
                13 => i(Op::Bbs, 3, 0, s, t, to),
                _ => i(Op::Bbsi, 3, bit, s, 0, to),
            }
        }
        8 => i(Op::L32i, 2, t, s, 0, (r << 2) as i32),
        9 => i(Op::S32i, 2, 0, s, t, (r << 2) as i32),
        10 => i(Op::Add, 2, r, s, t, 0),
        11 => i(Op::Addi, 2, r, s, 0, if t == 0 { -1 } else { t as i32 }),
        12 if t & 8 == 0 => {
            let v = ((t & 7) << 4 | r) as i32;
            i(Op::Movi, 2, s, 0, 0, if v >= 96 { v - 128 } else { v })
        }
        12 => {
            let op = if t & 4 == 0 { Op::Beqz } else { Op::Bnez };
            i(op, 2, 0, s, 0, near(((t & 3) << 4 | r) as i32))
        }
        13 => match (r, t) {
            (0, _) => i(Op::Mov, 2, t, s, 0, 0),
            (15, 0) => i(Op::Ret, 2, 0, 0, 0, 0),
            (15, 1) => i(Op::Retw, 2, 0, 0, 0, 0),
            (15, 2) => i(Op::Break, 2, 0, 0, 0, 0),
            (15, 3) => i(Op::Nop, 2, 0, 0, 0, 0),
            _ => i(Op::Illegal, 2, 0, 0, 0, w as i32),
        },
        _ => crate::pie::decode32(w).unwrap_or(ill),
    }
}

fn qrst(w: u32, ill: Insn) -> Insn {
    let (t, s, r) = ((w >> 4) & 15, (w >> 8) & 15, (w >> 12) & 15);
    let (op1, op2) = ((w >> 16) & 15, (w >> 20) & 15);
    let i = |op, r: u32, s: u32, t: u32, imm: u32| Insn {
        op, len: 3, r: r as u8, s: s as u8, t: t as u8, imm: imm as i32,
    };
    match (op1, op2) {
        (0, 0) => match r {
            0 => match t {
                8 => i(Op::Ret, 0, 0, 0, 0),
                9 => i(Op::Retw, 0, 0, 0, 0),
                10 => i(Op::Jx, 0, s, 0, 0),
                12 => i(Op::Callx0, 0, s, 0, 0),
                13 => i(Op::Callx4, 0, s, 0, 0),
                14 => i(Op::Callx8, 0, s, 0, 0),
                15 => i(Op::Callx12, 0, s, 0, 0),
                _ => ill,
            },
            1 => i(Op::Movsp, t, s, 0, 0),
            2 => if t == 12 || t == 13 { i(Op::Memw, 0, 0, 0, 0) } else { i(Op::Nop, 0, 0, 0, 0) },
            4 => i(Op::Break, 0, 0, 0, 0),
            6 => i(Op::Rsil, t, 0, 0, s),
            _ => ill,
        },
        (0, 1) => i(Op::And, r, s, t, 0),
        (0, 2) if s == t => i(Op::Mov, r, s, 0, 0),
        (0, 2) => i(Op::Or, r, s, t, 0),
        (0, 3) => i(Op::Xor, r, s, t, 0),
        (0, 4) => match r {
            0 => i(Op::Ssr, 0, s, 0, 0),
            1 => i(Op::Ssl, 0, s, 0, 0),
            2 => i(Op::Ssa8l, 0, s, 0, 0),
            3 => i(Op::Ssa8b, 0, s, 0, 0),
            4 => i(Op::Ssai, 0, 0, 0, s | (t & 1) << 4),
            14 => i(Op::Nsa, t, s, 0, 0),
            15 => i(Op::Nsau, t, s, 0, 0),
            _ => ill,
        },
        (0, 6) if s == 0 => i(Op::Neg, r, 0, t, 0),
        (0, 6) if s == 1 => i(Op::Abs, r, 0, t, 0),
        (0, 8) => i(Op::Add, r, s, t, 0),
        (0, 9) => i(Op::Addx2, r, s, t, 0),
        (0, 10) => i(Op::Addx4, r, s, t, 0),
        (0, 11) => i(Op::Addx8, r, s, t, 0),
        (0, 12) => i(Op::Sub, r, s, t, 0),
        (0, 13) => i(Op::Subx2, r, s, t, 0),
        (0, 14) => i(Op::Subx4, r, s, t, 0),
        (0, 15) => i(Op::Subx8, r, s, t, 0),
        (1, 0 | 1) => i(Op::Slli, r, s, 0, 32 - (t | (op2 & 1) << 4)),
        (1, 2 | 3) => i(Op::Srai, r, 0, t, s | (op2 & 1) << 4),
        (1, 4) => i(Op::Srli, r, 0, t, s),
        (1, 6) => i(Op::Xsr, t, 0, t, r << 4 | s),
        (1, 8) => i(Op::Src, r, s, t, 0),
        (1, 9) => i(Op::Srl, r, 0, t, 0),
        (1, 10) => i(Op::Sll, r, s, 0, 0),
        (1, 11) => i(Op::Sra, r, 0, t, 0),
        (1, 12) => i(Op::Mul16u, r, s, t, 0),
        (1, 13) => i(Op::Mul16s, r, s, t, 0),
        (2, 6) => i(Op::Saltu, r, s, t, 0),
        (2, 7) => i(Op::Salt, r, s, t, 0),
        (2, 8) => i(Op::Mull, r, s, t, 0),
        (2, 10) => i(Op::Muluh, r, s, t, 0),
        (2, 11) => i(Op::Mulsh, r, s, t, 0),
        (2, 12) => i(Op::Quou, r, s, t, 0),
        (2, 13) => i(Op::Quos, r, s, t, 0),
        (2, 14) => i(Op::Remu, r, s, t, 0),
        (2, 15) => i(Op::Rems, r, s, t, 0),
        (3, 0) => i(Op::Rsr, t, 0, 0, r << 4 | s),
        (3, 1) => i(Op::Wsr, 0, 0, t, r << 4 | s),
        (3, 2) => i(Op::Sext, r, s, 0, t + 7),
        (3, 3) => i(Op::Clamps, r, s, 0, t + 7),
        (3, 4) => i(Op::Min, r, s, t, 0),
        (3, 5) => i(Op::Max, r, s, t, 0),
        (3, 6) => i(Op::Minu, r, s, t, 0),
        (3, 7) => i(Op::Maxu, r, s, t, 0),
        (3, 8) => i(Op::Moveqz, r, s, t, 0),
        (3, 9) => i(Op::Movnez, r, s, t, 0),
        (3, 10) => i(Op::Movltz, r, s, t, 0),
        (3, 11) => i(Op::Movgez, r, s, t, 0),
        (3, 12) => i(Op::Movf, r, s, t, 0),
        (3, 13) => i(Op::Movt, r, s, t, 0),
        (3, 14) => i(Op::Rur, r, 0, 0, s << 4 | t),
        (3, 15) => i(Op::Wur, 0, 0, t, r << 4 | s),
        (4 | 5, _) => i(Op::Extui, r, op2 + 1, t, s | (op1 & 1) << 4),
        (8, 0) => i(Op::Lsx, r, s, t, 0),
        (8, 1) => i(Op::Lsxu, r, s, t, 0),
        (8, 4) => i(Op::Ssx, r, s, t, 0),
        (8, 5) => i(Op::Ssxu, r, s, t, 0),
        (10, 0) => i(Op::AddS, r, s, t, 0),
        (10, 1) => i(Op::SubS, r, s, t, 0),
        (10, 2) => i(Op::MulS, r, s, t, 0),
        (10, 4) => i(Op::MaddS, r, s, t, 0),
        (10, 5) => i(Op::MsubS, r, s, t, 0),
        (10, 8) => i(Op::RoundS, r, s, 0, t),
        (10, 9) => i(Op::TruncS, r, s, 0, t),
        (10, 10) => i(Op::FloorS, r, s, 0, t),
        (10, 11) => i(Op::CeilS, r, s, 0, t),
        (10, 12) => i(Op::FloatS, r, s, 0, t),
        (10, 13) => i(Op::UfloatS, r, s, 0, t),
        (10, 14) => i(Op::UtruncS, r, s, 0, t),
        (10, 15) => match t {
            0 => i(Op::MovS, r, s, 0, 0),
            1 => i(Op::AbsS, r, s, 0, 0),
            3 => i(Op::ConstS, r, 0, 0, s),
            4 => i(Op::Rfr, r, s, 0, 0),
            5 => i(Op::Wfr, r, s, 0, 0),
            6 => i(Op::NegS, r, s, 0, 0),
            _ => ill,
        },
        (11, 1) => i(Op::UnS, r, s, t, 0),
        (11, 2) => i(Op::OeqS, r, s, t, 0),
        (11, 3) => i(Op::UeqS, r, s, t, 0),
        (11, 4) => i(Op::OltS, r, s, t, 0),
        (11, 5) => i(Op::UltS, r, s, t, 0),
        (11, 6) => i(Op::OleS, r, s, t, 0),
        (11, 7) => i(Op::UleS, r, s, t, 0),
        (11, 8) => i(Op::MoveqzS, r, s, t, 0),
        (11, 9) => i(Op::MovnezS, r, s, t, 0),
        (11, 10) => i(Op::MovltzS, r, s, t, 0),
        (11, 11) => i(Op::MovgezS, r, s, t, 0),
        _ => ill,
    }
}

/// The constant a `beqi`-style branch compares with.
pub fn branch_const(op: Op, index: u8) -> i32 {
    match op {
        Op::Bltui | Op::Bgeui => B4U[index as usize],
        _ => B4[index as usize],
    }
}
