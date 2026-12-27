//! Text in columns, for terminals and editors: every letter gets a place of the same width. Whole
//! rows are handed to the graphics card at once, without a layout, which is many times faster.
use crate::painter::{Painter, Shared};
use rancor_shapes::color::Color;
use rancor_shapes::rect;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Graphics::DirectWrite::*;

/// The arms of a line sign: up, right, down, left; 1 thin, 2 thick, 3 double.
fn arms(c: char) -> Option<[u8; 4]> {
    const V: &[(&str, [u8; 4])] = &[
        ("─╌┄┈", [0, 1, 0, 1]),
        ("━╍┅┉", [0, 2, 0, 2]),
        ("│╎┆┊", [1, 0, 1, 0]),
        ("┃╏┇┋", [2, 0, 2, 0]),
        ("┌╭", [0, 1, 1, 0]),
        ("┐╮", [0, 0, 1, 1]),
        ("└╰", [1, 1, 0, 0]),
        ("┘╯", [1, 0, 0, 1]),
        ("├", [1, 1, 1, 0]),
        ("┤", [1, 0, 1, 1]),
        ("┬", [0, 1, 1, 1]),
        ("┴", [1, 1, 0, 1]),
        ("┼", [1, 1, 1, 1]),
        ("┏", [0, 2, 2, 0]),
        ("┓", [0, 0, 2, 2]),
        ("┗", [2, 2, 0, 0]),
        ("┛", [2, 0, 0, 2]),
        ("┣", [2, 2, 2, 0]),
        ("┫", [2, 0, 2, 2]),
        ("┳", [0, 2, 2, 2]),
        ("┻", [2, 2, 0, 2]),
        ("╋", [2, 2, 2, 2]),
        ("┠", [2, 1, 2, 0]),
        ("┨", [2, 0, 2, 1]),
        ("┝", [1, 2, 1, 0]),
        ("┥", [1, 0, 1, 2]),
        ("┯", [0, 2, 1, 2]),
        ("┷", [1, 2, 0, 2]),
        ("┿", [1, 2, 1, 2]),
        ("╂", [2, 1, 2, 1]),
        ("═", [0, 3, 0, 3]),
        ("║", [3, 0, 3, 0]),
        ("╔", [0, 3, 3, 0]),
        ("╗", [0, 0, 3, 3]),
        ("╚", [3, 3, 0, 0]),
        ("╝", [3, 0, 0, 3]),
        ("╠", [3, 3, 3, 0]),
        ("╣", [3, 0, 3, 3]),
        ("╦", [0, 3, 3, 3]),
        ("╩", [3, 3, 0, 3]),
        ("╬", [3, 3, 3, 3]),
        ("╴", [0, 0, 0, 1]),
        ("╵", [1, 0, 0, 0]),
        ("╶", [0, 1, 0, 0]),
        ("╷", [0, 0, 1, 0]),
        ("╸", [0, 0, 0, 2]),
        ("╹", [2, 0, 0, 0]),
        ("╺", [0, 2, 0, 0]),
        ("╻", [0, 0, 2, 0]),
    ];
    V.iter().find(|v| v.0.contains(c)).map(|v| v.1).filter(|_| !"╌┄┈╍┅┉╎┆┊╏┇┋".contains(c))
}

