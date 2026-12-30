//! Just enough XML for what speakers send. Theirs has no comments, no CDATA
//! and no surprises, but it does put documents, escaped, inside others.

use alloc::string::String;

/// The text of the first `tag` without attributes.
pub fn text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let after = |s: &'a str, close: bool| {
        s.match_indices('<').find_map(|(i, _)| {
            let rest = &s[i + 1..];
            let rest = if close { rest.strip_prefix('/')? } else { rest };
            Some((i, rest.strip_prefix(tag)?.strip_prefix('>')?))
        })
    };
    let (_, inside) = after(xml, false)?;
    let (end, _) = after(inside, true)?;
    Some(&inside[..end])
}

/// An attribute of the tag that `xml` begins in.
pub fn attribute<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let tag = &xml[..xml.find('>')?];
    tag.match_indices(name).find_map(|(i, _)| {
        let value = tag[i + name.len()..].strip_prefix("=\"")?;
        let whole = i == 0 || tag[..i].ends_with(' ');
        whole.then(|| value.split('"').next()).flatten()
    })
}

const NAMED: [(&str, char); 5] = [("&lt;", '<'), ("&gt;", '>'), ("&amp;", '&'), ("&quot;", '"'), ("&apos;", '\'')];

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let numbered = || {
            let (number, after) = rest.strip_prefix("&#")?.split_once(';')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            Some((char::from_u32(code)?, after))
        };
        let named = NAMED.iter().find_map(|(name, c)| Some((*c, rest.strip_prefix(name)?)));
        let (c, after) = named.or_else(numbered).unwrap_or(('&', &rest[1..]));
        out.push(c);
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match NAMED.iter().find(|(_, named)| *named == c && c != '\'') {
            Some((name, _)) => out.push_str(name),
            None => out.push(c),
        }
    }
    out
}
