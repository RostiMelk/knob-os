//! Just enough ELF32 to load a firmware image and name its functions.

pub struct Segment<'a> {
    pub addr: u32,
    pub data: &'a [u8],
    pub mem_size: u32,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub is_func: bool,
}

pub struct Elf<'a> {
    pub segments: Vec<Segment<'a>>,
    pub symbols: Vec<Symbol>,
    pub sections: Vec<(String, u32, u32)>,
}

fn u16_at(b: &[u8], o: usize) -> usize {
    u16::from_le_bytes([b[o], b[o + 1]]) as usize
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize
}

fn name_at(table: &[u8], o: usize) -> String {
    let end = table[o..].iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf8_lossy(&table[o..o + end]).into_owned()
}

impl<'a> Elf<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Elf<'a>, String> {
        const EM_XTENSA: usize = 94;
        if b.len() < 52 || b[..4] != *b"\x7fELF" || b[4] != 1 || u16_at(b, 18) != EM_XTENSA {
            return Err("not a 32-bit Xtensa ELF".into());
        }
        let (phoff, shoff) = (u32_at(b, 28), u32_at(b, 32));
        let (phnum, shnum, shstr) = (u16_at(b, 44), u16_at(b, 48), u16_at(b, 50));
        let mut segments = vec![];
        for p in (0..phnum).map(|i| phoff + i * 32) {
            if u32_at(b, p) == 1 {
                let (off, size) = (u32_at(b, p + 4), u32_at(b, p + 16));
                segments.push(Segment {
                    addr: u32_at(b, p + 8) as u32,
                    data: &b[off..off + size],
                    mem_size: u32_at(b, p + 20) as u32,
                });
            }
        }
        let sh = |i: usize| shoff + i * 40;
        let body = |i: usize| {
            let (off, size) = (u32_at(b, sh(i) + 16), u32_at(b, sh(i) + 20));
            &b[off..off + size]
        };
        let names = body(shstr);
        let (mut symbols, mut sections) = (vec![], vec![]);
        for i in 0..shnum {
            let (kind, flags) = (u32_at(b, sh(i) + 4), u32_at(b, sh(i) + 8));
            if flags & 2 != 0 {
                sections.push((
                    name_at(names, u32_at(b, sh(i))),
                    u32_at(b, sh(i) + 12) as u32,
                    u32_at(b, sh(i) + 20) as u32,
                ));
            }
            if kind != 2 {
                continue;
            }
            let strings = body(u32_at(b, sh(i) + 24));
            for s in body(i).chunks_exact(16) {
                let typ = s[12] & 15;
                let name = name_at(strings, u32_at(s, 0));
                if typ <= 2 && !name.is_empty() {
                    symbols.push(Symbol {
                        name,
                        addr: u32_at(s, 4) as u32,
                        size: u32_at(s, 8) as u32,
                        is_func: typ == 2,
                    });
                }
            }
        }
        symbols.sort_by_key(|s| s.addr);
        Ok(Elf { segments, symbols, sections })
    }

    pub fn find(&self, name: &str) -> Option<u32> {
        self.symbols.iter().find(|s| s.name == name).map(|s| s.addr)
    }
}
