#![no_std]
//! What the shell asks for, done for real. It runs beside the interface, on
//! another core or thread, and the two only talk through `link`.

extern crate alloc;

pub mod art;
pub mod chime;
pub mod covers;
pub mod http;
pub mod json;
pub mod link;
pub mod net;
pub mod outside;
pub mod portal;
pub mod power;
pub mod preferences;
pub mod sky;
pub mod sonos;
pub mod spotify;
pub mod xml;
pub mod zone;

use alloc::string::String;

/// How every page for phones starts, so that they look alike.
static HEAD: &str = include_str!("../baked/head.html");

/// What the knob remembers when it's switched off, by name.
pub trait Memory {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
}

impl<M: Memory> Memory for &M {
    fn get(&self, key: &str) -> Option<String> {
        (**self).get(key)
    }

    fn set(&self, key: &str, value: &str) {
        (**self).set(key, value)
    }
}