/// A face with letters that are all equally wide, in one size.
pub struct Cells {
    faces: [IDWriteFontFace; 4],
    known: RefCell<HashMap<(char, bool, bool), u16>>,
    size: f32,
    /// Of one place, in units of the interface, as whole pixels.
    pub w: f32,
    pub h: f32,
    base: f32,
}
impl Cells {
    /// `lead`: how much higher than usual a row is, 1 for not at all.
    pub fn new(sh: &Shared, family: &str, size: f32, weight: i32, lead: f32, scale: f32) -> Result<Cells> {
        unsafe {
            let all = sh.fonts()?;
            let family = [family, "Cascadia Mono", "Consolas", "Courier New"].into_iter().find_map(|f| {
                let (mut i, mut there) = (0, BOOL(0));
                all.FindFamilyName(&HSTRING::from(f), &mut i, &mut there).ok()?;
                there.as_bool().then(|| all.GetFontFamily(i).ok())?
            });
            let family = family.ok_or_else(Error::empty)?;
            let face = |bold: bool, slant: bool| -> Result<IDWriteFontFace> {
                let w = DWRITE_FONT_WEIGHT(if bold { (weight + 300).min(900) } else { weight });
                family.GetFirstMatchingFont(w, DWRITE_FONT_STRETCH_NORMAL, if slant { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL })?.CreateFontFace()
            };
            let faces = [face(false, false)?, face(true, false)?, face(false, true)?, face(true, true)?];
            let mut m = DWRITE_FONT_METRICS::default();
            faces[0].GetMetrics(&mut m);
            let em = size / m.designUnitsPerEm as f32;
            let mut id = 0;
            faces[0].GetGlyphIndices(&('0' as u32), 1, &mut id)?;
            let mut g = DWRITE_GLYPH_METRICS::default();
            faces[0].GetDesignGlyphMetrics(&id, 1, &mut g, false)?;
            let (up, down) = (m.ascent as f32 * em, m.descent as f32 * em);
            let h = ((up + down + m.lineGap as f32 * em) * lead * scale).round() / scale;
            Ok(Cells { faces, known: Default::default(), size, w: ((g.advanceWidth as f32 * em * scale).round() / scale).max(1.0), h, base: (((h - up - down) / 2.0 + up) * scale).round() / scale })
        }
    }
    fn glyph(&self, c: char, bold: bool, slant: bool) -> u16 {
        *self.known.borrow_mut().entry((c, bold, slant)).or_insert_with(|| unsafe {
            let mut id = 0;
            let _ = self.faces[bold as usize + slant as usize * 2].GetGlyphIndices(&(c as u32), 1, &mut id);
            id
        })
    }
    /// Does the face itself have this letter?
    pub fn has(&self, c: char) -> bool {
        self.glyph(c, false, false) != 0
    }
    /// Letters side by side from this place on; each takes one cell. Those the face does not have are left out.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, p: &Painter, s: &[char], x: f32, y: f32, color: Color, bold: bool, slant: bool) {
        let ids: Vec<u16> = s.iter().map(|c| if *c == ' ' { self.glyph(' ', false, false) } else { self.glyph(*c, bold, slant) }).collect();
        let wide = vec![self.w; ids.len()];
        // What is missing would be an empty box.
        let blank = self.glyph(' ', false, false);
        let ids: Vec<u16> = ids.into_iter().map(|i| if i == 0 { blank } else { i }).collect();
        p.glyphs(&self.faces[bold as usize + slant as usize * 2], self.size, &ids, &wide, (x, y + self.base), color);
    }
    /// Any text from a column on: with tabs, wide letters and those of other faces. `wide` says how many columns a
    /// letter takes there. Answers the column after it.
    #[allow(clippy::too_many_arguments)]
    pub fn write(&self, p: &Painter, s: &str, (x, y): (f32, f32), mut col: usize, wide: impl Fn(char, usize) -> usize, scale: f32, color: Color, bold: bool, slant: bool) -> usize {
        let at = |col: usize| x + col as f32 * self.w;
        let mut run: Vec<char> = vec![];
        let mut from = col;
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            let n = wide(c, col);
            if n == 1 && c >= ' ' && !(0x2500..0x25A0).contains(&(c as u32)) && self.has(c) && it.peek().is_none_or(|d| wide(*d, col + 1) > 0) {
                if run.is_empty() {
                    from = col;
                }
                run.push(c);
                col += 1;
                continue;
            }
            self.draw(p, &run, at(from), y, color, bold, slant);
            run.clear();
            if c == '\t' {
                col += n;
                continue;
            }
            if !self.shape(p, c, at(col), y, scale, color) {
                // With everything that is put on top of it.
                let mut g = String::from(c);
                while let Some(d) = it.next_if(|d| wide(*d, col) == 0 || g.ends_with('\u{200d}')) {
                    g.push(d);
                }
                if c >= ' ' {
                    self.guest(p, &g, at(col), y, n.max(1), color);
                }
            }
            col += n;
        }
        self.draw(p, &run, at(from), y, color, bold, slant);
        col
    }
    /// One letter of another face, in this many cells.
    pub fn guest(&self, p: &Painter, s: &str, x: f32, y: f32, cells: usize, color: Color) {
        let r = rect(x, y, self.w * cells as f32, self.h);
        let mut size = self.size;
        let w = p.measure(s, size, 400);
        if w > r.w + 1.0 {
            size *= (r.w + 1.0) / w;
        }
        p.text(s, rect(r.x - 6.0, r.y, r.w + 12.0, r.h), crate::TextStyle { size, weight: 400, align: crate::Align::Center, color, wrap: false });
    }
    /// Lines, corners and blocks fill their place to its edge, so that they meet in every face and size.
    /// False: it is none of these.
    pub fn shape(&self, p: &Painter, c: char, x: f32, y: f32, scale: f32, color: Color) -> bool {
        let (w, h) = (self.w, self.h);
        let snap = |v: f32| (v * scale).round() / scale;
        let thin = snap((self.size / 14.0).max(1.0 / scale));
        let part = |a: f32, b: f32, c: f32, d: f32| {
            let (l, t, r, u) = (snap(x + w * a), snap(y + h * b), snap(x + w * c), snap(y + h * d));
            p.fill(rect(l, t, r - l, u - t), 0.0, color);
        };
        let u = c as u32;
        match u {
            0x2580 => part(0.0, 0.0, 1.0, 0.5),
            0x2581..=0x2588 => part(0.0, 1.0 - (u - 0x2580) as f32 / 8.0, 1.0, 1.0),
            0x2589..=0x258F => part(0.0, 0.0, 1.0 - (u - 0x2588) as f32 / 8.0, 1.0),
            0x2590 => part(0.5, 0.0, 1.0, 1.0),
            0x2591..=0x2593 => p.fill(rect(x, y, w, h), 0.0, color.alpha(color.a * (u - 0x2590) as f32 * 0.25)),
            0x2594 => part(0.0, 0.0, 1.0, 0.125),
            0x2595 => part(0.875, 0.0, 1.0, 1.0),
            0x2596..=0x259F => {
                // Which quarters: 1 above left, 2 above right, 4 below left, 8 below right.
                let q = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(u - 0x2596) as usize];
                for (bit, a, b) in [(1, 0.0, 0.0), (2, 0.5, 0.0), (4, 0.0, 0.5), (8, 0.5, 0.5)] {
                    if q & bit != 0 {
                        part(a, b, a + 0.5, b + 0.5);
                    }
                }
            }
            0xE0B0 => p.shape(&[(x, y), (x + w, y + h / 2.0), (x, y + h)], 0.0, &[(0.0, color), (1.0, color)], (0.0, color)),
            0xE0B2 => p.shape(&[(x + w, y), (x, y + h / 2.0), (x + w, y + h)], 0.0, &[(0.0, color), (1.0, color)], (0.0, color)),
            0x2500..=0x257F => {
                let Some(arms) = arms(c) else { return false };
                let (cx, cy) = (snap(x + w / 2.0 - thin / 2.0), snap(y + h / 2.0 - thin / 2.0));
                if (0x256D..=0x2570).contains(&u) {
                    // Round corners.
                    let (mx, my) = (cx + thin / 2.0, cy + thin / 2.0);
                    let (dx, dy) = (if arms[1] > 0 { x + w } else { x }, if arms[2] > 0 { y + h } else { y });
                    let r = (w / 2.0).min(h / 2.0);
                    let turn = my + (dy - my).signum() * r;
                    let v: Vec<(f32, f32)> = (0..=10)
                        .map(|i| i as f32 / 10.0)
                        .map(|t| {
                            let q = 1.0 - t;
                            let (a, b) = ((dx, my), (mx, turn));
                            (q * q * a.0 + 2.0 * q * t * mx + t * t * b.0, q * q * a.1 + 2.0 * q * t * my + t * t * b.1)
                        })
                        .chain([(mx, dy)])
                        .collect();
                    p.pen(&v, thin, color);
                    return true;
                }
                let thick = |n: u8| if n == 2 { thin * 2.0 } else { thin };
                let most = arms.iter().map(|n| thick(*n)).fold(0.0, f32::max);
                let double = arms.contains(&3);
                for (i, n) in arms.into_iter().enumerate().filter(|a| a.1 > 0) {
                    let t = thick(n);
                    let to = if double { thin } else { (most - thin) / 2.0 };
                    let one = |by: f32, end: f32| {
                        let (cx, cy, o) = (cx + thin / 2.0, cy + thin / 2.0, t / 2.0);
                        let end = end + thin / 2.0;
                        let r = match i {
                            0 => rect(cx + by - o, y, t, cy + end - y),
                            1 => rect(cx - end, cy + by - o, x + w - cx + end, t),
                            2 => rect(cx + by - o, cy - end, t, y + h - cy + end),
                            _ => rect(x, cy + by - o, cx + end - x, t),
                        };
                        p.fill(rect(snap(r.x), snap(r.y), snap(r.right()) - snap(r.x), snap(r.bottom()) - snap(r.y)), 0.0, color);
                    };
                    if n == 3 {
                        // How far each of the two goes depends on what comes from the sides.
                        let (a, b) = if i % 2 == 0 { (arms[3], arms[1]) } else { (arms[0], arms[2]) };
                        for (by, near, far) in [(-thin, a, b), (thin, b, a)] {
                            // Beyond the middle: to the other line, to the nearer one, or just over it.
                            let end = if near == 3 {
                                -thin
                            } else if far == 3 && arms[(i + 2) % 4] == 0 {
                                thin
                            } else {
                                0.0
                            };
                            let r = match i {
                                0 => rect(cx + by, y, thin, cy + thin + end - y),
                                1 => rect(cx - end, cy + by, x + w - cx + end, thin),
                                2 => rect(cx + by, cy - end, thin, y + h - cy + end),
                                _ => rect(x, cy + by, cx + thin + end - x, thin),
                            };
                            p.fill(r, 0.0, color);
                        }
                    } else {
                        let end = if double && arms[(i + 1) % 4].max(arms[(i + 3) % 4]) == 3 && arms[(i + 2) % 4] == 0 { -thin } else { to };
                        one(0.0, end);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
