//! What a terminal shows. Ghostty's engine (libghostty-vt) reads what programs write and keeps the
//! page; this asks it for rows, and tells it about keys. It knows nothing about windows or processes.
mod raw;
use rancor_core::term::{Cell, Ink, Modes, Mouse, Row, Shape, BOLD, DIM, HIDDEN, ITALIC, STRUCK, TURNED, UNDER};
use raw::*;
use std::ffi::c_void;
use std::ptr::null_mut;

/// What the engine told us while it was reading.
#[derive(Default)]
struct Said {
    answer: Vec<u8>,
    bell: bool,
    title: bool,
    folder: bool,
    copied: Option<String>,
    size: Size,
    dark: bool,
}
unsafe fn said<'a>(user: *mut c_void) -> &'a mut Said {
    &mut *(user as *mut Said)
}
extern "C" fn on_answer(_: Handle, user: *mut c_void, b: *const u8, n: usize) {
    unsafe { said(user).answer.extend_from_slice(Str { ptr: b, len: n }.bytes()) }
}
extern "C" fn on_bell(_: Handle, user: *mut c_void) {
    unsafe { said(user).bell = true }
}
extern "C" fn on_title(_: Handle, user: *mut c_void) {
    unsafe { said(user).title = true }
}
extern "C" fn on_folder(_: Handle, user: *mut c_void) {
    unsafe { said(user).folder = true }
}
extern "C" fn on_version(_: Handle, _: *mut c_void) -> Str {
    Str::of("Rancor")
}
extern "C" fn on_size(_: Handle, user: *mut c_void, out: *mut Size) -> bool {
    unsafe { *out = said(user).size };
    true
}
extern "C" fn on_scheme(_: Handle, user: *mut c_void, out: *mut i32) -> bool {
    unsafe { *out = said(user).dark as i32 };
    true
}
extern "C" fn on_copy(_: Handle, user: *mut c_void, w: *const Written) {
    unsafe {
        let v = &*w;
        let all = if v.contents.is_null() { &[][..] } else { std::slice::from_raw_parts(v.contents, v.count) };
        let text = all.iter().find(|c| c.mime.bytes().starts_with(b"text/plain")).map(|c| c.data.text()).filter(|s| !s.is_empty());
        // 0: done. 2: this cannot be kept.
        let result = if text.is_some() { 0 } else { 2 };
        if text.is_some() {
            said(user).copied = text;
        }
        (v.reply)(w, &Reply { size: size_of::<Reply>(), result, remember: false });
    }
}

/// A key as Windows tells about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    /// Its number in Windows, and the one of its place on the keyboard.
    pub key: u16,
    pub scan: u16,
    pub extended: bool,
    /// 1 for shift, 2 for alt, 4 for ctrl.
    pub mods: u8,
    /// What it writes without Ctrl and Alt, and without any other key.
    pub text: String,
    pub plain: Option<char>,
    pub move_: Move,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Move {
    Up,
    #[default]
    Down,
    /// It is held and comes again.
    Again,
}
impl Press {
    /// Is it a key that has a name in a terminal?
    pub fn known(&self) -> bool {
        named(self.key, self.extended) != 0
    }
}
/// What the engine calls a key.
fn named(key: u16, extended: bool) -> i32 {
    match key {
        0x41..=0x5A => 20 + key as i32 - 0x41,
        0x30..=0x39 => 6 + key as i32 - 0x30,
        0x60..=0x69 => 80 + key as i32 - 0x60,
        0x70..=0x87 => 121 + key as i32 - 0x70,
        0x08 => 53,
        0x09 => 64,
        0x0D if extended => 97,
        0x0D => 58,
        0x13 => 150,
        0x1B => 120,
        0x20 => 63,
        0x21 => 74,
        0x22 => 73,
        0x23 => 69,
        0x24 => 71,
        0x25 => 76,
        0x26 => 78,
        0x27 => 77,
        0x28 => 75,
        0x2D => 72,
        0x2E => 68,
        0x5D => 55,
        0x6A => 104,
        0x6B => 90,
        0x6D => 107,
        0x6E => 95,
        0x6F => 96,
        0xBA => 49,
        0xBB => 16,
        0xBC => 5,
        0xBD => 46,
        0xBE => 47,
        0xBF => 50,
        0xC0 => 1,
        0xDB => 3,
        0xDC => 2,
        0xDD => 4,
        0xDE => 48,
        0xE2 => 17,
        _ => 0,
    }
}

