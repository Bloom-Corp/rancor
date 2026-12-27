//! Everything the shell decides without asking Windows. All of it is unit-tested.
/// A list from `build.rs`. Each is asked for once and stays.
fn unpack(z: &[u8]) -> &'static [u8] {
    let mut v = vec![];
    let _ = std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(z), &mut v);
    v.leak()
}
fn unpack_text(z: &[u8]) -> &'static str {
    std::str::from_utf8(unpack(z)).unwrap_or("")
}

pub mod addon;
pub mod again;
pub mod agents;
pub mod answer;
pub mod ask;
pub mod backup;
pub mod bits;
pub mod board;
pub mod cal;
pub mod calc;
pub mod chat;
pub mod clock;
pub mod codes;
pub mod collage;
pub mod colouring;
pub mod config;
pub mod convert;
pub mod date;
pub mod desk;
pub mod doc;
pub mod dock;
pub mod edit;
pub mod emoji;
pub mod exif;
pub mod feeds;
pub mod film;
pub mod fit;
pub mod float;
pub mod gate;
pub mod gesture;
pub mod grid;
pub mod hands;
pub mod help;
pub mod i18n;
pub mod ics;
pub mod json;
pub mod layout;
pub mod leftover;
pub mod letters;
pub mod link;
pub mod listing;
pub mod lyrics;
pub mod markdown;
pub mod marks;
pub mod mcp;
pub mod media;
pub mod menubar;
pub mod mission;
pub mod night;
pub mod notes;
pub mod order;
pub mod paper;
pub mod phone;
pub mod photos;
pub mod places;
pub mod plain;
pub mod private;
pub mod profile;
pub mod qr;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod repo;
pub mod ring;
pub mod rules;
pub mod run;
pub mod same;
pub mod screens;
pub mod search;
pub mod shake;
pub mod share;
pub mod shop;
pub mod snap;
pub mod stash;
pub mod stitch;
pub mod store;
pub mod sun;
pub mod tags;
pub mod tasks;
pub mod term;
pub mod tiling;
pub mod toast;
pub mod tunes;
pub mod typing;
pub mod usage;
pub mod words;

pub use rancor_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Rancor";
