//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod again;
pub mod agenda;
pub mod agents;
pub mod alarm;
pub mod apps;
pub mod arrange;
pub mod audio;
pub mod beam;
pub mod cage;
pub mod camera;
pub mod chosen;
pub mod clipboard;
pub mod cutout;
pub mod defaults;
pub mod desk;
pub mod desks;
pub mod dialogs;
pub mod dock;
pub mod dress;
pub mod drives;
pub mod files;
pub mod film;
pub mod folder;
pub mod frames;
pub mod git;
pub mod helper;
pub mod image;
pub mod keys;
pub mod knobs;
pub mod langs;
pub mod left;
pub mod library;
pub mod lights;
pub mod link;
pub mod look;
pub mod media;
pub mod menus;
pub mod moving;
pub mod net;
pub mod notify;
pub mod offers;
pub mod outline;
pub mod pad;
pub mod paper;
pub mod pdf;
pub mod phone;
pub mod pictures;
pub mod play;
pub mod ports;
pub mod power;
pub mod privacy;
pub mod procs;
pub mod pty;
pub mod reader;
pub mod remake;
pub mod roll;
pub mod room;
pub mod runs;
pub mod saver;
pub mod seek;
pub mod share;
pub mod sign;
pub mod snap;
pub mod sqlite;
pub mod stats;
pub mod store;
#[rustfmt::skip]
mod store_api;
pub mod system;
pub mod taskbar;
pub mod tidy;
pub mod tile;
pub mod touch;
pub mod tray;
pub mod util;
pub mod voice;
pub mod wallpaper;
pub mod web;
pub mod wheel;
pub mod wins;
pub mod wire;
pub mod zone;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};

/// Everything of Windows that was changed for as long as we run is as before. Safe to call at any time.
pub fn restore() {
    taskbar::restore();
    restore_rest();
}
/// All but the taskbar, which is about to be covered anyway.
pub fn restore_rest() {
    arrange::restore();
    frames::restore();
    pad::restore();
    desk::restore();
    defaults::folders_back();
    saver::restore();
    seek::hide(false);
}