pub struct Term {
    t: Handle,
    /// Holds the look of the cursor, which cannot be asked for in another way.
    look: Handle,
    keys: Handle,
    event: Handle,
    /// Stays with the row that was the first of the page.
    pin: Handle,
    said: Box<Said>,
    whole: bool,
    pub w: usize,
    pub h: usize,
    /// How many rows have gone out at the top and can still be seen.
    pub past: usize,
    pub mode: Modes,
    /// Which exact keys a program has asked for; 0: none.
    pub kitty: u8,
    pub title: String,
    pub folder: String,
    pub bell: bool,
    /// What a program wants to have on the clipboard.
    pub copied: Option<String>,
    /// What it wants to say back.
    pub answer: Vec<u8>,
    /// Goes up with every change.
    pub turn: u64,
    /// Rows that have gone out at the top since the beginning, also those that are forgotten.
    pub gone: u64,
    /// Nothing is to be shown before the program is ready with its page.
    pub held: bool,
    /// How much of the past was made smaller in memory, as the engine counts it.
    pub packed: bool,
}
// One at a time uses it; it does not care from which thread.
unsafe impl Send for Term {}
impl Drop for Term {
    fn drop(&mut self) {
        unsafe {
            ghostty_tracked_grid_ref_free(self.pin);
            ghostty_key_event_free(self.event);
            ghostty_key_encoder_free(self.keys);
            ghostty_render_state_free(self.look);
            ghostty_terminal_free(self.t);
        }
    }
}

