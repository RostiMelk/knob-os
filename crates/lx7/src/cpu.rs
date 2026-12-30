use crate::cache::{Access, Cache};
use crate::decode::{Insn, Op, branch_const, decode};
use crate::elf::Elf;
use crate::pie;

/// Cycle costs. Load, multiply and branch figures are CCOUNT measurements on
/// an ESP32-S3 (esphome-libs/micro-flac#65); the FPU latency is the one that
/// reproduces Espressif's published esp-dsp numbers (`tests/calibration.rs`).
/// `psram_line` comes from the ~84 MB/s sequential read people measure on
/// octal PSRAM at 80 MHz.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub load_use: u64,
    /// A float load feeds the FPU a stage later than the ALU, for free.
    pub float_load_use: u64,
    pub mul_use: u64,
    pub fpu_use: u64,
    pub vector_mul_use: u64,
    pub taken: u64,
    pub divide: u64,
    pub window_spill: u64,
    pub psram_line: u64,
    pub writeback: u64,
    pub flash_line: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            load_use: 1,
            float_load_use: 0,
            mul_use: 1,
            fpu_use: 3,
            vector_mul_use: 1,
            taken: 2,
            divide: 12,
            window_spill: 24,
            psram_line: 180,
            writeback: 120,
            flash_line: 420,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    IllegalInstruction { pc: u32, word: u32 },
    BadAddress { pc: u32, addr: u32 },
    Break { pc: u32 },
    OutOfCycles { pc: u32 },
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub cycles: u64,
    pub instructions: u64,
    pub dcache_misses: u64,
    pub icache_misses: u64,
    pub memory_stall: u64,
}

pub const DRAM: u32 = 0x3fc8_0000;
pub const IRAM: u32 = 0x4037_0000;
pub const DROM: u32 = 0x3c00_0000;
pub const PSRAM: u32 = 0x3d00_0000;
pub const IROM: u32 = 0x4200_0000;
const STACK_TOP: u32 = DRAM + 0x8_0000 - 64;
/// Returning here ends a `call`.
const EXIT: u32 = IRAM;

struct Region {
    base: u32,
    mem: Vec<u8>,
}

/// Register windows are kept unspilled in a long array, and the cost of the
/// overflow and underflow handlers is charged as the 64 real registers would.
const REGS: usize = 16 * 512;
const PHYSICAL: usize = 64;

pub struct Cpu {
    ar: Box<[u32; REGS]>,
    ready: Box<[u64; REGS]>,
    base: usize,
    resident: usize,
    fr: [f32; 16],
    fready: [u64; 16],
    q: [u128; 8],
    qready: [u64; 8],
    br: u16,
    sar: u32,
    sar_byte: u32,
    accx: i64,
    callinc: u32,
    lbeg: u32,
    lend: u32,
    lcount: u32,
    regions: [Region; 5],
    text: [(u32, Vec<Insn>); 2],
    pub dcache: Cache,
    pub icache: Cache,
    pub timing: Timing,
    pub cycles: u64,
    pub instructions: u64,
    pub memory_stall: u64,
    /// Cycles spent per 4 bytes of code, when profiling.
    pub profile: Option<[Vec<u64>; 2]>,
}

impl Cpu {
    pub fn new(elf: &Elf) -> Result<Cpu, String> {
        let region = |base, size: usize| Region { base, mem: vec![0; size] };
        let mut cpu = Cpu {
            ar: vec![0; REGS].into_boxed_slice().try_into().unwrap(),
            ready: vec![0; REGS].into_boxed_slice().try_into().unwrap(),
            base: 0,
            resident: 0,
            fr: [0.0; 16],
            fready: [0; 16],
            q: [0; 8],
            qready: [0; 8],
            br: 0,
            sar: 0,
            sar_byte: 0,
            accx: 0,
            callinc: 0,
            lbeg: 0,
            lend: 0,
            lcount: 0,
            regions: [
                region(DRAM, 0x8_0000),
                region(PSRAM, 0x80_0000),
                region(DROM, 0x80_0000),
                region(IRAM, 0x4_0000),
                region(IROM, 0x20_0000),
            ],
            text: [(IRAM, vec![]), (IROM, vec![])],
            dcache: Cache::new(32 << 10, 8, 64),
            icache: Cache::new(32 << 10, 8, 32),
            timing: Timing::default(),
            cycles: 0,
            instructions: 0,
            memory_stall: 0,
            profile: None,
        };
        for s in &elf.segments {
            if s.mem_size == 0 {
                continue;
            }
            let end = s.addr as u64 + s.mem_size as u64;
            let r = cpu
                .regions
                .iter_mut()
                .find(|r| s.addr >= r.base && end <= r.base as u64 + r.mem.len() as u64)
                .ok_or(format!("segment at {:#x} is outside the chip's memory", s.addr))?;
            let at = (s.addr - r.base) as usize;
            r.mem[at..at + s.data.len()].copy_from_slice(s.data);
        }
        for (i, r) in [3, 4].into_iter().enumerate() {
            cpu.text[i].1 = vec![Insn::default(); cpu.regions[r].mem.len()];
        }
        Ok(cpu)
    }

