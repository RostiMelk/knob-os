#![no_std]
//! What the shell asks for, done for real. It runs beside the interface, on
//! another core or thread, and the two only talk through `link`.

extern crate alloc;

pub mod art;
pub mod chime;
pub mod covers;
pub mod form;
pub mod http;
pub mod json;
pub mod link;
pub mod memory;
pub mod net;
pub mod outside;
pub mod pages;
pub mod portal;
pub mod power;
pub mod preferences;
pub mod qr;
pub mod sonos;
pub mod speakers;
pub mod spotify;
pub mod xml;
pub mod zone;

pub use memory::{Key, Memory};
