//! The part of libghostty-vt that is used here, as `include/ghostty/vt` of its release describes it.
use std::ffi::c_void;

pub type Handle = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ref {
    pub node: Handle,
    pub x: u16,
    pub y: u16,
}
pub const NOWHERE: Ref = Ref { node: std::ptr::null_mut(), x: 0, y: 0 };
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct At {
    pub x: u16,
    pub y: u32,
}
/// A place: on the page, or counted from the oldest row that is kept.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Point {
    pub tag: i32,
    /// The library keeps 16 bytes for this, as aligned as a `u64`.
    pub at: Room,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub union Room {
    pub at: At,
    pub room: [u64; 2],
}
pub const PAGE: i32 = 0;
pub const ALL: i32 = 2;
impl Point {
    pub fn new(tag: i32, x: u16, y: u32) -> Point {
        let mut at = Room { room: [0; 2] };
        at.at = At { x, y };
        Point { tag, at }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Str {
    pub ptr: *const u8,
    pub len: usize,
}
impl Str {
    pub fn of(s: &str) -> Str {
        Str { ptr: s.as_ptr(), len: s.len() }
    }
    /// # Safety
    /// Only as long as the library lends it.
    pub unsafe fn bytes<'a>(self) -> &'a [u8] {
        if self.ptr.is_null() || self.len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(self.ptr, self.len)
        }
    }
    /// # Safety
    /// Only as long as the library lends it.
    pub unsafe fn text(self) -> String {
        String::from_utf8_lossy(self.bytes()).into_owned()
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Colour {
    /// 0 none, 1 one of 256, 2 of its own.
    pub kind: u8,
    pub v: [u8; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Style {
    pub fg: Colour,
    pub bg: Colour,
    pub under: Colour,
    pub flags: u16,
    pub spare: u16,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Mode {
    pub mode: u16,
    pub on: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
    pub cell_w: u32,
    pub cell_h: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Win {
    pub key: u16,
    pub scan: u16,
    pub extended: bool,
    pub has_letter: bool,
    pub letter: u16,
}
#[repr(C)]
pub struct Content {
    pub mime: Str,
    pub data: Str,
}
#[repr(C)]
pub struct Written {
    pub place: i32,
    pub contents: *const Content,
    pub count: usize,
    pub name: Str,
    pub granted: bool,
    pub can_remember: bool,
    pub ctx: *const c_void,
    pub reply: extern "C" fn(*const Written, *const Reply),
}
#[repr(C)]
pub struct Reply {
    pub size: usize,
    pub result: i32,
    pub remember: bool,
}

// What can be asked of a terminal, and set in one.
pub mod get {
    pub const X: i32 = 3;
    pub const Y: i32 = 4;
    pub const SCREEN: i32 = 6;
    pub const KITTY: i32 = 8;
    pub const TITLE: i32 = 12;
    pub const FOLDER: i32 = 13;
    pub const PAST: i32 = 15;
    pub const MODE: i32 = 37;
}
pub mod set {
    pub const USER: i32 = 1;
    pub const ANSWER: i32 = 2;
    pub const BELL: i32 = 3;
    pub const VERSION: i32 = 5;
    pub const TITLE: i32 = 6;
    pub const SIZE: i32 = 7;
    pub const SCHEME: i32 = 8;
    pub const TEXT: i32 = 12;
    pub const BACK: i32 = 13;
    pub const PALETTE: i32 = 15;
    pub const PICTURES: i32 = 16;
    pub const CURSOR: i32 = 23;
    pub const BLINK: i32 = 24;
    pub const FOLDER: i32 = 26;
    pub const COPY: i32 = 27;
    pub const BYTES: i32 = 28;
    pub const LINES: i32 = 29;
    pub const PULL: i32 = 41;
}

extern "C" {
    pub fn ghostty_terminal_new(a: *const c_void, out: *mut Handle, cols: u16, rows: u16) -> i32;
    pub fn ghostty_terminal_free(t: Handle);
    pub fn ghostty_terminal_vt_write(t: Handle, b: *const u8, n: usize);
    pub fn ghostty_terminal_resize(t: Handle, cols: u16, rows: u16, cell_w: u32, cell_h: u32) -> i32;
    pub fn ghostty_terminal_get(t: Handle, what: i32, out: *mut c_void) -> i32;
    pub fn ghostty_terminal_set(t: Handle, what: i32, value: *const c_void) -> i32;
    pub fn ghostty_terminal_compress(t: Handle, mode: i32, out: *mut i32) -> i32;
    pub fn ghostty_terminal_grid_ref(t: Handle, p: Point, out: *mut Ref) -> i32;
    pub fn ghostty_terminal_grid_ref_track(t: Handle, p: Point, out: *mut Handle) -> i32;
    pub fn ghostty_tracked_grid_ref_free(r: Handle);
    pub fn ghostty_tracked_grid_ref_point(r: Handle, tag: i32, out: *mut At) -> i32;
    pub fn ghostty_tracked_grid_ref_set(r: Handle, t: Handle, p: Point) -> i32;
    pub fn ghostty_grid_ref_cell(r: *const Ref, out: *mut u64) -> i32;
    pub fn ghostty_grid_ref_row(r: *const Ref, out: *mut u64) -> i32;
    pub fn ghostty_grid_ref_style(r: *const Ref, out: *mut Style) -> i32;
    pub fn ghostty_grid_ref_graphemes(r: *const Ref, b: *mut u32, n: usize, out: *mut usize) -> i32;
    pub fn ghostty_grid_ref_hyperlink_uri(r: *const Ref, b: *mut u8, n: usize, out: *mut usize) -> i32;
    pub fn ghostty_cell_get(c: u64, what: i32, out: *mut c_void) -> i32;
    pub fn ghostty_row_get(r: u64, what: i32, out: *mut c_void) -> i32;
    pub fn ghostty_render_state_new(a: *const c_void, out: *mut Handle) -> i32;
    pub fn ghostty_render_state_free(s: Handle);
    pub fn ghostty_render_state_update(s: Handle, t: Handle) -> i32;
    pub fn ghostty_render_state_get(s: Handle, what: i32, out: *mut c_void) -> i32;
    pub fn ghostty_key_encoder_new(a: *const c_void, out: *mut Handle) -> i32;
    pub fn ghostty_key_encoder_free(k: Handle);
    pub fn ghostty_key_encoder_set(k: Handle, what: i32, value: *const c_void) -> i32;
    pub fn ghostty_key_encoder_set_from_terminal(k: Handle, t: Handle) -> i32;
    pub fn ghostty_key_encoder_encode(k: Handle, e: Handle, b: *mut u8, n: usize, out: *mut usize) -> i32;
    pub fn ghostty_key_event_new(a: *const c_void, out: *mut Handle) -> i32;
    pub fn ghostty_key_event_free(e: Handle);
    pub fn ghostty_key_event_set_action(e: Handle, a: i32) -> i32;
    pub fn ghostty_key_event_set_key(e: Handle, k: i32) -> i32;
    pub fn ghostty_key_event_set_mods(e: Handle, m: u16) -> i32;
    pub fn ghostty_key_event_set_consumed_mods(e: Handle, m: u16) -> i32;
    pub fn ghostty_key_event_set_utf8(e: Handle, s: Str) -> i32;
    pub fn ghostty_key_event_set_unshifted_codepoint(e: Handle, c: u32) -> i32;
    pub fn ghostty_key_event_set_win32(e: Handle, w: Win) -> i32;
}
