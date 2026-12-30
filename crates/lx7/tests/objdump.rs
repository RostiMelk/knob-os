//! Decodes every instruction of the built image and compares with Espressif's
//! disassembler. Skipped unless ./build-image.sh has been run.

use std::path::PathBuf;
use std::process::Command;

use lx7::decode::{Op, decode};

fn objdump() -> Option<String> {
    let image = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/image.elf");
    let gcc = PathBuf::from(std::env::var_os("HOME")?).join(".rustup/toolchains/esp/xtensa-esp-elf");
    let version = std::fs::read_dir(gcc).ok()?.next()?.ok()?.path();
    let tool = version.join("xtensa-esp-elf/bin/xtensa-esp32s3-elf-objdump");
    let out = Command::new(tool).args(["-d", "-j", ".text", "-j", ".iram"]).arg(image).output().ok()?;
    out.status.success().then(|| String::from_utf8(out.stdout).unwrap())
}

/// `ee.vld.128.ip` and `Vld128ip` both become `vld128ip`.
fn plain(name: &str) -> String {
    let name = name.strip_prefix("ee.").unwrap_or(name).trim_end_matches(".n");
    let name = if name.starts_with("rsr") || name.starts_with("wsr") { &name[..3] } else { name };
    name.replace(['.', '_'], "").to_lowercase()
}

#[test]
fn agrees_with_objdump() {
    let Some(text) = objdump() else {
        return eprintln!("skipped: no image or no Espressif toolchain");
    };
    let (mut seen, mut wrong) = (0, vec![]);
    // Sections open with constants, labeled as so far before the first function.
    // Some look like instructions.
    let mut code = false;
    for line in text.lines() {
        if line.ends_with(">:") {
            code = !line.contains("-0x");
        }
        let mut parts = line.split('\t');
        let (Some(at), Some(hex), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(pc) = u32::from_str_radix(at.trim().trim_end_matches(':'), 16) else { continue };
        let (hex, name) = (hex.trim(), name.trim());
        if !code {
            continue;
        }
        if name.starts_with('.') || name.is_empty() {
            continue;
        }
        // A fetch always brings in four bytes; what follows must not matter.
        let junk = 0xa5a5_a5a5u32.checked_shl(hex.len() as u32 * 4).unwrap_or(0);
        let i = decode(pc, u32::from_str_radix(hex, 16).unwrap() | junk);
        if matches!(i.op, Op::Illegal | Op::Undecoded) {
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
        let odd = [Op::Extui, Op::Rsr, Op::Wsr, Op::Rur, Op::Wur, Op::ConstS];
        let same_number = odd.contains(&i.op) || number.is_none_or(|n| n == i.imm as u32);
        if i.len as usize * 2 != hex.len() || !same_name || !registers || !same_number {
            wrong.push(format!("{}  ->  {i:?}", line.trim()));
        }
    }
    println!("{seen} instructions");
    assert!(seen > 10_000);
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
}