    pub fn start_profile(&mut self) {
        self.profile = Some([vec![0; 0x4_0000 / 4], vec![0; 0x20_0000 / 4]]);
    }

    /// Cycles per function, most expensive first.
    pub fn profile_report(&self, elf: &Elf) -> Vec<(String, u64)> {
        let Some(p) = &self.profile else { return vec![] };
        let funcs: Vec<_> = elf.symbols.iter().filter(|s| s.is_func && s.addr >= IRAM).collect();
        let mut by_name = std::collections::BTreeMap::<&str, u64>::new();
        for (base, counts) in [(IRAM, &p[0]), (IROM, &p[1])] {
            for (i, &c) in counts.iter().enumerate().filter(|&(_, &c)| c > 0) {
                let pc = base + i as u32 * 4 + 3;
                let k = funcs.partition_point(|s| s.addr <= pc);
                let name = if k == 0 { "?" } else { &funcs[k - 1].name };
                *by_name.entry(name).or_default() += c;
            }
        }
        let mut out: Vec<_> = by_name.into_iter().map(|(n, c)| (n.to_string(), c)).collect();
        out.sort_by_key(|x| std::cmp::Reverse(x.1));
        out
    }

    pub fn stats(&self) -> Stats {
        Stats {
            cycles: self.cycles,
            instructions: self.instructions,
            dcache_misses: self.dcache.misses,
            icache_misses: self.icache.misses,
            memory_stall: self.memory_stall,
        }
    }

    #[inline]
    fn locate(&self, addr: u32, len: usize) -> Option<(usize, usize)> {
        // Tried in order of how often each is hit.
        self.regions.iter().enumerate().find_map(|(i, r)| {
            let o = addr.wrapping_sub(r.base) as usize;
            (o < r.mem.len() && o + len <= r.mem.len()).then_some((i, o))
        })
    }

    pub fn bytes(&self, addr: u32, len: usize) -> &[u8] {
        let (r, o) = self.locate(addr, len).expect("address in memory");
        &self.regions[r].mem[o..o + len]
    }

    pub fn write_bytes(&mut self, addr: u32, data: &[u8]) {
        let (r, o) = self.locate(addr, data.len()).expect("address in memory");
        self.regions[r].mem[o..o + data.len()].copy_from_slice(data);
    }

    #[inline]
    fn touch(&mut self, region: usize, addr: u32, write: bool) {
        if region != 1 && region != 2 {
            return;
        }
        if let Access::Miss { writeback } = self.dcache.access(addr, write) {
            let cost = self.timing.psram_line + if writeback { self.timing.writeback } else { 0 };
            self.cycles += cost;
            self.memory_stall += cost;
        }
    }

    #[inline]
    fn read<const N: usize>(&mut self, pc: u32, addr: u32) -> Result<[u8; N], Fault> {
        let (r, o) = self.locate(addr, N).ok_or(Fault::BadAddress { pc, addr })?;
        self.touch(r, addr, false);
        Ok(self.regions[r].mem[o..o + N].try_into().unwrap())
    }

    #[inline]
    fn write<const N: usize>(&mut self, pc: u32, addr: u32, v: [u8; N]) -> Result<(), Fault> {
        let (r, o) = self.locate(addr, N).ok_or(Fault::BadAddress { pc, addr })?;
        self.touch(r, addr, true);
        self.regions[r].mem[o..o + N].copy_from_slice(&v);
        Ok(())
    }

    #[inline]
    fn a(&mut self, n: u8) -> u32 {
        let i = self.base + n as usize;
        self.cycles = self.cycles.max(self.ready[i]);
        self.ar[i]
    }

    #[inline]
    fn set(&mut self, n: u8, v: u32) {
        let i = self.base + n as usize;
        self.ar[i] = v;
        self.ready[i] = 0;
    }

