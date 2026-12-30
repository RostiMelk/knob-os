//! What someone may have meant, as it's heard and not read.

use alloc::string::String;

/// Only what can be heard: `NRK P3` and `nrk p 3` are the same.
fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The one that's called that, or else the one whose name has the least besides
/// it. A name can also be a good part of what they said.
pub fn pick<'a>(wanted: &str, names: impl Iterator<Item = &'a str>) -> Option<usize> {
    let wanted = plain(wanted);
    if wanted.is_empty() {
        return None;
    }
    let apart = |name: &str| {
        let name = plain(name);
        let close = name.contains(&wanted) || (name.len() * 3 >= wanted.len() && wanted.contains(&name));
        close.then(|| name.len().abs_diff(wanted.len()))
    };
    names.enumerate().filter_map(|(i, name)| Some((apart(name)?, i))).min().map(|(_, i)| i)
}
