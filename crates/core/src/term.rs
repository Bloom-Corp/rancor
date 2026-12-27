//! What a terminal shows: programs write bytes with orders in between, and this keeps the page of
//! letters that comes of it. It knows nothing about windows or processes.
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    #[default]
    Usual,
    Of(u8),
    Rgb(u8, u8, u8),
}
pub const BOLD: u8 = 1;
pub const DIM: u8 = 2;
pub const ITALIC: u8 = 4;
pub const UNDER: u8 = 8;
pub const TURNED: u8 = 16;
pub const HIDDEN: u8 = 32;
pub const STRUCK: u8 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub c: char,
    pub fg: Ink,
    pub bg: Ink,
    pub style: u8,
    /// 1: one of two halves follows. 2: the second half of the one before.
    pub half: u8,
    /// The address it leads to, by its number; 0: none.
    pub link: u16,
}
impl Default for Cell {
    fn default() -> Self {
        Cell { c: ' ', fg: Ink::Usual, bg: Ink::Usual, style: 0, half: 0, link: 0 }
    }
}
impl Cell {
    fn plain(&self) -> bool {
        *self == Cell::default()
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// What is missing at the end is empty.
    pub cells: Vec<Cell>,
    /// The next row goes on with the same line.
    pub goes_on: bool,
    /// Accents and joined pictures: which cell, and what is added to it.
    pub more: Vec<(u16, char)>,
    /// A command was typed here.
    pub mark: bool,
}
impl Row {
    pub fn get(&self, x: usize) -> Cell {
        self.cells.get(x).copied().unwrap_or_default()
    }
    fn put(&mut self, x: usize, c: Cell) {
        if self.cells.len() <= x {
            if c.plain() {
                return;
            }
            self.cells.resize(x + 1, Cell::default());
        }
        self.cells[x] = c;
    }
    fn trim(&mut self) {
        while self.cells.last().is_some_and(|c| c.plain()) {
            self.cells.pop();
        }
    }
    pub fn text(&self, from: usize, to: usize) -> String {
        let mut s = String::new();
        for x in from..to.min(self.cells.len()) {
            let c = self.cells[x];
            if c.half != 2 {
                s.push(c.c);
                s.extend(self.more.iter().filter(|m| m.0 as usize == x).map(|m| m.1));
            }
        }
        s
    }
}

/// How many cells a letter takes: 0, 1 or 2.
pub fn wide(c: char) -> usize {
    let u = c as u32;
    if u < 0x300 {
        return 1;
    }
    const NONE: &[(u32, u32)] = &[
        (0x300, 0x36F),
        (0x483, 0x489),
        (0x591, 0x5BD),
        (0x610, 0x61A),
        (0x64B, 0x65F),
        (0xE31, 0xE31),
        (0xE34, 0xE3A),
        (0xE47, 0xE4E),
        (0x1AB0, 0x1AFF),
        (0x1DC0, 0x1DFF),
        (0x200B, 0x200F),
        (0x2060, 0x2064),
        (0x20D0, 0x20FF),
        (0x3099, 0x309A),
        (0xFE00, 0xFE0F),
        (0xFE20, 0xFE2F),
        (0xFEFF, 0xFEFF),
        (0xE0100, 0xE01EF),
    ];
    const TWO: &[(u32, u32)] = &[
        (0x1100, 0x115F),
        (0x231A, 0x231B),
        (0x2329, 0x232A),
        (0x23E9, 0x23EC),
        (0x23F0, 0x23F0),
        (0x23F3, 0x23F3),
        (0x25FD, 0x25FE),
        (0x2614, 0x2615),
        (0x2648, 0x2653),
        (0x267F, 0x267F),
        (0x2693, 0x2693),
        (0x26A1, 0x26A1),
        (0x26AA, 0x26AB),
        (0x26BD, 0x26BE),
        (0x26C4, 0x26C5),
        (0x26CE, 0x26CE),
        (0x26D4, 0x26D4),
        (0x26EA, 0x26EA),
        (0x26F2, 0x26F3),
        (0x26F5, 0x26F5),
        (0x26FA, 0x26FA),
        (0x26FD, 0x26FD),
        (0x2705, 0x2705),
        (0x270A, 0x270B),
        (0x2728, 0x2728),
        (0x274C, 0x274C),
        (0x274E, 0x274E),
        (0x2753, 0x2755),
        (0x2757, 0x2757),
        (0x2795, 0x2797),
        (0x27B0, 0x27B0),
        (0x27BF, 0x27BF),
        (0x2B1B, 0x2B1C),
        (0x2B50, 0x2B50),
        (0x2B55, 0x2B55),
        (0x2E80, 0x303E),
        (0x3041, 0x33FF),
        (0x3400, 0x4DBF),
        (0x4E00, 0xA4CF),
        (0xA960, 0xA97F),
        (0xAC00, 0xD7A3),
        (0xF900, 0xFAFF),
        (0xFE30, 0xFE6F),
        (0xFF00, 0xFF60),
        (0xFFE0, 0xFFE6),
        (0x1F004, 0x1F004),
        (0x1F0CF, 0x1F0CF),
        (0x1F18E, 0x1F18E),
        (0x1F191, 0x1F19A),
        (0x1F200, 0x1F320),
        (0x1F32D, 0x1F335),
        (0x1F337, 0x1F37C),
        (0x1F37E, 0x1F393),
        (0x1F3A0, 0x1F3CA),
        (0x1F3CF, 0x1F3D3),
        (0x1F3E0, 0x1F3F0),
        (0x1F3F4, 0x1F3F4),
        (0x1F3F8, 0x1F43E),
        (0x1F440, 0x1F440),
        (0x1F442, 0x1F4FC),
        (0x1F4FF, 0x1F53D),
        (0x1F54B, 0x1F54E),
        (0x1F550, 0x1F567),
        (0x1F57A, 0x1F57A),
        (0x1F595, 0x1F596),
        (0x1F5A4, 0x1F5A4),
        (0x1F5FB, 0x1F64F),
        (0x1F680, 0x1F6C5),
        (0x1F6CC, 0x1F6CC),
        (0x1F6D0, 0x1F6D7),
        (0x1F6DC, 0x1F6DF),
        (0x1F6EB, 0x1F6EC),
        (0x1F6F4, 0x1F6FC),
        (0x1F7E0, 0x1F7EB),
        (0x1F7F0, 0x1F7F0),
        (0x1F90C, 0x1F93A),
        (0x1F93C, 0x1F945),
        (0x1F947, 0x1F9FF),
        (0x1FA70, 0x1FAFF),
        (0x20000, 0x3FFFD),
    ];
    let has = |v: &[(u32, u32)]| {
        v.binary_search_by(|r| {
            if r.1 < u {
                std::cmp::Ordering::Less
            } else if r.0 > u {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
    };
    if has(NONE) {
        0
    } else if has(TWO) {
        2
    } else {
        1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mouse {
    #[default]
    Off,
    Clicks,
    /// Also when it is moved with a button held.
    Drags,
    Moves,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Block,
    Line,
    Bar,
}
/// How the program wants to be spoken to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modes {
    pub arrows: bool,
    pub paste: bool,
    pub focus: bool,
    pub mouse: Mouse,
    pub fine_mouse: bool,
    /// Whole key strokes instead of letters, as Windows' console wants them.
    pub keys: bool,
    pub cursor: bool,
    pub blink: bool,
    pub shape: Shape,
    wrap: bool,
    origin: bool,
    insert: bool,
    newline: bool,
}
impl Default for Modes {
    fn default() -> Self {
        Modes {
            arrows: false,
            paste: false,
            focus: false,
            mouse: Mouse::Off,
            fine_mouse: false,
            keys: false,
            cursor: true,
            blink: true,
            shape: Shape::Bar,
            wrap: true,
            origin: false,
            insert: false,
            newline: false,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pen {
    x: usize,
    y: usize,
    cell: Cell,
    /// The last column is written; the next letter goes to the next row.
    full: bool,
    lines: [bool; 2],
    set: usize,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Text,
    Esc,
    /// After `ESC (` and its like.
    Set(u8),
    Hash,
    Csi,
    /// A text that ends with BEL or `ESC \`; whether it is one we read.
    Word(bool),
    WordEsc(bool),
}
pub struct Term {
    pub w: usize,
    pub h: usize,
    screen: Vec<Row>,
    /// What has gone out at the top, the oldest first.
    pub past: VecDeque<Row>,
    pub keep: usize,
    /// The page below, while a program has the whole window.
    main: Option<(Vec<Row>, Pen)>,
    pen: Pen,
    saved: Pen,
    top: usize,
    low: usize,
    tabs: Vec<bool>,
    pub mode: Modes,
    pub title: String,
    pub folder: String,
    pub bell: bool,
    /// What it wants to say back.
    pub answer: Vec<u8>,
    pub links: Vec<String>,
    /// Goes up with every change.
    pub turn: u64,
    /// Rows that have gone out at the top since the beginning, also those that are forgotten.
    pub gone: u64,
    /// Nothing is to be shown before the program is ready with its page.
    pub held: bool,
    colours: [(u8, u8, u8); 2],
    at: At,
    nums: Vec<u8>,
    word: Vec<u8>,
    last: char,
    joined: bool,
    utf: (u32, u8),
}
const MOST_WORD: usize = 1 << 16;

impl Term {
    pub fn new(w: usize, h: usize) -> Term {
        let (w, h) = (w.max(2), h.max(1));
        Term {
            w,
            h,
            screen: vec![Row::default(); h],
            past: VecDeque::new(),
            keep: 10_000,
            main: None,
            pen: Pen::default(),
            saved: Pen::default(),
            top: 0,
            low: h - 1,
            tabs: (0..w).map(|x| x % 8 == 0 && x > 0).collect(),
            mode: Modes::default(),
            title: String::new(),
            folder: String::new(),
            bell: false,
            answer: vec![],
            links: vec![String::new()],
            turn: 0,
            gone: 0,
            held: false,
            colours: [(220, 220, 224), (28, 28, 30)],
            at: At::Text,
            nums: vec![],
            word: vec![],
            last: ' ',
            joined: false,
            utf: (0, 0),
        }
    }
    /// The colours it is shown in; some programs ask for them.
    pub fn colours(&mut self, text: (u8, u8, u8), back: (u8, u8, u8)) {
        self.colours = [text, back];
    }
    /// Forget what has gone out at the top.
    pub fn forget(&mut self) {
        self.past.clear();
        self.turn += 1;
    }
    /// A program has the whole window.
    pub fn whole(&self) -> bool {
        self.main.is_some()
    }
    /// All rows there are, those that have gone out first.
    pub fn rows(&self) -> usize {
        self.past.len() + self.h
    }
    pub fn row(&self, i: usize) -> &Row {
        if i < self.past.len() {
            &self.past[i]
        } else {
            &self.screen[(i - self.past.len()).min(self.h - 1)]
        }
    }
    /// Where the next letter goes, on the screen.
    pub fn cursor(&self) -> (usize, usize) {
        (self.pen.x.min(self.w - 1), self.pen.y)
    }
    fn blank(&self) -> Cell {
        // What is wiped keeps the colour behind it.
        Cell { bg: self.pen.cell.bg, ..Cell::default() }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.turn += 1;
        for &b in bytes {
            self.byte(b);
        }
    }
    fn byte(&mut self, b: u8) {
        if let At::Word(ours) = self.at {
            return match b {
                7 => self.word_ends(ours),
                0x1B => self.at = At::WordEsc(ours),
                0x18 | 0x1A => self.at = At::Text,
                _ if ours && self.word.len() < MOST_WORD => self.word.push(b),
                _ => {}
            };
        }
        if let At::WordEsc(ours) = self.at {
            self.word_ends(ours);
            if b == b'\\' {
                return;
            }
            self.at = At::Esc;
        }
        match b {
            0x1B => {
                (self.at, self.utf) = (At::Esc, (0, 0));
                return;
            }
            0x18 | 0x1A => return self.at = At::Text,
            0..=0x1F if self.at != At::Hash => return self.control(b),
            _ => {}
        }
        match self.at {
            At::Text => self.utf8(b),
            At::Esc => self.escape(b),
            At::Set(n) => {
                if n < 2 {
                    self.pen.lines[n as usize] = b == b'0';
                }
                self.at = At::Text;
            }
            At::Hash => {
                if b == b'8' {
                    let c = Cell { c: 'E', ..Cell::default() };
                    self.screen.iter_mut().for_each(|r| *r = Row { cells: vec![c; self.w], ..Row::default() });
                }
                self.at = At::Text;
            }
            At::Csi => match b {
                0x40..=0x7E => {
                    self.at = At::Text;
                    let nums = std::mem::take(&mut self.nums);
                    self.order(&nums, b);
                }
                _ if self.nums.len() < 512 => self.nums.push(b),
                _ => {}
            },
            _ => {}
        }
    }
    fn utf8(&mut self, b: u8) {
        let (so_far, left) = self.utf;
        if left > 0 {
            if b & 0xC0 == 0x80 {
                let v = so_far << 6 | (b & 0x3F) as u32;
                self.utf = (v, left - 1);
                if left == 1 {
                    self.letter(char::from_u32(v).unwrap_or('\u{FFFD}'));
                }
                return;
            }
            self.utf = (0, 0);
            self.letter('\u{FFFD}');
        }
        match b {
            0x20..=0x7E => self.letter(b as char),
            0xC2..=0xDF => self.utf = ((b & 0x1F) as u32, 1),
            0xE0..=0xEF => self.utf = ((b & 0x0F) as u32, 2),
            0xF0..=0xF4 => self.utf = ((b & 0x07) as u32, 3),
            0x7F => {}
            _ => self.letter('\u{FFFD}'),
        }
    }
    fn control(&mut self, b: u8) {
        match b {
            7 => self.bell = true,
            8 => {
                self.pen.x = self.pen.x.min(self.w - 1).saturating_sub(1);
                self.pen.full = false;
            }
            9 => self.tab(1),
            10..=12 => {
                self.down();
                if self.mode.newline {
                    self.pen.x = 0;
                }
            }
            13 => (self.pen.x, self.pen.full) = (0, false),
            14 => self.pen.set = 1,
            15 => self.pen.set = 0,
            _ => {}
        }
    }
    fn tab(&mut self, n: usize) {
        for _ in 0..n {
            self.pen.x = (self.pen.x + 1..self.w).find(|x| self.tabs[*x]).unwrap_or(self.w - 1);
        }
        self.pen.full = false;
    }
    /// One row down; at the end of what moves everything goes up.
    fn down(&mut self) {
        self.pen.full = false;
        if self.pen.y == self.low {
            self.up(1);
        } else if self.pen.y + 1 < self.h {
            self.pen.y += 1;
        }
    }
    fn up(&mut self, n: usize) {
        let new = Row { cells: if self.blank().plain() { vec![] } else { vec![self.blank(); self.w] }, ..Row::default() };
        for _ in 0..n.min(self.low - self.top + 1) {
            let mut r = self.screen.remove(self.top);
            self.screen.insert(self.low, new.clone());
            if self.top == 0 && self.main.is_none() {
                r.trim();
                self.push_past(r);
            }
        }
    }
    fn push_past(&mut self, r: Row) {
        self.past.push_back(r);
        self.gone += 1;
        if self.past.len() > self.keep {
            self.past.pop_front();
        }
    }
    fn back(&mut self, n: usize) {
        for _ in 0..n.min(self.low - self.top + 1) {
            self.screen.remove(self.low);
            self.screen.insert(self.top, Row::default());
        }
    }
    fn letter(&mut self, c: char) {
        let c = if self.pen.lines[self.pen.set] { drawn(c) } else { c };
        let n = wide(c);
        let toned = (0x1F3FB..=0x1F3FF).contains(&(c as u32));
        if n == 0 || toned || self.joined {
            // It belongs to the letter before.
            let x = if self.pen.full { self.pen.x } else { self.pen.x.saturating_sub(1) };
            let r = &mut self.screen[self.pen.y];
            let x = if r.get(x).half == 2 { x.saturating_sub(1) } else { x };
            if n == 0 || self.joined || r.get(x).half == 1 {
                self.joined = c == '\u{200D}';
                if r.more.iter().filter(|m| m.0 as usize == x).count() < 12 && c != '\u{FEFF}' {
                    r.more.push((x as u16, c));
                }
                return;
            }
        }
        self.last = c;
        if self.pen.full && self.mode.wrap || n == 2 && self.pen.x + 2 > self.w {
            if self.mode.wrap {
                self.screen[self.pen.y].goes_on = true;
                self.down();
                self.pen.x = 0;
            } else {
                self.pen.x = self.w - n;
            }
        }
        self.pen.full = false;
        let (x, y) = (self.pen.x, self.pen.y);
        if self.mode.insert {
            self.shift_right(n);
        }
        self.wipe_halves(y, x, x + n);
        let cell = Cell { c, half: (n == 2) as u8, ..self.pen.cell };
        let r = &mut self.screen[y];
        if !r.more.is_empty() {
            r.more.retain(|m| !(x..x + n).contains(&(m.0 as usize)));
        }
        r.put(x, cell);
        if n == 2 {
            r.put(x + 1, Cell { c: ' ', half: 2, ..self.pen.cell });
        }
        if x + n >= self.w {
            (self.pen.x, self.pen.full) = (self.w - 1, true);
        } else {
            self.pen.x += n;
        }
    }
    /// A letter of two cells of which one is written over is gone.
    fn wipe_halves(&mut self, y: usize, from: usize, to: usize) {
        let r = &mut self.screen[y];
        if from > 0 && r.get(from).half == 2 {
            r.put(from - 1, Cell::default());
        }
        if to < self.w && to > 0 && r.get(to).half == 2 {
            r.put(to, Cell::default());
        }
    }
    fn shift_right(&mut self, n: usize) {
        let (x, w, b) = (self.pen.x, self.w, self.blank());
        let r = &mut self.screen[self.pen.y];
        if r.cells.len() > x {
            r.cells.splice(x..x, std::iter::repeat_n(b, n));
            r.cells.truncate(w);
        } else if !b.plain() {
            (x..(x + n).min(w)).for_each(|x| r.put(x, b));
        }
        r.more.retain_mut(|m| {
            if m.0 as usize >= x {
                m.0 += n as u16;
            }
            (m.0 as usize) < w
        });
    }
    fn wipe(&mut self, y: usize, from: usize, to: usize) {
        let (b, w) = (self.blank(), self.w);
        self.wipe_halves(y, from, to.min(w));
        let r = &mut self.screen[y];
        if to >= w {
            r.cells.truncate(from);
            r.goes_on = false;
            if !b.plain() {
                r.cells.resize(from, Cell::default());
                r.cells.resize(w, b);
            }
        } else {
            (from..to).for_each(|x| r.put(x, b));
        }
        r.more.retain(|m| !(from..to).contains(&(m.0 as usize)));
    }
    fn escape(&mut self, b: u8) {
        self.at = At::Text;
        match b {
            b'[' => {
                self.nums.clear();
                self.at = At::Csi;
            }
            b']' => {
                self.word.clear();
                self.at = At::Word(true);
            }
            b'P' | b'X' | b'^' | b'_' => self.at = At::Word(false),
            b'(' => self.at = At::Set(0),
            b')' => self.at = At::Set(1),
            b'*' | b'+' | b'%' | b' ' => self.at = At::Set(9),
            b'#' => self.at = At::Hash,
            b'7' => self.saved = self.pen,
            b'8' => self.pen = self.saved,
            b'D' => self.down(),
            b'E' => {
                self.down();
                self.pen.x = 0;
            }
            b'M' => {
                self.pen.full = false;
                if self.pen.y == self.top {
                    self.back(1);
                } else {
                    self.pen.y = self.pen.y.saturating_sub(1);
                }
            }
            b'H' => self.tabs[self.pen.x.min(self.w - 1)] = true,
            b'c' => {
                let (keep, past, gone, colours) = (self.keep, std::mem::take(&mut self.past), self.gone, self.colours);
                *self = Term { keep, past, gone, colours, turn: self.turn, ..Term::new(self.w, self.h) };
            }
            _ => {}
        }
    }
    fn order(&mut self, raw: &[u8], end: u8) {
        let sign = raw.first().copied().filter(|b| b"?>=<".contains(b)).unwrap_or(0);
        let mid = raw.last().copied().filter(|b| (0x20..0x30).contains(b)).unwrap_or(0);
        let body: &[u8] = &raw[(sign != 0) as usize..raw.len() - (mid != 0 && raw.len() > (sign != 0) as usize) as usize];
        let nums: Vec<Vec<Option<u32>>> = body.split(|b| *b == b';').map(|p| p.split(|b| *b == b':').map(|n| std::str::from_utf8(n).ok().and_then(|s| s.parse().ok())).collect()).collect();
        let raw_num = |i: usize| nums.get(i).and_then(|p| p[0]);
        // A missing number means one, and nought does too.
        let n = |i: usize| raw_num(i).unwrap_or(1).max(1) as usize;
        let z = |i: usize| raw_num(i).unwrap_or(0) as usize;
        let (w, h) = (self.w, self.h);
        match (sign, mid, end) {
            (0, 0, b'A') => {
                let least = if self.pen.y >= self.top { self.top } else { 0 };
                self.go(self.pen.x, self.pen.y.saturating_sub(n(0)).max(least));
            }
            (0, 0, b'B' | b'e') => {
                let most = if self.pen.y <= self.low { self.low } else { h - 1 };
                self.go(self.pen.x, (self.pen.y + n(0)).min(most));
            }
            (0, 0, b'C' | b'a') => self.go((self.pen.x + n(0)).min(w - 1), self.pen.y),
            (0, 0, b'D') => self.go(self.pen.x.saturating_sub(n(0)), self.pen.y),
            (0, 0, b'E') => self.go(0, (self.pen.y + n(0)).min(h - 1)),
            (0, 0, b'F') => self.go(0, self.pen.y.saturating_sub(n(0))),
            (0, 0, b'G' | b'`') => self.go((n(0) - 1).min(w - 1), self.pen.y),
            (0, 0, b'd') => self.go(self.pen.x, self.home(n(0) - 1)),
            (0, 0, b'H' | b'f') => self.go((n(1) - 1).min(w - 1), self.home(n(0) - 1)),
            (0, 0, b'I') => self.tab(n(0)),
            (0, 0, b'Z') => {
                for _ in 0..n(0) {
                    self.pen.x = (0..self.pen.x).rev().find(|x| self.tabs[*x]).unwrap_or(0);
                }
            }
            (0, 0, b'J') => match z(0) {
                0 => {
                    self.wipe(self.pen.y, self.pen.x, w);
                    (self.pen.y + 1..h).for_each(|y| self.wipe(y, 0, w));
                }
                1 => {
                    (0..self.pen.y).for_each(|y| self.wipe(y, 0, w));
                    self.wipe(self.pen.y, 0, self.pen.x + 1);
                }
                2 => {
                    // What was there can still be scrolled back to.
                    if self.main.is_none() && self.pen.cell.bg == Ink::Usual {
                        let used = self.screen.iter().rposition(|r| r.cells.iter().any(|c| !c.plain())).map_or(0, |i| i + 1);
                        for y in 0..used {
                            let mut r = std::mem::take(&mut self.screen[y]);
                            r.trim();
                            self.push_past(r);
                        }
                    }
                    (0..h).for_each(|y| self.wipe(y, 0, w));
                }
                3 => self.past.clear(),
                _ => {}
            },
            (0, 0, b'K') => match z(0) {
                0 => self.wipe(self.pen.y, self.pen.x, w),
                1 => self.wipe(self.pen.y, 0, self.pen.x + 1),
                2 => self.wipe(self.pen.y, 0, w),
                _ => {}
            },
            (0, 0, b'X') => self.wipe(self.pen.y, self.pen.x, (self.pen.x + n(0)).min(w)),
            (0, 0, b'@') => self.shift_right(n(0).min(w)),
            (0, 0, b'P') => {
                let (x, k, b) = (self.pen.x, n(0), self.blank());
                self.wipe_halves(self.pen.y, x, (x + k).min(w));
                let r = &mut self.screen[self.pen.y];
                let end = (x + k).min(r.cells.len());
                if x < end {
                    r.cells.drain(x..end);
                }
                if !b.plain() {
                    r.cells.resize(w - k.min(w - x), Cell::default());
                    r.cells.resize(w, b);
                }
                r.more.retain_mut(|m| {
                    let at = m.0 as usize;
                    if at >= x + k {
                        m.0 -= k as u16;
                    }
                    at < x || at >= x + k
                });
            }
            (0, 0, b'L' | b'M') if (self.top..=self.low).contains(&self.pen.y) => {
                let top = std::mem::replace(&mut self.top, self.pen.y);
                if end == b'L' {
                    self.back(n(0));
                } else {
                    // It is taken out, not scrolled away.
                    for _ in 0..n(0).min(self.low - self.top + 1) {
                        self.screen.remove(self.top);
                        self.screen.insert(self.low, Row::default());
                    }
                }
                self.top = top;
                (self.pen.x, self.pen.full) = (0, false);
            }
            (0, 0, b'S') => self.up(n(0)),
            (0, 0, b'T') if nums.len() < 2 => self.back(n(0)),
            (0, 0, b'b') => (0..n(0).min(w * h)).for_each(|_| self.letter(self.last)),
            (0, 0, b'g') => match z(0) {
                0 => self.tabs[self.pen.x.min(w - 1)] = false,
                3 => self.tabs.fill(false),
                _ => {}
            },
            (0, 0, b'r') => {
                let (a, b) = (n(0) - 1, raw_num(1).filter(|v| *v > 0).map_or(h, |v| (v as usize).min(h)) - 1);
                if a < b {
                    (self.top, self.low) = (a, b);
                    self.go(0, self.home(0));
                }
            }
            (0, 0, b's') => self.saved = self.pen,
            (0, 0, b'u') => self.pen = self.saved,
            (0, 0, b'm') => self.style(&nums),
            (0, 0, b'n') => match z(0) {
                5 => self.answer.extend(b"\x1b[0n"),
                6 => {
                    let y = if self.mode.origin { self.pen.y - self.top.min(self.pen.y) } else { self.pen.y };
                    self.answer.extend(format!("\x1b[{};{}R", y + 1, self.pen.x + 1).bytes());
                }
                _ => {}
            },
            (0, 0, b'c') => self.answer.extend(b"\x1b[?62;22;52c"),
            (b'>', 0, b'c') => self.answer.extend(b"\x1b[>0;10;1c"),
            (0, 0, b't') if z(0) == 18 => self.answer.extend(format!("\x1b[8;{h};{w}t").bytes()),
            (0, b' ', b'q') => {
                let k = z(0);
                self.mode.shape = [Shape::Bar, Shape::Block, Shape::Block, Shape::Line, Shape::Line, Shape::Bar, Shape::Bar].get(k).copied().unwrap_or_default();
                self.mode.blink = k == 0 || k % 2 == 1;
            }
            (0, b'!', b'p') => {
                self.mode = Modes { keys: self.mode.keys, ..Modes::default() };
                (self.top, self.low) = (0, h - 1);
                self.pen.cell = Cell::default();
            }
            (0, 0, b'h' | b'l') => match z(0) {
                4 => self.mode.insert = end == b'h',
                20 => self.mode.newline = end == b'h',
                _ => {}
            },
            (b'?', 0, b'h' | b'l') => nums.iter().filter_map(|p| p[0]).for_each(|m| self.private(m, end == b'h')),
            (b'?', b'$', b'p') => {
                let m = z(0) as u32;
                let is = match m {
                    1 => Some(self.mode.arrows),
                    7 => Some(self.mode.wrap),
                    25 => Some(self.mode.cursor),
                    1004 => Some(self.mode.focus),
                    1006 => Some(self.mode.fine_mouse),
                    1049 => Some(self.main.is_some()),
                    2004 => Some(self.mode.paste),
                    2026 => Some(self.held),
                    _ => None,
                };
                self.answer.extend(format!("\x1b[?{m};{}$y", is.map_or(0, |on| if on { 1 } else { 2 })).bytes());
            }
            _ => {}
        }
    }
    fn home(&self, y: usize) -> usize {
        if self.mode.origin {
            (self.top + y).min(self.low)
        } else {
            y.min(self.h - 1)
        }
    }
    fn go(&mut self, x: usize, y: usize) {
        (self.pen.x, self.pen.y, self.pen.full) = (x, y, false);
    }
    fn private(&mut self, m: u32, on: bool) {
        let k = &mut self.mode;
        let mouse = |v| if on { v } else { Mouse::Off };
        match m {
            1 => k.arrows = on,
            6 => {
                k.origin = on;
                self.go(0, self.home(0));
            }
            7 => k.wrap = on,
            12 => k.blink = on,
            25 => k.cursor = on,
            9 | 1000 => k.mouse = mouse(Mouse::Clicks),
            1002 => k.mouse = mouse(Mouse::Drags),
            1003 => k.mouse = mouse(Mouse::Moves),
            1004 => k.focus = on,
            1006 => k.fine_mouse = on,
            2004 => k.paste = on,
            2026 => self.held = on,
            9001 => k.keys = on,
            1048 => {
                if on {
                    self.saved = self.pen;
                } else {
                    self.pen = self.saved;
                }
            }
            47 | 1047 | 1049 => match (on, self.main.take()) {
                (true, None) => {
                    self.main = Some((std::mem::replace(&mut self.screen, vec![Row::default(); self.h]), self.pen));
                }
                (false, Some((s, p))) => {
                    self.screen = s;
                    self.screen.resize(self.h, Row::default());
                    (self.pen, self.top, self.low) = (p, 0, self.h - 1);
                    self.pen.y = self.pen.y.min(self.h - 1);
                }
                (_, m) => self.main = m,
            },
            _ => {}
        }
    }
    fn style(&mut self, nums: &[Vec<Option<u32>>]) {
        let c = &mut self.pen.cell;
        let mut i = 0;
        while i < nums.len() {
            let p = &nums[i];
            i += 1;
            let k = p[0].unwrap_or(0);
            match k {
                0 => *c = Cell { link: c.link, ..Cell::default() },
                1 => c.style |= BOLD,
                2 => c.style |= DIM,
                3 => c.style |= ITALIC,
                4 if p.get(1) == Some(&Some(0)) => c.style &= !UNDER,
                4 | 21 => c.style |= UNDER,
                7 => c.style |= TURNED,
                8 => c.style |= HIDDEN,
                9 => c.style |= STRUCK,
                22 => c.style &= !(BOLD | DIM),
                23 => c.style &= !ITALIC,
                24 => c.style &= !UNDER,
                27 => c.style &= !TURNED,
                28 => c.style &= !HIDDEN,
                29 => c.style &= !STRUCK,
                30..=37 => c.fg = Ink::Of(k as u8 - 30),
                39 => c.fg = Ink::Usual,
                40..=47 => c.bg = Ink::Of(k as u8 - 40),
                49 => c.bg = Ink::Usual,
                90..=97 => c.fg = Ink::Of(k as u8 - 82),
                100..=107 => c.bg = Ink::Of(k as u8 - 92),
                38 | 48 | 58 => {
                    // `38:2::r:g:b`, or `38;2;r;g;b` as most write it.
                    let ink = if p.len() > 1 {
                        let v: Vec<u8> = p[1..].iter().map(|n| n.unwrap_or(0) as u8).collect();
                        match v[..] {
                            [5, n, ..] => Some(Ink::Of(n)),
                            [2, _, r, g, b, ..] | [2, r, g, b] => Some(Ink::Rgb(r, g, b)),
                            _ => None,
                        }
                    } else {
                        let v = |k: usize| nums.get(i + k).and_then(|p| p[0]).unwrap_or(0) as u8;
                        match v(0) {
                            5 => {
                                let n = v(1);
                                i += 2;
                                Some(Ink::Of(n))
                            }
                            2 => {
                                let q = Ink::Rgb(v(1), v(2), v(3));
                                i += 4;
                                Some(q)
                            }
                            _ => None,
                        }
                    };
                    match (k, ink) {
                        (38, Some(q)) => c.fg = q,
                        (48, Some(q)) => c.bg = q,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    fn word_ends(&mut self, ours: bool) {
        self.at = At::Text;
        if !ours {
            return;
        }
        let w = String::from_utf8_lossy(&std::mem::take(&mut self.word)).into_owned();
        let (k, rest) = w.split_once(';').unwrap_or((&w, ""));
        let colour = |(r, g, b): (u8, u8, u8)| format!("rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}");
        match k {
            "0" | "2" => self.title = rest.chars().filter(|c| !c.is_control()).take(200).collect(),
            "7" => {
                if let Some(p) = rest.strip_prefix("file://") {
                    self.folder = p[p.find('/').unwrap_or(0)..].trim_start_matches('/').replace('/', "\\");
                }
            }
            "9" => {
                if let Some(p) = rest.strip_prefix("9;") {
                    self.folder = p.trim_matches('"').into();
                }
            }
            "8" => {
                let url = rest.split_once(';').map_or("", |r| r.1);
                self.pen.cell.link = if url.is_empty() {
                    0
                } else {
                    let i = self.links.iter().rposition(|l| l == url).unwrap_or_else(|| {
                        if self.links.len() < u16::MAX as usize {
                            self.links.push(url.into());
                        }
                        self.links.len() - 1
                    });
                    i as u16
                };
            }
            "10" if rest == "?" => self.answer.extend(format!("\x1b]10;{}\x1b\\", colour(self.colours[0])).bytes()),
            "11" if rest == "?" => self.answer.extend(format!("\x1b]11;{}\x1b\\", colour(self.colours[1])).bytes()),
            "133" if rest.starts_with('A') => self.screen[self.pen.y].mark = true,
            _ => {}
        }
    }

    /// Another size. Lines that were broken come together again, as Windows' console does it on its side.
    pub fn resize(&mut self, w: usize, h: usize) {
        let (w, h) = (w.max(2), h.max(1));
        if (w, h) == (self.w, self.h) {
            return;
        }
        self.turn += 1;
        let whole = self.main.is_some();
        // The page below follows as well.
        let mut held = self.main.take();
        if let Some((s, p)) = &mut held {
            std::mem::swap(&mut self.screen, s);
            std::mem::swap(&mut self.pen, p);
        }
        if w != self.w {
            self.rewrap(w);
        }
        self.fit_rows(h);
        if let Some((mut s, mut p)) = held {
            // The program that has the window draws it again itself.
            s.iter_mut().for_each(|r| {
                r.cells.truncate(w);
                r.more.retain(|m| (m.0 as usize) < w);
            });
            s.resize(h, Row::default());
            (p.x, p.y) = (p.x.min(w - 1), p.y.min(h - 1));
            self.main = Some((std::mem::replace(&mut self.screen, s), std::mem::replace(&mut self.pen, p)));
        }
        debug_assert_eq!(whole, self.main.is_some());
        (self.w, self.h, self.top, self.low) = (w, h, 0, h - 1);
        self.tabs = (0..w).map(|x| x % 8 == 0 && x > 0).collect();
        self.saved.x = self.saved.x.min(w - 1);
        self.saved.y = self.saved.y.min(h - 1);
    }
    fn fit_rows(&mut self, h: usize) {
        while self.screen.len() > h {
            let last = self.screen.last().is_some_and(|r| r.cells.iter().all(|c| c.plain()));
            if last && self.pen.y + 1 < self.screen.len() {
                self.screen.pop();
            } else {
                let mut r = self.screen.remove(0);
                r.trim();
                self.push_past(r);
                self.pen.y = self.pen.y.saturating_sub(1);
            }
        }
        self.screen.resize(h, Row::default());
        self.pen.y = self.pen.y.min(h - 1);
    }
    fn rewrap(&mut self, w: usize) {
        let mut rows: Vec<Row> = std::mem::take(&mut self.past).into();
        let first = rows.len();
        let cursor = (first + self.pen.y, self.pen.x + self.pen.full as usize);
        let used = self.screen.iter().rposition(|r| r.cells.iter().any(|c| !c.plain())).map_or(0, |i| i + 1).max(self.pen.y + 1);
        rows.extend(self.screen.drain(..).take(used));
        let (mut out, mut at, mut top): (Vec<Row>, (usize, usize), usize) = (vec![], (0, 0), 0);
        let mut i = 0;
        while i < rows.len() {
            // One line, however many rows it had.
            let start = out.len();
            let mut line = Row { mark: rows[i].mark, ..Row::default() };
            let mut here = None;
            loop {
                let r = &mut rows[i];
                if i == cursor.0 {
                    here = Some(line.cells.len() + cursor.1);
                }
                if i == first {
                    top = start + line.cells.len() / w;
                }
                let base = line.cells.len();
                if r.goes_on {
                    r.cells.resize(self.w, Cell::default());
                    // The gap before a wide letter that did not fit is none of the text.
                    if r.cells.last().is_some_and(|c| c.plain()) && rows.get(i + 1).is_some_and(|n| n.get(0).half == 1) {
                        rows[i].cells.pop();
                    }
                }
                let r = &mut rows[i];
                line.more.extend(r.more.iter().map(|m| ((base + m.0 as usize) as u16, m.1)));
                line.cells.append(&mut r.cells);
                let more = r.goes_on;
                i += 1;
                if !more || i >= rows.len() {
                    break;
                }
            }
            line.trim();
            let (mut from, n) = (0, line.cells.len());
            loop {
                let mut to = (from + w).min(n);
                if to < n && line.cells[to].half == 2 {
                    to -= 1;
                }
                let goes_on = to < n;
                if let Some(h) = here.filter(|h| *h >= from && (*h < to || !goes_on)) {
                    at = (out.len() + (h - from) / w, (h - from) % w);
                }
                out.push(Row {
                    cells: line.cells[from..to].to_vec(),
                    goes_on,
                    more: line.more.iter().filter(|m| (from..to.max(from + 1)).contains(&(m.0 as usize))).map(|m| (m.0 - from as u16, m.1)).collect(),
                    mark: line.mark && from == 0,
                });
                from = to;
                if !goes_on {
                    break;
                }
            }
            if here.is_some() {
                while out.len() <= at.0 {
                    out.push(Row::default());
                }
            }
        }
        let split = top.max(out.len().saturating_sub(self.h)).min(out.len());
        self.screen = out.split_off(split);
        self.screen.resize(self.h, Row::default());
        self.past = out.into();
        while self.past.len() > self.keep {
            self.past.pop_front();
        }
        (self.pen.x, self.pen.y, self.pen.full) = (at.1, at.0.saturating_sub(split).min(self.h - 1), false);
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
        let c = self.row(y).get(x);
        if c.link > 0 {
            return self.links.get(c.link as usize).cloned();
        }
        // It may run over the end of the row.
        let mut a = y;
        while a > 0 && self.row(a - 1).goes_on && y - a < 8 {
            a -= 1;
        }
        let (mut s, mut at) = (String::new(), 0);
        for i in a..self.rows() {
            if i == y {
                at = s.len() + self.row(i).text(0, x).len();
            }
            s.push_str(&self.row(i).text(0, usize::MAX));
            if !self.row(i).goes_on || i > y + 8 {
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
}
/// The lines and corners some programs draw with letters.
fn drawn(c: char) -> char {
    const V: &str = "◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·";
    match c {
        '`'..='~' => V.chars().nth(c as usize - '`' as usize).unwrap_or(c),
        '_' => ' ',
        _ => c,
    }
}

/// A key as the program is told about it. `mods`: 1 for shift, 2 for alt, 4 for ctrl.
pub fn key(name: Key, mods: u8, m: &Modes) -> Vec<u8> {
    let k = mods + 1;
    let arrow = |c: char| {
        if mods > 0 {
            format!("\x1b[1;{k}{c}")
        } else if m.arrows {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        }
    };
    let num = |n: u8| if mods > 0 { format!("\x1b[{n};{k}~") } else { format!("\x1b[{n}~") };
    match name {
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Insert => num(2),
        Key::Delete => num(3),
        Key::PageUp => num(5),
        Key::PageDown => num(6),
        Key::F(n @ 1..=4) => {
            let c = (b'P' + n - 1) as char;
            if mods > 0 {
                format!("\x1b[1;{k}{c}")
            } else {
                format!("\x1bO{c}")
            }
        }
        Key::F(n) => num([15, 17, 18, 19, 20, 21, 23, 24].get(n as usize - 5).copied().unwrap_or(24)),
    }
    .into_bytes()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    F(u8),
}
/// The mouse as the program is told about it. `b`: 0 to 2, 64 and 65 for the wheel, 35 for no button; from 0.
pub fn mouse(b: u8, x: usize, y: usize, down: bool, moved: bool, mods: u8, m: &Modes) -> Vec<u8> {
    let code = b as u32 + if moved && b < 64 { 32 } else { 0 } + mods as u32 * 4;
    if m.fine_mouse {
        return format!("\x1b[<{code};{};{}{}", x + 1, y + 1, if down { 'M' } else { 'm' }).into_bytes();
    }
    let code = if down { code } else { 3 };
    let p = |n: usize| (n + 33).min(255) as u8;
    vec![0x1b, b'[', b'M', (code + 32) as u8, p(x), p(y)]
}
/// What is pasted, with the marks around it that some programs want, and no orders in it.
pub fn paste(s: &str, m: &Modes) -> Vec<u8> {
    let clean: String = s.replace("\r\n", "\r").replace('\n', "\r").chars().filter(|c| !c.is_control() || matches!(c, '\r' | '\t')).collect();
    if m.paste {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// How fast it reads; run by hand, with a file of its own.
    #[test]
    #[ignore]
    fn speed() {
        let b = std::fs::read(std::env::var("RANCOR_FILE").unwrap()).unwrap();
        let mut t = Term::new(100, 30);
        let since = std::time::Instant::now();
        b.chunks(4096).for_each(|c| t.feed(c));
        println!("{} MB in {:?}, {} rows", b.len() / 1_000_000, since.elapsed(), t.rows());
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
        assert_eq!((t.cursor(), t.past.len()), ((1, 2), 1));
        assert_eq!(t.text((1, 0), (2, 6)), "world of letters");
        // The last column alone does not start a new row.
        assert_eq!(of(5, 2, "12345").cursor(), (4, 0));
        assert_eq!(shown(&of(5, 2, "12345\r\n6")), ["12345", "6"]);
    }
    #[test]
    fn moving_and_wiping() {
        assert_eq!(shown(&of(10, 4, "aaaa\x1b[2;3Hbb\x1b[1;2H\x1b[K")), ["a", "  bb"]);
        assert_eq!(shown(&of(10, 4, "abcdef\x1b[3D\x1b[2P")), ["abcf"]);
        assert_eq!(shown(&of(10, 4, "abcdef\x1b[4D\x1b[2@")), ["ab  cdef"]);
        assert_eq!(shown(&of(10, 4, "1\r\n2\r\n3\x1b[2;1H\x1b[L")), ["1", "", "2", "3"]);
        assert_eq!(shown(&of(10, 4, "1\r\n2\r\n3\x1b[2;1H\x1b[M")), ["1", "3"]);
        assert_eq!(shown(&of(10, 4, "1\r\n2\r\n3\r\n4\x1b[2;3r\x1b[3;1H\r\nx\x1b[r")), ["1", "3", "x", "4"]);
        assert_eq!(shown(&of(10, 4, "ab\x1b[3b")), ["abbbb"]);
        // Cleared pages can be scrolled back to.
        let t = of(10, 3, "old\x1b[2J\x1b[Hnew");
        assert_eq!((shown(&t), t.past.len()), (vec!["old".into(), "new".into()], 1));
    }
    #[test]
    fn colours() {
        let t = of(20, 2, "\x1b[1;31mr\x1b[38;2;1;2;3mg\x1b[38:2::4:5:6mb\x1b[48;5;200;4mu\x1b[0mn\x1b[97mw");
        let c = |x| t.row(0).get(x);
        assert_eq!((c(0).fg, c(0).style), (Ink::Of(1), BOLD));
        assert_eq!((c(1).fg, c(2).fg), (Ink::Rgb(1, 2, 3), Ink::Rgb(4, 5, 6)));
        assert_eq!((c(3).bg, c(3).style), (Ink::Of(200), BOLD | UNDER));
        assert_eq!((c(4), c(5).fg), (Cell { c: 'n', ..Cell::default() }, Ink::Of(15)));
        // Wiping takes the colour behind along.
        let t = of(4, 2, "\x1b[44m\x1b[K");
        assert_eq!(t.row(0).get(3).bg, Ink::Of(4));
    }
    #[test]
    fn wide_letters_and_pictures() {
        assert_eq!((wide('a'), wide('ż'), wide('漢'), wide('😀'), wide('\u{301}'), wide('│')), (1, 1, 2, 2, 0, 1));
        let t = of(5, 3, "ab漢字");
        assert_eq!((t.row(0).text(0, 9), t.row(1).text(0, 9)), ("ab漢".into(), "字".into()));
        assert_eq!(of(9, 1, "e\u{301}x👩\u{200d}💻!").row(0).text(0, 9), "e\u{301}x👩\u{200d}💻!");
        assert_eq!(of(9, 1, "👩\u{200d}💻!").cursor().0, 3);
        // Half of it written over: the rest is gone.
        assert_eq!(of(6, 1, "漢\x1b[2Gx").row(0).text(0, 9), " x");
        assert_eq!(of(6, 1, "\x1b(0qx\x1b(Bq").row(0).text(0, 9), "─│q");
        assert_eq!(Term::new(4, 1).row(0).text(0, 4), "");
    }
    #[test]
    fn a_program_with_the_whole_window() {
        let mut t = of(10, 3, "shell\x1b[?1049h\x1b[2J\x1b[Heditor");
        assert!(t.whole() && t.past.is_empty());
        assert_eq!(shown(&t), ["editor"]);
        t.resize(8, 2);
        t.feed(b"\x1b[?1049l$");
        assert_eq!(shown(&t), ["shell$"]);
    }
    #[test]
    fn another_width_brings_lines_together() {
        let mut t = of(10, 4, "0123456789abcde\r\nshort\r\n$ ");
        assert_eq!(shown(&t).len(), 4);
        t.resize(20, 4);
        assert_eq!(shown(&t), ["0123456789abcde", "short", "$"]);
        assert_eq!(t.cursor(), (2, 2));
        t.resize(5, 4);
        assert_eq!(shown(&t), ["01234", "56789", "abcde", "short", "$"]);
        assert_eq!((t.cursor(), t.past.len()), ((2, 3), 1));
        t.resize(20, 6);
        t.feed(b"x");
        assert_eq!(shown(&t), ["0123456789abcde", "short", "$ x"]);
        // Nothing is lost and nothing falls over, whatever the size.
        let mut t = of(30, 5, &"line with 漢字 and more words than fit\r\n".repeat(40));
        for (w, h) in [(7, 3), (2, 1), (90, 40), (11, 9), (30, 5)] {
            t.resize(w, h);
        }
        assert_eq!(shown(&t).iter().map(|s| s.matches("more").count()).sum::<usize>(), 40);
    }
    #[test]
    fn what_it_asks_and_what_it_is_told() {
        let mut t = of(10, 3, "ab\x1b[6n\x1b[c\x1b]11;?\x07\x1b]0;My title\x07\x1b]9;9;C:\\code\x1b\\");
        assert_eq!(String::from_utf8(std::mem::take(&mut t.answer)).unwrap(), "\x1b[1;3R\x1b[?62;22;52c\x1b]11;rgb:1c1c/1c1c/1e1e\x1b\\");
        assert_eq!((t.title.as_str(), t.folder.as_str()), ("My title", "C:\\code"));
        t.feed(b"\x1b[?1h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[5 q");
        assert_eq!((t.mode.mouse, t.mode.shape, t.mode.blink), (Mouse::Drags, Shape::Bar, true));
        assert_eq!(key(Key::Up, 0, &t.mode), b"\x1bOA");
        assert_eq!(key(Key::Left, 4, &t.mode), b"\x1b[1;5D");
        assert_eq!(key(Key::F(5), 0, &t.mode), b"\x1b[15~");
        assert_eq!(mouse(0, 3, 4, true, false, 0, &t.mode), b"\x1b[<0;4;5M");
        assert_eq!(paste("a\r\nb\x1b[201~", &t.mode), b"\x1b[200~a\rb[201~\x1b[201~");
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
            if n % 5000 == 0 {
                t.feed(&v);
                v.clear();
                t.resize((n >> 8) as usize % 40, (n >> 12) as usize % 20);
            }
        }
        t.feed(&v);
        assert!(t.cursor().0 < t.w && t.cursor().1 < t.h);
    }
}