    /// Writes a result that isn't ready for `latency` cycles after the next.
    #[inline]
    fn set_late(&mut self, n: u8, v: u32, latency: u64) {
        let i = self.base + n as usize;
        self.ar[i] = v;
        self.ready[i] = self.cycles + 1 + latency;
    }

    #[inline]
    fn f(&mut self, n: u8) -> f32 {
        self.cycles = self.cycles.max(self.fready[n as usize]);
        self.fr[n as usize]
    }

    #[inline]
    fn set_f(&mut self, n: u8, v: f32, latency: u64) {
        self.fr[n as usize] = v;
        self.fready[n as usize] = self.cycles + 1 + latency;
    }

    #[inline]
    fn v(&mut self, n: u8) -> u128 {
        self.cycles = self.cycles.max(self.qready[n as usize]);
        self.q[n as usize]
    }

    #[inline]
    fn set_q(&mut self, n: u8, v: u128, latency: u64) {
        self.q[n as usize] = v;
        self.qready[n as usize] = self.cycles + 1 + latency;
    }

    fn rotate_in(&mut self) {
        self.base += self.callinc as usize * 4;
        assert!(self.base + 16 < REGS, "call depth exceeds the simulator's register stack");
        while self.base + 16 - self.resident > PHYSICAL {
            self.resident += 8;
            self.cycles += self.timing.window_spill;
        }
    }

    fn rotate_out(&mut self, n: usize) {
        self.base -= n * 4;
        while self.base < self.resident {
            self.resident -= 8;
            self.cycles += self.timing.window_spill;
        }
    }

    fn special(&self, sr: i32) -> u32 {
        match sr {
            0 => self.lbeg,
            1 => self.lend,
            2 => self.lcount,
            3 => self.sar,
            4 => self.br as u32,
            234 => self.cycles as u32,
            _ => 0,
        }
    }

    fn set_special(&mut self, sr: i32, v: u32) {
        match sr {
            0 => self.lbeg = v,
            1 => self.lend = v,
            2 => self.lcount = v,
            3 => self.sar = v & 63,
            4 => self.br = v as u16,
            _ => {}
        }
    }

    /// Calls the function at `entry` with up to six word arguments and runs it
    /// to its return.
    pub fn call(&mut self, entry: u32, args: &[u32], limit: u64) -> Result<u32, Fault> {
        self.base = 0;
        self.resident = 0;
        self.lcount = 0;
        self.ready.fill(0);
        self.ar[1] = STACK_TOP;
        self.ar[8] = (EXIT & 0x3fff_ffff) | 2 << 30;
        self.callinc = 2;
        for (i, &a) in args.iter().enumerate() {
            self.ar[10 + i] = a;
        }
        let end = self.cycles + limit;
        let mut pc = entry;
        while pc != EXIT {
            pc = self.step(pc)?;
            if self.cycles > end {
                return Err(Fault::OutOfCycles { pc });
            }
        }
        Ok(self.ar[10])
    }

    #[inline]
    fn fetch(&mut self, pc: u32) -> Result<Insn, Fault> {
        let side = (pc >= IROM) as usize;
        let o = pc.wrapping_sub(self.text[side].0) as usize;
        if side == 1
            && let Access::Miss { .. } = self.icache.access(pc, false)
        {
            self.cycles += self.timing.flash_line;
            self.memory_stall += self.timing.flash_line;
        }
        let Some(&i) = self.text[side].1.get(o) else {
            return Err(Fault::BadAddress { pc, addr: pc });
        };
        if i.op != Op::Undecoded {
            return Ok(i);
        }
        let mem = &self.regions[3 + side].mem;
        let word = (0..4).fold(0, |w, k| w | (mem.get(o + k).copied().unwrap_or(0) as u32) << (8 * k));
        let i = decode(pc, word);
        self.text[side].1[o] = i;
        Ok(i)
    }

