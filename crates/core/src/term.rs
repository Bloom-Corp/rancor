//! The words for what a terminal shows. The engine that reads what programs write is in `rancor-vt`.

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
    /// 1: it leads to an address.
    pub link: u16,
}
impl Default for Cell {
    fn default() -> Self {
        Cell { c: ' ', fg: Ink::Usual, bg: Ink::Usual, style: 0, half: 0, link: 0 }
    }
}
impl Cell {
    pub fn plain(&self) -> bool {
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
    pub paste: bool,
    pub focus: bool,
    pub mouse: Mouse,
    pub fine_mouse: bool,
    /// Whole key strokes instead of letters, as Windows' console wants them.
    pub keys: bool,
    pub cursor: bool,
    pub blink: bool,
    pub shape: Shape,
}
impl Default for Modes {
    fn default() -> Self {
        Modes { paste: false, focus: false, mouse: Mouse::Off, fine_mouse: false, keys: false, cursor: true, blink: true, shape: Shape::Bar }
    }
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
    #[test]
    fn how_wide() {
        assert_eq!((wide('a'), wide('ż'), wide('漢'), wide('😀'), wide('\u{301}'), wide('│')), (1, 1, 2, 2, 0, 1));
    }
    #[test]
    fn mouse_and_pasting() {
        let mut m = Modes { paste: true, fine_mouse: true, ..Modes::default() };
        assert_eq!(mouse(0, 3, 4, true, false, 0, &m), b"\x1b[<0;4;5M");
        assert_eq!(paste("a\r\nb\x1b[201~", &m), b"\x1b[200~a\rb[201~\x1b[201~");
        (m.paste, m.fine_mouse) = (false, false);
        assert_eq!(mouse(0, 3, 4, true, false, 0, &m), b"\x1b[M $%");
        assert_eq!(paste("a\nb", &m), b"a\rb");
    }
}
