//! Finding things in JSON without building all of it. Good for answers whose
//! shape is known, and there's always one kind of thing under a name.

use alloc::format;
use alloc::string::String;

/// The value after the first `"name":`, wherever it is.
pub fn value<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let bytes = json.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'"' {
            at += 1;
            continue;
        }
        let end = string_end(bytes, at)?;
        let after = json[end..].trim_start();
        if &json[at + 1..end - 1] == name
            && let Some(rest) = after.strip_prefix(':')
        {
            return Some(rest.trim_start());
        }
        at = end;
    }
    None
}

/// Past the closing quote of the string that starts at `at`.
fn string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    loop {
        match bytes.get(i)? {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
}

pub fn items(array: &str) -> impl Iterator<Item = &str> {
    let mut rest = array.trim_start().strip_prefix('[').unwrap_or("");
    core::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        if rest.is_empty() || rest.starts_with(']') {
            return None;
        }
        let (item, after) = rest.split_at(end(rest)?);
        rest = after;
        Some(item)
    })
}

/// Like `value`, but only an object's own, not one of something inside of it.
pub fn own<'a>(object: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = object.trim_start().strip_prefix('{')?;
    loop {
        rest = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        if !rest.starts_with('"') {
            return None;
        }
        let key = string_end(rest.as_bytes(), 0)?;
        let after = rest[key..].trim_start().strip_prefix(':')?.trim_start();
        let (v, next) = after.split_at(end(after)?);
        if &rest[1..key - 1] == name {
            return Some(v);
        }
        rest = next;
    }
}

pub fn plain(v: &str) -> Option<String> {
    v.starts_with('"').then(|| string_end(v.as_bytes(), 0).map(|end| unescape(&v[1..end - 1])))?
}

/// Where the value that `json` starts with ends.
fn end(json: &str) -> Option<usize> {
    let bytes = json.as_bytes();
    let (mut depth, mut at) = (0, 0);
    loop {
        match bytes.get(at)? {
            b'"' => at = string_end(bytes, at)? - 1,
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 0 => return Some(at),
            b'}' | b']' => depth -= 1,
            b',' if depth == 0 => return Some(at),
            _ => {}
        }
        at += 1;
        if depth == 0 && matches!(bytes[at - 1], b'"' | b'}' | b']') {
            return Some(at);
        }
    }
}

pub fn text(json: &str, name: &str) -> Option<String> {
    value(json, name).and_then(plain)
}

pub fn number(json: &str, name: &str) -> Option<f64> {
    let v = value(json, name)?;
    let end = v.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E')).unwrap_or(v.len());
    v[..end].parse().ok()
}

/// What's between a value's own brackets, them included.
pub fn inside<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let v = value(json, name)?;
    Some(&v[..end(v)?])
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    let hex = |chars: &mut core::str::Chars| {
        let code = chars.as_str().get(..4).and_then(|h| u32::from_str_radix(h, 16).ok());
        chars.by_ref().take(4).for_each(drop);
        code.unwrap_or(0xfffd)
    };
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b' | 'f') => ' ',
            Some('u') => {
                let mut code = hex(&mut chars);
                // Characters past the first 65,536 come in two halves.
                if (0xd800..0xdc00).contains(&code) && chars.as_str().starts_with("\\u") {
                    chars.by_ref().take(2).for_each(drop);
                    code = 0x10000 + ((code - 0xd800) << 10) + (hex(&mut chars).wrapping_sub(0xdc00) & 0x3ff);
                }
                char::from_u32(code).unwrap_or('\u{fffd}')
            }
            Some(c) => c,
            None => break,
        });
    }
    out
}

/// A text as JSON has it. It can also be in a script on a page.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' | '<' | '\0'..='\x1f' | '\u{2028}' | '\u{2029}' => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}