    #[inline(always)]
    fn step(&mut self, pc: u32) -> Result<u32, Fault> {
        let i = self.fetch(pc)?;
        let before = self.cycles;
        let mut next = pc + i.len as u32;
        let to = i.imm as u32;
        let t = self.timing;
        let mut jump = false;

        macro_rules! branch {
            ($c:expr) => {
                if $c {
                    next = to;
                    jump = true;
                }
            };
        }
        macro_rules! alu {
            (|$x:ident, $y:ident| $e:expr) => {{
                let ($x, $y) = (self.a(i.s), self.a(i.t));
                self.set(i.r, $e);
            }};
        }
        macro_rules! mul {
            (|$x:ident, $y:ident| $e:expr) => {{
                let ($x, $y) = (self.a(i.s), self.a(i.t));
                self.set_late(i.r, $e, t.mul_use);
            }};
        }
        macro_rules! cmp_f {
            (|$x:ident, $y:ident| $e:expr) => {{
                let ($x, $y) = (self.f(i.s), self.f(i.t));
                self.br = self.br & !(1 << i.r) | ($e as u16) << i.r;
            }};
        }
        macro_rules! vec16 {
            ($lat:expr, |$x:ident, $y:ident| $e:expr) => {{
                let (a, b) = (self.v(i.s), self.v(i.t));
                self.set_q(i.r, pie::map16(a, b, |$x, $y| $e), $lat);
            }};
        }
        macro_rules! pair {
            ($f:path) => {{
                let (a, b) = (self.v(i.r), self.v(i.t));
                let (x, y) = $f(a, b);
                self.set_q(i.r, x, 0);
                self.set_q(i.t, y, 0);
            }};
        }

        match i.op {
            Op::Undecoded | Op::Illegal => {
                return Err(Fault::IllegalInstruction { pc, word: i.imm as u32 });
            }
            Op::Break => return Err(Fault::Break { pc }),
            Op::L32r => {
                // Literals sit beside the code, on the instruction bus.
                let (r, o) = self.locate(to, 4).ok_or(Fault::BadAddress { pc, addr: to })?;
                let v = u32::from_le_bytes(self.regions[r].mem[o..o + 4].try_into().unwrap());
                if to >= IROM
                    && let Access::Miss { .. } = self.icache.access(to, false)
                {
                    self.cycles += t.flash_line;
                    self.memory_stall += t.flash_line;
                }
                self.set_late(i.r, v, t.load_use);
            }
            Op::L8ui => {
                let p = self.a(i.s).wrapping_add(to);
                let v = self.read::<1>(pc, p)?[0] as u32;
                self.set_late(i.r, v, t.load_use);
            }
            Op::L16ui => {
                let p = self.a(i.s).wrapping_add(to);
                let v = u16::from_le_bytes(self.read(pc, p)?) as u32;
                self.set_late(i.r, v, t.load_use);
            }
            Op::L16si => {
                let p = self.a(i.s).wrapping_add(to);
                let v = i16::from_le_bytes(self.read(pc, p)?) as u32;
                self.set_late(i.r, v, t.load_use);
            }
            Op::L32i => {
                let p = self.a(i.s).wrapping_add(to);
                let v = u32::from_le_bytes(self.read(pc, p)?);
                self.set_late(i.r, v, t.load_use);
            }
            Op::S8i => {
                let (p, v) = (self.a(i.s).wrapping_add(to), self.a(i.t));
                self.write(pc, p, [v as u8])?;
            }
            Op::S16i => {
                let (p, v) = (self.a(i.s).wrapping_add(to), self.a(i.t));
                self.write(pc, p, (v as u16).to_le_bytes())?;
            }
            Op::S32i => {
                let (p, v) = (self.a(i.s).wrapping_add(to), self.a(i.t));
                self.write(pc, p, v.to_le_bytes())?;
            }
            Op::S32c1i => return Err(Fault::IllegalInstruction { pc, word: 0 }),
            Op::Movi => self.set(i.r, to),
            Op::Mov => {
                let v = self.a(i.s);
                self.set(i.r, v);
            }
            Op::Addi | Op::Addmi => {
                let v = self.a(i.s).wrapping_add(to);
                self.set(i.r, v);
            }
            Op::Lsi | Op::Lsiu => {
                let b = self.a(i.s);
                let p = b.wrapping_add(to);
                let v = f32::from_le_bytes(self.read(pc, p)?);
                self.set_f(i.r, v, t.float_load_use);
                if i.op == Op::Lsiu {
                    self.set(i.s, p);
                }
            }
            Op::Lsx | Op::Lsxu => {
                let p = self.a(i.s).wrapping_add(self.ar[self.base + i.t as usize]);
                let v = f32::from_le_bytes(self.read(pc, p)?);
                self.set_f(i.r, v, t.float_load_use);
                if i.op == Op::Lsxu {
                    self.set(i.s, p);
                }
            }
            Op::Ssi | Op::Ssiu => {
                let p = self.a(i.s).wrapping_add(to);
                let v = self.f(i.t);
                self.write(pc, p, v.to_le_bytes())?;
                if i.op == Op::Ssiu {
                    self.set(i.s, p);
                }
            }
            Op::Ssx | Op::Ssxu => {
                let p = self.a(i.s).wrapping_add(self.ar[self.base + i.t as usize]);
                let v = self.f(i.r);
                self.write(pc, p, v.to_le_bytes())?;
                if i.op == Op::Ssxu {
                    self.set(i.s, p);
                }
            }
            Op::Call0 | Op::Callx0 => {
                next = if i.op == Op::Call0 { to } else { self.a(i.s) };
                self.set(0, pc + 3);
                jump = true;
            }
            Op::Call4 | Op::Call8 | Op::Call12 | Op::Callx4 | Op::Callx8 | Op::Callx12 => {
                let n = match i.op {
                    Op::Call4 | Op::Callx4 => 1,
                    Op::Call8 | Op::Callx8 => 2,
                    _ => 3,
                };
                next = if i.op as u8 >= Op::Callx0 as u8 { self.a(i.s) } else { to };
                self.callinc = n;
                self.set(n as u8 * 4, (pc + 3) & 0x3fff_ffff | n << 30);
                jump = true;
            }
            Op::Entry => {
                let sp = self.a(i.s).wrapping_sub(to);
                self.rotate_in();
                self.set(i.s & 3, sp);
            }
            Op::Retw => {
                let a0 = self.a(0);
                next = a0 & 0x3fff_ffff | pc & 0xc000_0000;
                self.rotate_out((a0 >> 30) as usize);
                jump = true;
            }
            Op::Ret => {
                next = self.a(0);
                jump = true;
            }
            Op::J => branch!(true),
            Op::Jx => {
                next = self.a(i.s);
                jump = true;
            }
            Op::Movsp => {
                let v = self.a(i.s);
                self.set(i.r, v);
            }
            Op::Beqz => branch!(self.a(i.s) == 0),
            Op::Bnez => branch!(self.a(i.s) != 0),
            Op::Bltz => branch!((self.a(i.s) as i32) < 0),
            Op::Bgez => branch!(self.a(i.s) as i32 >= 0),
            Op::Beqi => branch!(self.a(i.s) as i32 == branch_const(i.op, i.r)),
            Op::Bnei => branch!(self.a(i.s) as i32 != branch_const(i.op, i.r)),
            Op::Blti => branch!((self.a(i.s) as i32) < branch_const(i.op, i.r)),
            Op::Bgei => branch!(self.a(i.s) as i32 >= branch_const(i.op, i.r)),
            Op::Bltui => branch!(self.a(i.s) < branch_const(i.op, i.r) as u32),
            Op::Bgeui => branch!(self.a(i.s) >= branch_const(i.op, i.r) as u32),
            Op::Bf => branch!(self.br >> i.s & 1 == 0),
            Op::Bt => branch!(self.br >> i.s & 1 == 1),
            Op::Loop | Op::Loopnez | Op::Loopgtz => {
                let n = self.a(i.s);
                self.lcount = n.wrapping_sub(1);
                self.lbeg = next;
                self.lend = to;
                branch!(i.op == Op::Loopnez && n == 0 || i.op == Op::Loopgtz && n as i32 <= 0);
                if jump {
                    self.lcount = 0;
                }
            }
            Op::Bnone => branch!(self.a(i.s) & self.a(i.t) == 0),
            Op::Bany => branch!(self.a(i.s) & self.a(i.t) != 0),
            Op::Ball => branch!(!self.a(i.s) & self.a(i.t) == 0),
            Op::Bnall => branch!(!self.a(i.s) & self.a(i.t) != 0),
            Op::Beq => branch!(self.a(i.s) == self.a(i.t)),
            Op::Bne => branch!(self.a(i.s) != self.a(i.t)),
            Op::Blt => branch!((self.a(i.s) as i32) < self.a(i.t) as i32),
            Op::Bge => branch!(self.a(i.s) as i32 >= self.a(i.t) as i32),
            Op::Bltu => branch!(self.a(i.s) < self.a(i.t)),
            Op::Bgeu => branch!(self.a(i.s) >= self.a(i.t)),
            Op::Bbc => branch!(self.a(i.s) >> (self.a(i.t) & 31) & 1 == 0),
            Op::Bbs => branch!(self.a(i.s) >> (self.a(i.t) & 31) & 1 == 1),
            Op::Bbci => branch!(self.a(i.s) >> i.r & 1 == 0),
            Op::Bbsi => branch!(self.a(i.s) >> i.r & 1 == 1),
            Op::And => alu!(|x, y| x & y),
            Op::Or => alu!(|x, y| x | y),
            Op::Xor => alu!(|x, y| x ^ y),
            Op::Add => alu!(|x, y| x.wrapping_add(y)),
            Op::Addx2 => alu!(|x, y| (x << 1).wrapping_add(y)),
            Op::Addx4 => alu!(|x, y| (x << 2).wrapping_add(y)),
            Op::Addx8 => alu!(|x, y| (x << 3).wrapping_add(y)),
            Op::Sub => alu!(|x, y| x.wrapping_sub(y)),
            Op::Subx2 => alu!(|x, y| (x << 1).wrapping_sub(y)),
            Op::Subx4 => alu!(|x, y| (x << 2).wrapping_sub(y)),
            Op::Subx8 => alu!(|x, y| (x << 3).wrapping_sub(y)),
            Op::Neg => {
                let v = self.a(i.t).wrapping_neg();
                self.set(i.r, v);
            }
            Op::Abs => {
                let v = (self.a(i.t) as i32).unsigned_abs();
                self.set(i.r, v);
            }
            Op::Ssr => self.sar = self.a(i.s) & 31,
            Op::Ssl => self.sar = 32 - (self.a(i.s) & 31),
            Op::Ssa8l => self.sar = (self.a(i.s) & 3) * 8,
            Op::Ssa8b => self.sar = 32 - (self.a(i.s) & 3) * 8,
            Op::Ssai => self.sar = to,
            Op::Nsau => {
                let v = self.a(i.s).leading_zeros();
                self.set(i.r, v);
            }
            Op::Nsa => {
                let v = self.a(i.s) as i32;
                self.set(i.r, (v ^ (v >> 31)).leading_zeros().min(32) - 1);
            }
            Op::Slli => {
                let v = self.a(i.s).checked_shl(to).unwrap_or(0);
                self.set(i.r, v);
            }
            Op::Srai => {
                let v = (self.a(i.t) as i32 >> to) as u32;
                self.set(i.r, v);
            }
            Op::Srli => {
                let v = self.a(i.t) >> to;
                self.set(i.r, v);
            }
            Op::Src => {
                let v = (self.a(i.s) as u64) << 32 | self.a(i.t) as u64;
                self.set(i.r, (v >> self.sar) as u32);
            }
            Op::Srl => {
                let v = self.a(i.t).checked_shr(self.sar).unwrap_or(0);
                self.set(i.r, v);
            }
            Op::Sll => {
                let v = ((self.a(i.s) as u64) << 32) >> self.sar;
                self.set(i.r, v as u32);
            }
            Op::Sra => {
                let v = (self.a(i.t) as i32 as i64 >> self.sar) as u32;
                self.set(i.r, v);
            }
            Op::Mul16u => mul!(|x, y| (x & 0xffff) * (y & 0xffff)),
            Op::Mul16s => mul!(|x, y| (x as i16 as i32 * y as i16 as i32) as u32),
            Op::Mull => mul!(|x, y| x.wrapping_mul(y)),
            Op::Muluh => mul!(|x, y| (x as u64 * y as u64 >> 32) as u32),
            Op::Mulsh => mul!(|x, y| (x as i32 as i64 * y as i32 as i64 >> 32) as u32),
            Op::Salt => alu!(|x, y| ((x as i32) < y as i32) as u32),
            Op::Saltu => alu!(|x, y| (x < y) as u32),
            Op::Quou | Op::Quos | Op::Remu | Op::Rems => {
                let (x, y) = (self.a(i.s), self.a(i.t));
                if y == 0 {
                    return Err(Fault::Break { pc });
                }
                let v = match i.op {
                    Op::Quou => x / y,
                    Op::Remu => x % y,
                    Op::Quos => (x as i32).wrapping_div(y as i32) as u32,
                    _ => (x as i32).wrapping_rem(y as i32) as u32,
                };
                self.cycles += t.divide;
                self.set(i.r, v);
            }
            Op::Rsr => {
                let v = self.special(i.imm);
                self.set(i.r, v);
            }
            Op::Wsr => {
                let v = self.a(i.t);
                self.set_special(i.imm, v);
            }
            Op::Xsr => {
                let (v, old) = (self.a(i.t), self.special(i.imm));
                self.set_special(i.imm, v);
                self.set(i.r, old);
            }
            Op::Rur => self.set(i.r, if i.imm == 0 { self.accx as u32 } else { 0 }),
            Op::Wur | Op::Nop | Op::Memw => {}
            Op::Rsil => self.set(i.r, 0),
            Op::Sext => {
                let v = self.a(i.s);
                self.set(i.r, ((v << (31 - to)) as i32 >> (31 - to)) as u32);
            }
            Op::Clamps => {
                let v = self.a(i.s) as i32;
                self.set(i.r, v.clamp(-(1 << to), (1 << to) - 1) as u32);
            }
            Op::Min => alu!(|x, y| (x as i32).min(y as i32) as u32),
            Op::Max => alu!(|x, y| (x as i32).max(y as i32) as u32),
            Op::Minu => alu!(|x, y| x.min(y)),
            Op::Maxu => alu!(|x, y| x.max(y)),
            Op::Moveqz | Op::Movnez | Op::Movltz | Op::Movgez | Op::Movf | Op::Movt => {
                let v = self.a(i.s);
                let take = match i.op {
                    Op::Movf => self.br >> i.t & 1 == 0,
                    Op::Movt => self.br >> i.t & 1 == 1,
                    _ => cond(i.op, self.a(i.t)),
                };
                if take {
                    self.set(i.r, v);
                }
            }
            Op::Extui => {
                let v = self.a(i.t) >> to & (u32::MAX >> (32 - i.s as u32));
                self.set(i.r, v);
            }
            Op::AddS => {
                let v = self.f(i.s) + self.f(i.t);
                self.set_f(i.r, v, t.fpu_use);
            }
            Op::SubS => {
                let v = self.f(i.s) - self.f(i.t);
                self.set_f(i.r, v, t.fpu_use);
            }
            Op::MulS => {
                let v = self.f(i.s) * self.f(i.t);
                self.set_f(i.r, v, t.fpu_use);
            }
            Op::MaddS | Op::MsubS => {
                let (acc, x, y) = (self.f(i.r), self.f(i.s), self.f(i.t));
                let x = if i.op == Op::MsubS { -x } else { x };
                self.set_f(i.r, x.mul_add(y, acc), t.fpu_use);
            }
            Op::RoundS | Op::TruncS | Op::FloorS | Op::CeilS | Op::UtruncS => {
                let x = self.f(i.s) * (1u32 << to) as f32;
                let v = match i.op {
                    Op::RoundS => x.round_ties_even() as i32 as u32,
                    Op::TruncS => x as i32 as u32,
                    Op::FloorS => x.floor() as i32 as u32,
                    Op::CeilS => x.ceil() as i32 as u32,
                    _ => x as u32,
                };
                self.set_late(i.r, v, t.fpu_use);
            }
            Op::FloatS => {
                let v = self.a(i.s) as i32 as f32 / (1u32 << to) as f32;
                self.set_f(i.r, v, t.fpu_use);
            }
            Op::UfloatS => {
                let v = self.a(i.s) as f32 / (1u32 << to) as f32;
                self.set_f(i.r, v, t.fpu_use);
            }
            Op::MovS => {
                let v = self.f(i.s);
                self.set_f(i.r, v, 0);
            }
            Op::AbsS => {
                let v = self.f(i.s).abs();
                self.set_f(i.r, v, 0);
            }
            Op::NegS => {
                let v = -self.f(i.s);
                self.set_f(i.r, v, 0);
            }
            Op::ConstS => {
                let Some(&v) = [0.0, 1.0, 2.0, 0.5].get(to as usize) else {
                    return Err(Fault::IllegalInstruction { pc, word: to });
                };
                self.set_f(i.r, v, 0);
            }
            Op::Rfr => {
                let v = self.f(i.s).to_bits();
                self.set_late(i.r, v, 1);
            }
            Op::Wfr => {
                let v = f32::from_bits(self.a(i.s));
                self.set_f(i.r, v, 0);
            }
            Op::UnS => cmp_f!(|x, y| x.is_nan() || y.is_nan()),
            Op::OeqS => cmp_f!(|x, y| x == y),
            Op::UeqS => cmp_f!(|x, y| x == y || x.is_nan() || y.is_nan()),
            Op::OltS => cmp_f!(|x, y| x < y),
            Op::UltS => cmp_f!(|x, y| x < y || x.is_nan() || y.is_nan()),
            Op::OleS => cmp_f!(|x, y| x <= y),
            Op::UleS => cmp_f!(|x, y| x <= y || x.is_nan() || y.is_nan()),
            Op::MoveqzS | Op::MovnezS | Op::MovltzS | Op::MovgezS => {
                let v = self.f(i.s);
                let c = self.a(i.t);
                if cond(i.op, c) {
                    self.set_f(i.r, v, 0);
                }
            }

            Op::Vld128ip | Op::Ld128usarip => {
                let p = self.a(i.s);
                let v = u128::from_le_bytes(self.read(pc, p & !15)?);
                if i.op == Op::Ld128usarip {
                    self.sar_byte = p & 15;
                }
                self.set_q(i.r, v, t.load_use);
                self.set(i.s, p.wrapping_add(to));
            }
            Op::Vst128ip => {
                let (p, v) = (self.a(i.s), self.v(i.r));
                self.write(pc, p & !15, v.to_le_bytes())?;
                self.set(i.s, p.wrapping_add(to));
            }
            Op::VldL64ip | Op::VldH64ip => {
                let p = self.a(i.s);
                let v = u64::from_le_bytes(self.read(pc, p & !7)?) as u128;
                let old = self.v(i.r);
                let v = if i.op == Op::VldL64ip {
                    old >> 64 << 64 | v
                } else {
                    old as u64 as u128 | v << 64
                };
                self.set_q(i.r, v, t.load_use);
                self.set(i.s, p.wrapping_add(to));
            }
            Op::VstL64ip => {
                let (p, v) = (self.a(i.s), self.v(i.r));
                self.write(pc, p & !7, (v as u64).to_le_bytes())?;
                self.set(i.s, p.wrapping_add(to));
            }
            Op::Vldbc16 | Op::Vldbc16ip => {
                let p = self.a(i.s);
                let v = u16::from_le_bytes(self.read(pc, p & !1)?);
                self.set_q(i.r, pie::from16([v; 8]), t.load_use);
                self.set(i.s, p.wrapping_add(to));
            }
            Op::SrcQ => {
                let (lo, hi) = (self.v(i.s), self.v(i.t));
                let n = self.sar_byte * 8;
                self.set_q(i.r, if n == 0 { lo } else { lo >> n | hi << (128 - n) }, 0);
            }
            Op::Andq => {
                let v = self.v(i.s) & self.v(i.t);
                self.set_q(i.r, v, 0);
            }
            Op::Orq => {
                let v = self.v(i.s) | self.v(i.t);
                self.set_q(i.r, v, 0);
            }
            Op::Xorq => {
                let v = self.v(i.s) ^ self.v(i.t);
                self.set_q(i.r, v, 0);
            }
            Op::Notq => {
                let v = !self.v(i.s);
                self.set_q(i.r, v, 0);
            }
            Op::ZeroQ => self.set_q(i.r, 0, 0),
            Op::VmulU16 => {
                let s = self.sar;
                vec16!(t.vector_mul_use, |x, y| ((x as u32 * y as u32) >> s) as u16);
            }
            Op::VmulS16 => {
                let s = self.sar;
                vec16!(t.vector_mul_use, |x, y| ((x as i16 as i32 * y as i16 as i32) >> s) as u16);
            }
            Op::VaddsS16 => vec16!(0, |x, y| (x as i16).saturating_add(y as i16) as u16),
            Op::VsubsS16 => vec16!(0, |x, y| (x as i16).saturating_sub(y as i16) as u16),
            Op::VminS16 => vec16!(0, |x, y| (x as i16).min(y as i16) as u16),
            Op::Vzip8 => pair!(pie::zip8),
            Op::Vunzip8 => pair!(pie::unzip8),
            Op::Vzip16 => pair!(pie::zip16),
            Op::Vunzip16 => pair!(pie::unzip16),
            Op::VmulasS16Accx => {
                let (a, b) = (pie::lanes16(self.v(i.s)), pie::lanes16(self.v(i.t)));
                self.accx += (0..8).map(|k| a[k] as i16 as i64 * b[k] as i16 as i64).sum::<i64>();
            }
            Op::ZeroAccx => self.accx = 0,
            Op::Movi32Q => {
                let (v, sh) = (self.a(i.s) as u128, to * 32);
                let q = self.v(i.r) & !(0xffff_ffffu128 << sh) | v << sh;
                self.set_q(i.r, q, 0);
            }
        }

        self.cycles += 1;
        self.instructions += 1;
        if jump {
            self.cycles += t.taken;
        } else if next == self.lend && self.lcount != 0 {
            self.lcount -= 1;
            next = self.lbeg;
        }
        if let Some(p) = &mut self.profile {
            let side = (pc >= IROM) as usize;
            p[side][(pc - self.text[side].0) as usize / 4] += self.cycles - before;
        }
        Ok(next)
    }
}

fn cond(op: Op, v: u32) -> bool {
    match op {
        Op::Moveqz | Op::MoveqzS => v == 0,
        Op::Movnez | Op::MovnezS => v != 0,
        Op::Movltz | Op::MovltzS => (v as i32) < 0,
        _ => v as i32 >= 0,
    }
}
