//! Decodes every instruction of the image and compares with Espressif's
//! disassembler: `./build-image.sh && cargo test -p lx7 -- --ignored`.

use std::collections::BTreeSet;

use lx7::decode::{Op, decode};

/// `ee.vld.128.ip` and `Vld128ip` both become `vld128ip`.
fn plain(name: &str) -> String {
    let name = name.strip_prefix("ee.").unwrap_or(name).trim_end_matches(".n");
    let name = if name.starts_with("rsr") || name.starts_with("wsr") { &name[..3] } else { name };
    name.replace(['.', '_'], "").to_lowercase()
}

#[test]
#[ignore = "needs ./build-image.sh"]
fn agrees_with_objdump() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/image.dis")).unwrap();
    let (mut seen, mut wrong) = (0, vec![]);
    // Constants are labeled as so far before the first function, or follow the
    // end of another one, up to the next label. Some look like instructions, even
    // like one that loads a constant. So do tables of where to jump, whose
    // address is a constant: one within a function.
    let hex = |at: &str| u32::from_str_radix(at, 16).ok();
    let loads = text.lines().filter_map(|line| Some(line.split_once("\tl32r\t")?.1));
    let constants: BTreeSet<u32> = loads
        .flat_map(|load| {
            let value = load.split_once('(').filter(|(_, value)| value.contains("+0x"));
            [load.split([' ', ',']).nth(2).and_then(hex), value.and_then(|(_, value)| hex(value.split(' ').next()?))]
        })
        .flatten()
        .collect();
    let (mut code, mut ended) = (false, false);
    for line in text.lines() {
        if line.ends_with(">:") {
            code = !line.contains("-0x");
        }
        let mut parts = line.split('\t');
        let (Some(at), Some(hex), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(pc) = u32::from_str_radix(at.trim().trim_end_matches(':'), 16) else { continue };
        let (hex, name) = (hex.trim(), name.trim());
        if name.starts_with('.') || name.is_empty() {
            continue;
        }
        code &= !ended || constants.range(pc..pc + hex.len() as u32 / 2).next().is_none();
        ended = matches!(name.trim_end_matches(".n"), "ret" | "retw" | "j" | "jx" | "ill" | "call8" | "callx8");
        if !code {
            continue;
        }
        // A fetch always brings in four bytes; what follows must not matter.
        let junk = 0xa5a5_a5a5u32.checked_shl(hex.len() as u32 * 4).unwrap_or(0);
        let i = decode(pc, u32::from_str_radix(hex, 16).unwrap() | junk);
        if matches!(i.op, Op::Illegal | Op::Undecoded) {
            // The compiler puts those after what never returns.
            if !name.starts_with("ill") {
                wrong.push(line.trim().to_string());
            }
            continue;
        }
        seen += 1;
        let operands = parts.next().unwrap_or("").split('<').next().unwrap();
        let operands: Vec<&str> = operands.split([',', '(']).map(str::trim).filter(|s| !s.is_empty()).collect();
        let fields = [i.r, i.s, i.t];
        let registers = operands.iter().all(|o| match o.strip_prefix(['a', 'f', 'q']).and_then(|n| n.parse::<u8>().ok()) {
            Some(n) => fields.contains(&n),
            None => true,
        });
        let number = operands.last().and_then(|o| match o.strip_prefix("0x") {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None if o.len() == 8 && i.imm as u32 > 0x4000_0000 => u32::from_str_radix(o, 16).ok(),
            None => o.parse::<i32>().ok().map(|v| v as u32),
        });
        let same_name = plain(name) == format!("{:?}", i.op).to_lowercase();
        let odd = [Op::Extui, Op::Rsr, Op::Wsr, Op::Rur, Op::Wur, Op::ConstS, Op::Ldxq32];
        let same_number = odd.contains(&i.op) || number.is_none_or(|n| n == i.imm as u32);
        if i.len as usize * 2 != hex.len() || !same_name || !registers || !same_number {
            wrong.push(format!("{}  ->  {i:?}", line.trim()));
        }
    }
    println!("{seen} compared");
    assert!(seen > 10_000, "{seen}");
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
}