impl Term {
    pub fn new(w: usize, h: usize) -> Term {
        let (w, h) = (w.clamp(2, 4000), h.clamp(1, 4000));
        let none = std::ptr::null();
        let (mut t, mut look, mut keys, mut event, mut pin) = (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
        unsafe {
            let bad = ghostty_terminal_new(none, &mut t, w as u16, h as u16)
                | ghostty_render_state_new(none, &mut look)
                | ghostty_key_encoder_new(none, &mut keys)
                | ghostty_key_event_new(none, &mut event)
                | ghostty_terminal_grid_ref_track(t, Point::new(PAGE, 0, 0), &mut pin);
            assert!(bad == 0, "no memory for a terminal");
        }
        let size = Size { rows: h as u16, columns: w as u16, cell_w: 8, cell_h: 16 };
        let mut said = Box::new(Said { size, dark: true, ..Default::default() });
        let user: *mut Said = &mut *said;
        let mut me = Term {
            t,
            look,
            keys,
            event,
            pin,
            said,
            whole: false,
            w,
            h,
            past: 0,
            mode: Modes::default(),
            kitty: 0,
            title: String::new(),
            folder: String::new(),
            bell: false,
            copied: None,
            answer: vec![],
            turn: 0,
            gone: 0,
            held: false,
            packed: false,
        };
        me.set(set::USER, user as _);
        me.set(set::ANSWER, on_answer as *const c_void);
        me.set(set::BELL, on_bell as *const c_void);
        me.set(set::TITLE, on_title as *const c_void);
        me.set(set::FOLDER, on_folder as *const c_void);
        me.set(set::VERSION, on_version as *const c_void);
        me.set(set::SIZE, on_size as *const c_void);
        me.set(set::SCHEME, on_scheme as *const c_void);
        me.set(set::COPY, on_copy as *const c_void);
        // A line where the next letter goes, until a program wants something else.
        me.with(set::CURSOR, 0i32);
        me.with(set::BLINK, true);
        // Pictures are not shown, and programs are told so.
        me.with(set::PICTURES, 0u64);
        me.with(set::BYTES, usize::MAX);
        // Windows' console keeps a page of its own and cannot bring rows back.
        me.with(set::PULL, false);
        me.keep(10_000);
        me.see();
        me
    }
    fn set(&mut self, what: i32, value: *const c_void) {
        unsafe { ghostty_terminal_set(self.t, what, value) };
    }
    fn with<T>(&mut self, what: i32, value: T) {
        self.set(what, &value as *const T as _);
    }
    fn get<T: Copy>(&self, what: i32, mut start: T) -> T {
        unsafe { ghostty_terminal_get(self.t, what, &mut start as *mut T as _) };
        start
    }
    fn on(&self, mode: u16) -> bool {
        self.get(get::MODE, Mode { mode, on: false }).on
    }
    /// How many rows are kept after they have gone out.
    pub fn keep(&mut self, rows: usize) {
        self.with(set::LINES, rows);
        self.follow();
    }
    /// The colours it is shown in; some programs ask for them.
    pub fn colours(&mut self, text: (u8, u8, u8), back: (u8, u8, u8), all: &[(u8, u8, u8); 256]) {
        self.with(set::TEXT, [text.0, text.1, text.2]);
        self.with(set::BACK, [back.0, back.1, back.2]);
        self.with(set::PALETTE, all.map(|c| [c.0, c.1, c.2]));
        self.said.dark = back.0 as u32 + back.1 as u32 + (back.2 as u32) < 384;
    }
    /// How large a letter is, in points of the screen; some programs ask for it.
    pub fn letter(&mut self, w: u32, h: u32) {
        (self.said.size.cell_w, self.said.size.cell_h) = (w, h);
    }
    /// Forget what has gone out at the top.
    pub fn forget(&mut self) {
        self.feed(b"\x1b[3J");
    }
    /// A program has the whole window.
    pub fn whole(&self) -> bool {
        self.whole
    }
    /// All rows there are, those that have gone out first.
    pub fn rows(&self) -> usize {
        self.past + self.h
    }
    /// Where the next letter goes, on the screen.
    pub fn cursor(&self) -> (usize, usize) {
        ((self.get(get::X, 0u16) as usize).min(self.w - 1), self.get(get::Y, 0u16) as usize)
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        unsafe { ghostty_terminal_vt_write(self.t, bytes.as_ptr(), bytes.len()) };
        self.follow();
        // The order for another cursor ends with this letter.
        if bytes.contains(&b'q') || self.on(12) != self.mode.blink {
            self.see();
        }
        let m = &mut self.said;
        self.answer.append(&mut m.answer);
        self.bell |= std::mem::take(&mut m.bell);
        if let Some(s) = m.copied.take() {
            self.copied = Some(s);
        }
        let (title, folder) = (std::mem::take(&mut m.title), std::mem::take(&mut m.folder));
        if title {
            let s = unsafe { self.get(get::TITLE, Str::of("")).text() };
            self.title = s.chars().filter(|c| !c.is_control()).take(200).collect();
        }
        if folder {
            let s = unsafe { self.get(get::FOLDER, Str::of("")).text() };
            self.folder = place(&s);
        }
    }
    /// Learn what has changed.
    fn follow(&mut self) {
        self.turn += 1;
        self.packed = false;
        let whole = self.get(get::SCREEN, 0i32) == 1;
        let past = self.get(get::PAST, 0usize);
        // Where the row is now that was the first of the page: as far as it is up, so much has gone out.
        let mut at = At::default();
        let known = unsafe { ghostty_tracked_grid_ref_point(self.pin, ALL, &mut at) } == 0;
        if whole != self.whole {
            // Another page. Nothing that was remembered about the old one is true for it.
            self.gone += (self.past + self.h + past) as u64;
        } else if known {
            self.gone += past.saturating_sub(at.y as usize) as u64;
        } else {
            self.gone += (past + self.h) as u64;
        }
        (self.whole, self.past) = (whole, past);
        unsafe { ghostty_tracked_grid_ref_set(self.pin, self.t, Point::new(PAGE, 0, 0)) };
        self.kitty = self.get(get::KITTY, 0u8);
        self.held = self.on(2026);
        let mouse = if self.on(1003) {
            Mouse::Moves
        } else if self.on(1002) {
            Mouse::Drags
        } else if self.on(1000) || self.on(9) {
            Mouse::Clicks
        } else {
            Mouse::Off
        };
        let old = self.mode;
        self.mode = Modes { paste: self.on(2004), focus: self.on(1004), mouse, fine_mouse: self.on(1006), keys: self.on(9001), cursor: self.on(25), ..old };
    }
    /// Learn what the cursor looks like.
    fn see(&mut self) {
        let (mut shape, mut blink) = (0i32, true);
        unsafe {
            ghostty_render_state_update(self.look, self.t);
            ghostty_render_state_get(self.look, 10, &mut shape as *mut i32 as _);
            ghostty_render_state_get(self.look, 12, &mut blink as *mut bool as _);
        }
        self.mode.shape = match shape {
            0 => Shape::Bar,
            2 => Shape::Line,
            _ => Shape::Block,
        };
        self.mode.blink = blink;
    }
    /// Another size. Lines that were broken come together again, as Windows' console does it on its side.
    pub fn resize(&mut self, w: usize, h: usize) {
        let (w, h) = (w.clamp(2, 4000), h.clamp(1, 4000));
        if (w, h) == (self.w, self.h) {
            return;
        }
        let s = &mut self.said.size;
        (s.columns, s.rows) = (w as u16, h as u16);
        unsafe { ghostty_terminal_resize(self.t, w as u16, h as u16, s.cell_w, s.cell_h) };
        // Rows were broken in other places: what was remembered about them is not true any more.
        self.gone += (self.past + self.h) as u64;
        (self.w, self.h) = (w, h);
        self.follow();
        self.answer.append(&mut self.said.answer);
    }
    /// Make what has gone out smaller in memory, a little at a time. True: there is more to do.
    pub fn pack(&mut self) -> bool {
        let mut r = 0;
        unsafe { ghostty_terminal_compress(self.t, 0, &mut r) };
        self.packed = r != 1;
        !self.packed
    }

    fn at(&self, x: usize, y: usize) -> Ref {
        let mut r = NOWHERE;
        unsafe { ghostty_terminal_grid_ref(self.t, Point::new(ALL, x as u16, y as u32), &mut r) };
        r
    }
    /// One row, counted from the oldest that is kept.
    pub fn row(&self, i: usize) -> Row {
        let mut row = Row::default();
        let mut at = self.at(0, i);
        if at.node.is_null() {
            return row;
        }
        unsafe {
            let (mut r, mut goes_on, mut prompt) = (0u64, false, 0i32);
            ghostty_grid_ref_row(&at, &mut r);
            ghostty_row_get(r, 1, &mut goes_on as *mut bool as _);
            ghostty_row_get(r, 6, &mut prompt as *mut i32 as _);
            (row.goes_on, row.mark) = (goes_on, prompt == 1);
            row.cells.reserve(self.w);
            // The cells of a row lie beside each other.
            for x in 0..self.w as u16 {
                at.x = x;
                let mut c = 0u64;
                ghostty_grid_ref_cell(&at, &mut c);
                row.cells.push(self.cell(c, &at, &mut row.more));
            }
        }
        while row.cells.last().is_some_and(|c| c.plain()) {
            row.cells.pop();
        }
        row
    }
    unsafe fn cell(&self, c: u64, at: &Ref, more: &mut Vec<(u16, char)>) -> Cell {
        let mut out = Cell::default();
        if c == 0 {
            return out;
        }
        fn get<T>(c: u64, what: i32, mut v: T) -> T {
            unsafe { ghostty_cell_get(c, what, &mut v as *mut T as _) };
            v
        }
        match get(c, 2, 0i32) {
            // Only a colour, no letter.
            2 => out.bg = Ink::Of(get(c, 10, 0u8)),
            3 => {
                let [r, g, b] = get(c, 11, [0u8; 3]);
                out.bg = Ink::Rgb(r, g, b);
            }
            kind => {
                out.c = char::from_u32(get(c, 1, 0u32)).filter(|c| *c >= ' ').unwrap_or(' ');
                if kind == 1 {
                    let (mut b, mut n) = ([0u32; 16], 0usize);
                    if ghostty_grid_ref_graphemes(at, b.as_mut_ptr(), 16, &mut n) == 0 {
                        more.extend(b[..n].iter().skip(1).filter_map(|u| char::from_u32(*u)).map(|c| (at.x, c)));
                    }
                }
            }
        }
        // 3 stands at the end of a row where a wide letter had no room.
        out.half = match get(c, 3, 0i32) {
            1 => 1,
            2 => 2,
            _ => 0,
        };
        out.link = get(c, 7, false) as u16;
        if get(c, 5, false) {
            let mut s = Style::default();
            ghostty_grid_ref_style(at, &mut s);
            let ink = |c: Colour| match c.kind {
                0 => Ink::Usual,
                1 => Ink::Of(c.v[0]),
                _ => Ink::Rgb(c.v[0], c.v[1], c.v[2]),
            };
            out.fg = ink(s.fg);
            if s.bg.kind != 0 {
                out.bg = ink(s.bg);
            }
            let f = s.flags;
            let is = |bit: u16, ours: u8| if f & bit != 0 { ours } else { 0 };
            out.style = is(1, BOLD) | is(2, ITALIC) | is(4, DIM) | is(16, TURNED) | is(32, HIDDEN) | is(64, STRUCK) | is(7 << 8, UNDER);
        }
        out
    }

    /// The text between two places, given as row and column; the second one is not part of it.
    pub fn text(&self, from: (usize, usize), to: (usize, usize)) -> String {
        let mut s = String::new();
        for y in from.0..=to.0.min(self.rows() - 1) {
            let r = self.row(y);
            let (a, b) = (if y == from.0 { from.1 } else { 0 }, if y == to.0 { to.1 } else { usize::MAX });
            let t = r.text(a, b);
            if r.goes_on && y != to.0 {
                s.push_str(&t);
            } else {
                s.push_str(if y == to.0 { &t } else { t.trim_end() });
                if y != to.0 {
                    s.push('\n');
                }
            }
        }
        s
    }
    /// The word around a place: from where to where.
    pub fn word_at(&self, y: usize, x: usize) -> (usize, usize) {
        let r = self.row(y);
        let part = |x: usize| {
            let c = r.get(x);
            c.half == 2 || !(c.c.is_whitespace() || "\"'`()[]{}<>|;,│".contains(c.c))
        };
        if !part(x) {
            return (x, x + 1);
        }
        let a = (0..x).rev().take_while(|x| part(*x)).last().unwrap_or(x);
        let b = (x..self.w).take_while(|x| part(*x)).last().unwrap_or(x) + 1;
        (a, b)
    }
    /// The address a place leads to: one the program has given, or one that is written there.
    pub fn link_at(&self, y: usize, x: usize) -> Option<String> {
        let here = self.row(y);
        if here.get(x).link > 0 {
            let (at, mut n) = (self.at(x, y), 0);
            unsafe {
                ghostty_grid_ref_hyperlink_uri(&at, null_mut(), 0, &mut n);
                let mut b = vec![0u8; n];
                ghostty_grid_ref_hyperlink_uri(&at, b.as_mut_ptr(), n, &mut n);
                return Some(String::from_utf8_lossy(&b).into_owned()).filter(|s| !s.is_empty());
            }
        }
        // It may run over the end of the row.
        let mut a = y;
        while a > 0 && y - a < 8 && self.row(a - 1).goes_on {
            a -= 1;
        }
        let (mut s, mut at) = (String::new(), 0);
        for i in a..self.rows() {
            let r = self.row(i);
            if i == y {
                at = s.len() + r.text(0, x).len();
            }
            s.push_str(&r.text(0, usize::MAX));
            if !r.goes_on || i > y + 8 {
                break;
            }
        }
        let at = at.min(s.len());
        let from = ["https://", "http://", "file://"].iter().filter_map(|k| s.match_indices(k).map(|m| m.0).take_while(|i| *i <= at).last()).max()?;
        let end = s[from..].find(|c: char| c.is_whitespace() || "\"'`<>|│".contains(c)).map_or(s.len(), |n| from + n);
        let url = s[from..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
        (from + url.len() > at && url.len() > 9).then(|| url.to_string())
    }
    /// Where `what` stands, as row and columns, the first one first.
    pub fn find(&self, what: &str) -> Vec<(usize, usize, usize)> {
        let k: Vec<char> = what.to_lowercase().chars().collect();
        if k.is_empty() {
            return vec![];
        }
        let mut v = vec![];
        for y in 0..self.rows() {
            let r = self.row(y);
            let low: Vec<char> = r.cells.iter().map(|c| if c.half == 2 { '\0' } else { c.c.to_lowercase().next().unwrap_or(c.c) }).collect();
            let mut x = 0;
            while x + k.len() <= low.len() {
                if low[x..].starts_with(&k) {
                    v.push((y, x, x + k.len()));
                    x += k.len();
                } else {
                    x += 1;
                }
            }
        }
        v
    }

    /// A key as the program is told about it, in the way it has asked for. Nothing: it does not want to know.
    pub fn key(&mut self, p: &Press) -> Vec<u8> {
        // Windows' console understands its own words best. A program that wants exact keys gets those.
        let own = self.kitty == 0 && self.mode.keys;
        let mods = (p.mods & 1) as u16 | ((p.mods & 4) as u16) >> 1 | ((p.mods & 2) as u16) << 1;
        let used = if p.text.is_empty() { 0 } else { mods & 1 };
        unsafe {
            ghostty_key_encoder_set_from_terminal(self.keys, self.t);
            ghostty_key_encoder_set(self.keys, 9, &own as *const bool as _);
            ghostty_key_event_set_key(self.event, named(p.key, p.extended));
            ghostty_key_event_set_mods(self.event, mods);
            ghostty_key_event_set_consumed_mods(self.event, used);
            ghostty_key_event_set_utf8(self.event, Str::of(&p.text));
            ghostty_key_event_set_unshifted_codepoint(self.event, p.plain.map_or(0, |c| c as u32));
            ghostty_key_event_set_win32(self.event, Win { key: p.key, scan: p.scan & 0xFF, extended: p.extended, ..Default::default() });
        }
        let mut out = self.encode(p.move_);
        if own && p.move_ != Move::Up {
            // It also hears that the key was let go.
            out.append(&mut self.encode(Move::Up));
        }
        unsafe { ghostty_key_event_set_utf8(self.event, Str::of("")) };
        out
    }
    fn encode(&mut self, m: Move) -> Vec<u8> {
        let (mut b, mut n) = (vec![0u8; 128], 0);
        unsafe {
            ghostty_key_event_set_action(self.event, m as i32);
            if ghostty_key_encoder_encode(self.keys, self.event, b.as_mut_ptr(), b.len(), &mut n) != 0 {
                n = 0;
            }
        }
        b.truncate(n);
        b
    }
}
/// The folder a command line says it is in, as Windows writes it.
fn place(s: &str) -> String {
    match s.strip_prefix("file://") {
        Some(p) => p[p.find('/').unwrap_or(0)..].trim_start_matches('/').replace('/', "\\"),
        None => s.trim_matches('"').into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// How fast it reads and shows; run by hand, with a file of its own.
    #[test]
    #[ignore]
    fn speed() {
        let b = std::fs::read(std::env::var("RANCOR_FILE").unwrap()).unwrap();
        let mut t = Term::new(120, 40);
        let since = std::time::Instant::now();
        b.chunks(4096).for_each(|c| t.feed(c));
        println!("{} MB in {:?}, {} rows", b.len() / 1_000_000, since.elapsed(), t.rows());
        let since = std::time::Instant::now();
        let n: usize = (0..200).map(|_| (t.past..t.rows()).map(|y| t.row(y).cells.len()).sum::<usize>()).sum();
        println!("a page in {:?} ({n})", since.elapsed() / 200);
        let since = std::time::Instant::now();
        println!("{} found in {:?}", t.find("zebra").len(), since.elapsed());
        let since = std::time::Instant::now();
        let mut n = 1;
        while t.pack() {
            n += 1;
        }
        println!("packed in {n} steps, {:?}", since.elapsed());
    }
    fn shown(t: &Term) -> Vec<String> {
        let mut v: Vec<String> = (0..t.rows()).map(|y| t.row(y).text(0, 999).trim_end().to_string()).collect();
        while v.last().is_some_and(|s| s.is_empty()) {
            v.pop();
        }
        v
    }
    fn of(w: usize, h: usize, s: &str) -> Term {
        let mut t = Term::new(w, h);
        t.feed(s.as_bytes());
        t
    }
    #[test]
    fn letters_and_lines() {
        let t = of(10, 3, "hello\r\nworld of letters\r\nx");
        assert_eq!(shown(&t), ["hello", "world of l", "etters", "x"]);
        assert!(t.row(1).goes_on && !t.row(2).goes_on);
        assert_eq!((t.cursor(), t.past), ((1, 2), 1));
        assert_eq!(t.text((1, 0), (2, 6)), "world of letters");
        // The last column alone does not start a new row.
        assert_eq!(of(5, 2, "12345").cursor(), (4, 0));
        assert_eq!(shown(&of(5, 2, "12345\r\n6")), ["12345", "6"]);
    }
    #[test]
    fn colours_and_styles() {
        let t = of(20, 2, "\x1b[1;31mr\x1b[38;2;1;2;3mg\x1b[38:2::4:5:6mb\x1b[48;5;200;4mu\x1b[0mn\x1b[97mw\x1b[0;2;3;7;8;9mx");
        let c = |x| t.row(0).get(x);
        assert_eq!((c(0).fg, c(0).style), (Ink::Of(1), BOLD));
        assert_eq!((c(1).fg, c(2).fg), (Ink::Rgb(1, 2, 3), Ink::Rgb(4, 5, 6)));
        assert_eq!((c(3).bg, c(3).style), (Ink::Of(200), BOLD | UNDER));
        assert_eq!((c(4), c(5).fg), (Cell { c: 'n', ..Cell::default() }, Ink::Of(15)));
        assert_eq!(c(6).style, DIM | ITALIC | TURNED | HIDDEN | STRUCK);
        // Wiping takes the colour behind along.
        assert_eq!(of(4, 2, "\x1b[44m\x1b[K").row(0).get(3).bg, Ink::Of(4));
        assert_eq!(of(4, 2, "\x1b[48;2;9;8;7m\x1b[K").row(0).get(3).bg, Ink::Rgb(9, 8, 7));
    }
    #[test]
    fn wide_letters_and_accents() {
        let t = of(5, 3, "ab漢字");
        assert_eq!((t.row(0).text(0, 9), t.row(1).text(0, 9)), ("ab漢".into(), "字".into()));
        assert_eq!((t.row(0).get(2).half, t.row(0).get(3).half), (1, 2));
        assert_eq!(of(9, 1, "e\u{301}x").row(0).text(0, 9), "e\u{301}x");
        assert_eq!(of(6, 1, "\x1b(0qx\x1b(Bq").row(0).text(0, 9), "─│q");
    }
    #[test]
    fn beside_each_other() {
        // Two halves of a window that move for themselves, as tmux does it.
        let t = of(9, 3, "aaaa|1111\r\nbbbb|2222\r\ncccc|3333\x1b[?69h\x1b[6;9s\x1b[S");
        assert_eq!(shown(&t), ["aaaa|2222", "bbbb|3333", "cccc|"]);
    }
    #[test]
    fn a_program_with_the_whole_window() {
        let mut t = of(10, 3, "shell\x1b[?1049h\x1b[2J\x1b[Heditor");
        assert!(t.whole() && t.past == 0);
        assert_eq!(shown(&t), ["editor"]);
        t.resize(8, 2);
        t.feed(b"\x1b[?1049l$");
        assert_eq!(shown(&t), ["shell$"]);
    }
    #[test]
    fn places_stay_the_same() {
        // A row is known by how many came before it since the beginning.
        let find = |t: &Term, s: &str| t.find(s).first().map(|f| t.gone - t.past as u64 + f.0 as u64);
        let mut t = of(20, 4, "one\r\ntwo\r\nkeep me\r\n");
        let at = find(&t, "keep").unwrap();
        for i in 0..500 {
            t.feed(format!("line {i}\r\n").as_bytes());
            assert_eq!(find(&t, "keep"), Some(at));
        }
        // Forgotten rows do not move the others.
        let last = find(&t, "line 499");
        t.forget();
        assert_eq!((t.past, find(&t, "keep")), (0, None));
        assert_eq!(find(&t, "line 499"), last);
        t.keep(1000);
        for _ in 0..100 {
            t.feed("many rows at once\r\n".repeat(500).as_bytes());
        }
        assert!((1000..4000).contains(&t.past), "{}", t.past);
        // The other page is another place.
        let was = t.gone;
        t.feed(b"\x1b[?1049h");
        assert!(t.gone > was + 3 && t.gone >= t.past as u64);
    }
    #[test]
    fn another_width_brings_lines_together() {
        let mut t = of(10, 4, "0123456789abcde\r\nshort\r\n$ ");
        t.resize(20, 4);
        assert_eq!(shown(&t), ["0123456789abcde", "short", "$"]);
        assert_eq!(t.cursor(), (2, 2));
        t.resize(5, 4);
        assert_eq!(shown(&t), ["01234", "56789", "abcde", "short", "$"]);
        t.feed(b"x");
        assert_eq!(shown(&t).last().unwrap(), "$ x");
        // Nothing is lost and nothing falls over, whatever the size.
        let mut t = of(30, 5, &"line with 漢字 and more words than fit\r\n".repeat(40));
        for (w, h) in [(7, 3), (2, 1), (90, 40), (11, 9), (30, 5)] {
            t.resize(w, h);
        }
        let all: String = (0..t.rows()).map(|y| t.row(y).text(0, 99) + if t.row(y).goes_on { "" } else { "\n" }).collect();
        assert_eq!(all.matches("more words").count(), 40, "{all}");
    }
    #[test]
    fn what_it_asks_and_what_it_is_told() {
        let mut t = Term::new(10, 3);
        let mut all = [(0, 0, 0); 256];
        all[1] = (1, 2, 3);
        t.colours((220, 220, 224), (28, 28, 30), &all);
        t.feed(b"ab\x1b[6n\x1b]11;?\x07\x1b]4;1;?\x07\x1b[>q\x1b[?996n\x1b]0;My title\x07\x1b]9;9;C:\\code\x1b\\");
        let s = String::from_utf8(std::mem::take(&mut t.answer)).unwrap();
        for k in ["\x1b[1;3R", "]11;rgb:1c1c/1c1c/1e1e", "]4;1;rgb:0101/0202/0303", ">|Rancor", "\x1b[?997;1n"] {
            assert!(s.contains(k), "{k:?} in {s:?}");
        }
        assert_eq!((t.title.as_str(), t.folder.as_str()), ("My title", "C:\\code"));
        t.feed(b"\x1b]7;file://PC/C:/a/b\x07\x07\x1b]52;c;aGVsbG8=\x07");
        assert_eq!((t.folder.as_str(), t.bell, t.copied.as_deref()), ("C:\\a\\b", true, Some("hello")));
        assert_eq!((t.mode.shape, t.mode.blink), (Shape::Bar, true));
        t.feed(b"\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?2026h\x1b[4 q");
        assert_eq!((t.mode.mouse, t.mode.shape, t.mode.blink), (Mouse::Drags, Shape::Line, false));
        assert!(t.mode.fine_mouse && t.mode.paste && t.held);
        t.feed(b"\x1b[?25l\x1b[0 q\x1b[?2026l");
        assert_eq!((t.mode.shape, t.mode.cursor, t.held), (Shape::Bar, false, false));
    }
    #[test]
    fn keys() {
        let mut t = Term::new(10, 3);
        let k = |key: u16, mods: u8| Press { key, mods, ..Press::default() };
        let c = |key: u16, mods: u8, text: &str, plain| Press { key, mods, text: text.into(), plain: Some(plain), ..Press::default() };
        // As terminals always did it.
        assert_eq!(t.key(&k(0x26, 0)), b"\x1b[A");
        assert_eq!(t.key(&k(0x25, 4)), b"\x1b[1;5D");
        assert_eq!(t.key(&k(0x74, 0)), b"\x1b[15~");
        assert_eq!(t.key(&c(0x43, 4, "c", 'c')), b"\x03");
        t.feed(b"\x1b[?1h");
        assert_eq!(t.key(&k(0x26, 0)), b"\x1bOA");
        // As Windows' console wants it: down and up again.
        t.feed(b"\x1b[?9001h");
        let enter = Press { scan: 28, ..k(0x0D, 1) };
        assert_eq!(String::from_utf8(t.key(&enter)).unwrap(), "\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_");
        // Exact ones come before that.
        t.feed(b"\x1b[>1u");
        assert_eq!((t.kitty, t.key(&enter)), (1, b"\x1b[13;2u".to_vec()));
        assert_eq!(t.key(&c(0x43, 4, "c", 'c')), b"\x1b[99;5u");
        assert_eq!(t.key(&k(0x1B, 0)), b"\x1b[27u");
        assert_eq!(t.key(&Press { move_: Move::Up, ..k(0x1B, 0) }), b"");
        t.feed(b"\x1b[=3u");
        assert_eq!(t.key(&Press { move_: Move::Up, ..k(0x1B, 0) }), b"\x1b[27;1:3u");
        t.feed(b"\x1b[<u");
        assert_eq!(t.kitty, 0);
    }
    #[test]
    fn addresses_and_finding() {
        let t = of(24, 4, "see https://rancor.app/a/long/one, ok\r\n\x1b]8;;https://x.org\x07here\x1b]8;;\x07 not");
        assert_eq!(t.link_at(0, 10).as_deref(), Some("https://rancor.app/a/long/one"));
        assert_eq!(t.link_at(1, 2).as_deref(), Some("https://rancor.app/a/long/one"));
        assert_eq!((t.link_at(0, 1), t.link_at(2, 1), t.link_at(2, 6)), (None, Some("https://x.org".into()), None));
        assert_eq!(t.find("NOT"), [(2, 5, 8)]);
        assert_eq!(t.word_at(2, 1), (0, 4));
    }
    #[test]
    fn rubbish_does_no_harm() {
        let mut t = Term::new(12, 5);
        let mut n = 12345u32;
        let mut v = vec![];
        for _ in 0..200_000 {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            v.push(match n >> 28 {
                0..=2 => 0x1b,
                3..=5 => b'[',
                6 => b';',
                7..=8 => b'0' + (n >> 20) as u8 % 10,
                9..=11 => b'@' + (n >> 20) as u8 % 62,
                12 => b'?',
                _ => (n >> 16) as u8,
            });
            if n.is_multiple_of(5000) {
                t.feed(&v);
                v.clear();
                t.resize((n >> 8) as usize % 40, (n >> 12) as usize % 20);
                shown(&t);
            }
        }
        t.feed(&v);
        assert!(t.cursor().0 < t.w && t.cursor().1 < t.h && t.gone >= t.past as u64);
    }
}
