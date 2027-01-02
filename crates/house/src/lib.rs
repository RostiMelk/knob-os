#![no_std]
//! What the shell asks for, done for real. It runs beside the interface, on
//! another core or thread, and the two only talk through `link`.

extern crate alloc;

pub mod art;
pub mod aside;
pub mod assistant;
pub mod base64;
pub mod boxed;
pub mod chime;
pub mod coffee;
pub mod covers;
pub mod departures;
pub mod form;
pub mod http;
pub mod json;
pub mod lights;
pub mod link;
pub mod memory;
pub mod my_knob;
pub mod name;
pub mod net;
pub mod outside;
pub mod pages;
pub mod photo;
pub mod place;
pub mod portal;
pub mod power;
pub mod preferences;
pub mod qr;
pub mod socket;
pub mod sonos;
pub mod sounds;
pub mod speakers;
pub mod spotify;
pub mod update;
pub mod xml;
pub mod zone;

pub use memory::{Key, Memory};

/// How many connections all of this can have at once: for the covers of songs
/// and of playlists, for that of what's on, to a speaker, for the weather, for
/// timetables, for a recording, for a newer version, for what's on a podcast,
/// for the assistant, for where its answer will go and for faces at the office.
pub const CONNECTIONS: usize = covers::AT_ONCE + spotify::COVERS_AT_ONCE + coffee::FACES_AT_ONCE + 9;
