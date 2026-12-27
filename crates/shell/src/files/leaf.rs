//! The pages of a document: looked at, put in another order, turned, thrown out, added, filled in and signed. What comes
//! of it is a new document; the old one is only read.
use super::kit::{self, spot, style, Pane};
use super::look::Act;
use super::scroll::Scroll;
use super::win::Stage;
use super::{Env, Link};
use crate::ui::g;
use rancor_compose::painter::Shared;
use rancor_compose::{Align, Bitmap, Painter, TextStyle};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use rancor_platform::paper::{self, Book, Field, FieldKind, Mark, Sheet, Signature};
use rancor_platform::pdf::{Pdf, Said};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

type At = (f32, f32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Hand,
    Sign,
    Text,
    Tick,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// All pages side by side, or one below the other to be written on.
    Grid(bool),
    Turn(bool),
    Delete,
    Add,
    /// The chosen pages as a document of their own.
    Out,
    Undo,
    Redo,
    Tool(Tool),
    /// Draw a new signature.
    Pad,
    Clear,
    Use,
    Shut,
}
const INK: [f32; 3] = [0.06, 0.1, 0.24];
/// How large writing begins, in points.
const SIZE: f32 = 12.0;
/// A cell of the overview, with the number below.
const CELL: (f32, f32) = (168.0, 214.0);

#[derive(Clone, Debug, PartialEq)]
struct Page {
    id: u32,
    file: usize,
    page: usize,
    turn: u8,
    marks: Vec<Mark>,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    pages: Vec<Page>,
    values: BTreeMap<String, String>,
}
struct Doc {
    path: String,
    key: String,
    file: Pdf,
    sizes: Vec<At>,
    drawn: HashMap<usize, Rc<Bitmap>>,
    asked: HashMap<usize, u32>,
}
enum Grab {
    /// Pages are taken along, once the pointer has moved a little.
    Pages(At, bool),
    Shift(u32, usize, At),
    Size(u32, usize),
    Pad,
}
enum Typing {
    Field(usize, TextBox),
    Mark(u32, usize),
}

pub struct Leaf {
    docs: Vec<Doc>,
    now: State,
    past: Vec<State>,
    ahead: Vec<State>,
    /// As it was opened or saved.
    first: State,
    next: u32,
    fields: Vec<Field>,
    pub edit: bool,
    grid: bool,
    tool: Tool,
    chosen: Vec<u32>,
    mark: Option<(u32, usize)>,
    typing: Option<Typing>,
    grab: Option<Grab>,
    /// Where the pointer is, and before which page they would go.
    at: At,
    gap: Option<usize>,
    sign: Option<Signature>,
    pad: Option<Vec<Vec<At>>>,
    rects: Vec<Rect>,
    pub dirty: bool,
}

/// A place of a page as its file has it, seen on the page as it is turned here; both as parts of it.
fn seen((a, b): At, turn: u8) -> At {
    match turn % 4 {
        0 => (a, b),
        1 => (1.0 - b, a),
        2 => (1.0 - a, 1.0 - b),
        _ => (b, 1.0 - a),
    }
}
fn own((u, v): At, turn: u8) -> At {
    seen((u, v), (4 - turn % 4) % 4)
}
fn on(r: Rect, (u, v): At) -> At {
    (r.x + u * r.w, r.y + v * r.h)
}
fn part(r: Rect, x: f32, y: f32) -> At {
    ((x - r.x) / r.w, (y - r.y) / r.h)
}
/// A part of the page as it is seen in the window.
fn place(r: Rect, turn: u8, f: Rect) -> Rect {
    let (a, b) = (on(r, seen((f.x, f.y), turn)), on(r, seen((f.right(), f.bottom()), turn)));
    rancor_core::snap::span(a, b)
}
fn words(size: f32, color: Color) -> TextStyle {
    TextStyle { wrap: true, ..style(size, 400, color, Align::Left) }
}
/// Signs and boxes that are the same on every paper.
const TICK: &str = "\u{2713}";

impl Leaf {
    pub fn new(e: &Env, path: &str, key: &str, h: isize, turn: u64) -> Result<Leaf> {
        let mut l = Leaf {
            docs: vec![],
            now: State::default(),
            past: vec![],
            ahead: vec![],
            first: State::default(),
            next: 0,
            fields: vec![],
            edit: false,
            grid: true,
            tool: Tool::Hand,
            chosen: vec![],
            mark: None,
            typing: None,
            grab: None,
            at: (0.0, 0.0),
            gap: None,
            sign: None,
            pad: None,
            rects: vec![],
            dirty: true,
        };
        l.add(&e.link, path, key, h, turn);
        Ok(l)
    }
    /// One more file whose pages can be used. They come when it has been opened.
    fn add(&mut self, link: &Link, path: &str, key: &str, h: isize, turn: u64) {
        let (n, link) = (self.docs.len(), link.clone());
        let file = Pdf::open(path, key, move |s| {
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.is(h, turn)) else { return };
                l.page_said(&mut a.env, n, s);
            })
        });
        self.docs.push(Doc { path: path.into(), key: key.into(), file, sizes: vec![], drawn: HashMap::new(), asked: HashMap::new() });
    }
    /// What the thread of a document has to say. `false`: it cannot be opened.
    pub fn said(&mut self, n: usize, s: Said) -> bool {
        self.dirty = true;
        match s {
            Said::Closed | Said::Locked => return false,
            Said::Pages(v) => {
                let new: Vec<Page> = (0..v.len()).map(|page| Page { id: self.next + page as u32, file: n, page, turn: 0, marks: vec![] }).collect();
                self.next += v.len() as u32;
                self.docs[n].sizes = v;
                if n == 0 {
                    self.now.pages = new;
                    self.first = self.now.clone();
                } else {
                    self.note();
                    // Behind the last chosen one, or at the end.
                    let at = self.now.pages.iter().rposition(|p| self.chosen.contains(&p.id)).map_or(self.now.pages.len(), |i| i + 1);
                    self.chosen = new.iter().map(|p| p.id).collect();
                    self.now.pages.splice(at..at, new);
                }
            }
            Said::Page(i, p) => {
                let d = &mut self.docs[n];
                if d.asked.get(&i) == Some(&p.w) {
                    d.asked.remove(&i);
                }
                d.drawn.insert(i, Bitmap::new(p.w, p.h, p.bgra));
            }
        }
        true
    }
    pub fn know(&mut self, f: Vec<Field>) {
        self.fields = f;
        self.dirty = true;
    }
    pub fn begin(&mut self) {
        (self.edit, self.grid, self.dirty) = (true, true, true);
        self.sign = Signature::load();
    }
    /// Everything is as it was when it was opened.
    pub fn end(&mut self) {
        self.now = self.first.clone();
        (self.past, self.ahead, self.chosen) = (vec![], vec![], vec![]);
        (self.mark, self.typing, self.grab, self.pad, self.gap) = (None, None, None, None, None);
        (self.edit, self.dirty, self.tool) = (false, true, Tool::Hand);
        self.docs.truncate(1);
    }
    pub fn changed(&self) -> bool {
        self.now != self.first
    }
    pub fn grid(&self) -> bool {
        self.edit && self.grid
    }
    pub fn count(&self) -> usize {
        self.now.pages.len()
    }
    /// How much of the window the tools take at its lower edge.
    pub fn low(&self) -> f32 {
        if self.edit {
            70.0
        } else {
            0.0
        }
    }
    fn note(&mut self) {
        self.past.push(self.now.clone());
        self.ahead.clear();
        if self.past.len() > 200 {
            self.past.remove(0);
        }
    }
    fn size(&self, p: &Page) -> At {
        let (w, h) = self.docs[p.file].sizes.get(p.page).copied().unwrap_or((612.0, 792.0));
        if p.turn % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// A point of the paper in units of the window.
    fn unit(&self, p: &Page, r: Rect) -> f32 {
        r.w / self.size(p).0 * 96.0 / 72.0
    }
    fn index(&self, id: u32) -> Option<usize> {
        self.now.pages.iter().position(|p| p.id == id)
    }

    /// Lay the pages out; answers how high all of them are.
    pub fn lay_out(&mut self, w: f32) -> f32 {
        let sizes: Vec<At> = self.now.pages.iter().map(|p| self.size(p)).collect();
        self.rects = if self.grid() {
            let n = ((w - 32.0) / CELL.0).floor().max(1.0) as usize;
            let left = (w - n as f32 * CELL.0) / 2.0;
            let cell = |(i, s): (usize, &At)| {
                let c = rect(left + (i % n) as f32 * CELL.0, 14.0 + (i / n) as f32 * CELL.1, CELL.0, CELL.1);
                let k = ((c.w - 28.0) / s.0).min((c.h - 40.0) / s.1);
                rect(c.x, c.y, c.w, c.h - 24.0).center(s.0 * k, s.1 * k)
            };
            sizes.iter().enumerate().map(cell).collect()
        } else {
            super::look::page_rects(&sizes, w)
        };
        let last = self.rects.last().map_or(0.0, |r| r.bottom());
        last + if self.grid() { 44.0 } else { 18.0 }
    }
    /// Draw the pages that can be seen, and those next to them.
    pub fn ask(&mut self, s: &Scroll, k: f32) {
        let (y0, y1) = s.alive();
        let near = |r: &Rect| r.y < y1 + r.h * 0.6 && r.bottom() > y0 - r.h * 0.6;
        let want: Vec<(usize, usize, u32)> =
            self.now.pages.iter().zip(&self.rects).filter(|(_, r)| near(r)).map(|(p, r)| (p.file, p.page, (if p.turn % 2 == 1 { r.h } else { r.w } * k).round().max(1.0) as u32)).collect();
        for (n, d) in self.docs.iter_mut().enumerate() {
            let mine: Vec<(usize, u32)> = want.iter().filter(|w| w.0 == n).map(|w| (w.1, w.2)).collect();
            if d.asked.iter().any(|(i, px)| !mine.contains(&(*i, *px))) {
                // Nobody waits any more for what was there before.
                d.file.forget();
                d.asked.clear();
            }
            for (i, px) in mine.iter().rev() {
                if !d.asked.contains_key(i) && d.drawn.get(i).is_none_or(|b| b.w != *px) {
                    d.asked.insert(*i, *px);
                    d.file.page(*i, *px);
                }
            }
            if d.drawn.len() > 10 + mine.len() * 2 {
                d.drawn.retain(|i, _| mine.iter().any(|m| m.0 == *i));
            }
        }
    }

    // What the pointer and the keys do.

    pub fn act(&mut self, d: Do) {
        self.dirty = true;
        match d {
            Do::Grid(on) => {
                self.finish();
                (self.grid, self.mark) = (on, None);
            }
            Do::Turn(right) => {
                self.note();
                let all = self.chosen.is_empty();
                for p in self.now.pages.iter_mut().filter(|p| all || self.chosen.contains(&p.id)) {
                    p.turn = (p.turn + if right { 1 } else { 3 }) % 4;
                }
            }
            Do::Delete => {
                if self.chosen.is_empty() || self.chosen.len() >= self.now.pages.len() {
                    return;
                }
                self.note();
                let at = self.index(self.chosen[0]).unwrap_or(0);
                self.now.pages.retain(|p| !self.chosen.contains(&p.id));
                self.chosen = self.now.pages.get(at.min(self.now.pages.len() - 1)).map(|p| p.id).into_iter().collect();
            }
            Do::Undo | Do::Redo => {
                self.finish();
                self.mark = None;
                let (from, to) = if d == Do::Undo { (&mut self.past, &mut self.ahead) } else { (&mut self.ahead, &mut self.past) };
                if let Some(s) = from.pop() {
                    to.push(std::mem::replace(&mut self.now, s));
                }
                self.chosen.retain(|c| self.now.pages.iter().any(|p| p.id == *c));
            }
            Do::Tool(t) => {
                self.finish();
                (self.tool, self.mark) = (t, None);
                if t == Tool::Sign && self.sign.is_none() {
                    self.pad = Some(vec![]);
                }
            }
            Do::Pad | Do::Clear => {
                self.finish();
                self.pad = Some(vec![]);
            }
            Do::Shut => {
                self.pad = None;
                if self.sign.is_none() {
                    self.tool = Tool::Hand;
                }
            }
            Do::Use => {
                if let Some(s) = self.pad.as_ref().and_then(|v| Signature::of(v)) {
                    s.save();
                    (self.sign, self.pad, self.tool) = (Some(s), None, Tool::Sign);
                }
            }
            Do::Add | Do::Out => {}
        }
    }
    pub fn add_files(&mut self, link: &Link, files: &[String], h: isize, turn: u64) {
        files.iter().for_each(|f| self.add(link, f, "", h, turn));
    }
    pub fn pad(&self) -> bool {
        self.pad.is_some()
    }
    pub fn drags(&self) -> bool {
        self.grab.is_some()
    }
    pub fn writes(&self) -> bool {
        self.typing.is_some()
    }
    /// Whatever was being typed is typed now.
    fn finish(&mut self) {
        match self.typing.take() {
            Some(Typing::Field(i, t)) => {
                let f = &self.fields[i];
                let v = match &f.kind {
                    // One of what there is, by its beginning.
                    FieldKind::Choice(all) => {
                        let low = t.text.to_lowercase();
                        all.iter().find(|o| o.to_lowercase() == low).or_else(|| all.iter().find(|o| !low.is_empty() && o.to_lowercase().starts_with(&low))).cloned().unwrap_or_default()
                    }
                    _ => t.text,
                };
                if v != *self.now.values.get(&f.name).unwrap_or(&f.value) {
                    let name = f.name.clone();
                    self.note();
                    self.now.values.insert(name, v);
                }
            }
            Some(Typing::Mark(id, i)) => {
                if let Some(p) = self.index(id) {
                    if matches!(&self.now.pages[p].marks[i], Mark::Text { text, .. } if text.trim().is_empty()) {
                        self.now.pages[p].marks.remove(i);
                        (self.mark, _) = (None, self.past.pop());
                    }
                }
            }
            None => {}
        }
        self.dirty = true;
    }
    /// What a mark takes up on its page, in the content of the window.
    fn bounds(&self, sh: &Shared, p: &Page, r: Rect, m: &Mark) -> Rect {
        match m {
            Mark::Lines { lines, .. } => {
                let v: Vec<At> = lines.iter().flatten().map(|a| on(r, seen(*a, p.turn))).collect();
                let low = |f: fn(&At) -> f32| v.iter().map(f).fold(f32::MAX, f32::min);
                let high = |f: fn(&At) -> f32| v.iter().map(f).fold(f32::MIN, f32::max);
                rancor_core::snap::span((low(|a| a.0), low(|a| a.1)), (high(|a| a.0), high(|a| a.1))).inset(-4.0, -4.0)
            }
            Mark::Text { at, size, text, turn, .. } => {
                let a = on(r, seen(*at, p.turn));
                let t = if text.is_empty() { "x" } else { text };
                let (w, h) = sh.rich_size(t, size * self.unit(p, r), 400, Some(60_000.0), &[]);
                let b = match (p.turn + 4 - turn % 4) % 4 {
                    0 => (w, h),
                    1 => (-h, w),
                    2 => (-w, -h),
                    _ => (h, -w),
                };
                rancor_core::snap::span(a, (a.0 + b.0, a.1 + b.1)).inset(-3.0, -1.0)
            }
        }
    }
    fn hit_page(&self, x: f32, y: f32) -> Option<usize> {
        self.rects.iter().position(|r| r.contains(x, y))
    }
    fn hit_mark(&self, sh: &Shared, n: usize, x: f32, y: f32) -> Option<usize> {
        let (p, r) = (&self.now.pages[n], self.rects[n]);
        p.marks.iter().rposition(|m| self.bounds(sh, p, r, m).contains(x, y))
    }
    fn hit_field(&self, n: usize, x: f32, y: f32) -> Option<usize> {
        let (p, r) = (&self.now.pages[n], self.rects[n]);
        (p.file == 0).then(|| self.fields.iter().position(|f| f.page == p.page && place(r, p.turn, f.r).contains(x, y))).flatten()
    }
    /// The corner by which the chosen mark is made larger.
    fn corner(&self, sh: &Shared) -> Option<At> {
        let (id, i) = self.mark?;
        let n = self.index(id)?;
        let p = &self.now.pages[n];
        let b = self.bounds(sh, p, self.rects[n], p.marks.get(i)?);
        Some((b.right(), b.bottom()))
    }
    fn put(&mut self, n: usize, m: Mark) {
        self.note();
        let p = &mut self.now.pages[n];
        p.marks.push(m);
        self.mark = Some((p.id, p.marks.len() - 1));
    }
    /// `at`: in the content, or nowhere in it; `x`, `y`: in the window.
    pub fn press(&mut self, sh: &Shared, at: Option<At>, (wx, wy): At, twice: bool) {
        self.dirty = true;
        if let Some(v) = &mut self.pad {
            v.push(vec![(wx, wy)]);
            self.grab = Some(Grab::Pad);
            return;
        }
        self.finish();
        self.at = (wx, wy);
        let Some((x, y)) = at else { return };
        let n = self.hit_page(x, y);
        if self.grid() {
            let Some(n) = n else { return self.chosen.clear() };
            let id = self.now.pages[n].id;
            if twice {
                self.grid = false;
                return;
            }
            let (ctrl, shift) = (crate::win::held(VK_CONTROL), crate::win::held(VK_SHIFT));
            if ctrl {
                match self.chosen.iter().position(|c| *c == id) {
                    Some(i) => _ = self.chosen.remove(i),
                    None => self.chosen.push(id),
                }
            } else if let Some(from) = self.chosen.first().and_then(|c| self.index(*c)).filter(|_| shift) {
                let first = self.chosen[0];
                self.chosen = self.now.pages[from.min(n)..=from.max(n)].iter().map(|p| p.id).filter(|i| *i != first).collect();
                self.chosen.insert(0, first);
            } else if !self.chosen.contains(&id) {
                self.chosen = vec![id];
            }
            if self.chosen.contains(&id) {
                self.grab = Some(Grab::Pages((wx, wy), false));
            }
            return;
        }
        if let (Some(c), Some((id, i))) = (self.corner(sh), self.mark) {
            if (c.0 - x).hypot(c.1 - y) < 11.0 {
                self.note();
                self.grab = Some(Grab::Size(id, i));
                return;
            }
        }
        self.mark = None;
        let Some(n) = n else { return };
        let (r, id, turn) = (self.rects[n], self.now.pages[n].id, self.now.pages[n].turn);
        if let Some(i) = self.hit_mark(sh, n, x, y) {
            self.mark = Some((id, i));
            let text = matches!(self.now.pages[n].marks[i], Mark::Text { .. });
            self.note();
            if text && (twice || self.tool == Tool::Text) {
                self.typing = Some(Typing::Mark(id, i));
            } else {
                self.grab = Some(Grab::Shift(id, i, (x, y)));
            }
            return;
        }
        if let Some(i) = self.hit_field(n, x, y).filter(|_| self.tool != Tool::Sign) {
            return self.enter(i);
        }
        let to = |a: At| own(part(r, a.0, a.1), turn);
        let u = self.unit(&self.now.pages[n], r);
        match self.tool {
            Tool::Hand => {}
            Tool::Sign => {
                let Some(s) = self.sign.clone() else { return self.pad = Some(vec![]) };
                // As wide as people sign: some five centimetres.
                let w = (150.0 * u).min(r.w * 0.45);
                let a = (x - w / 2.0, y - s.high * w / 2.0);
                let lines = s.lines.iter().map(|l| l.iter().map(|p| to((a.0 + p.0 * w, a.1 + p.1 * w))).collect()).collect();
                self.put(n, Mark::Lines { lines, thick: 1.5, color: INK });
            }
            Tool::Text | Tool::Tick => {
                let tick = self.tool == Tool::Tick;
                let size = if tick { 16.0 } else { SIZE };
                let (w, h) = sh.rich_size(if tick { TICK } else { "x" }, size * u, 400, None, &[]);
                let a = to((if tick { x - w / 2.0 } else { x }, y - h / 2.0));
                self.put(n, Mark::Text { at: a, size, text: if tick { TICK.into() } else { String::new() }, color: INK, turn });
                if !tick {
                    self.typing = self.mark.map(|m| Typing::Mark(m.0, m.1));
                }
            }
        }
    }
    /// A box to be filled in: ticked at once, or typed into.
    fn enter(&mut self, i: usize) {
        let f = &self.fields[i];
        let (name, now) = (f.name.clone(), self.now.values.get(&f.name).unwrap_or(&f.value).clone());
        if let FieldKind::Tick(yes) = &f.kind {
            let v = if now == *yes { "Off".into() } else { yes.clone() };
            self.note();
            self.now.values.insert(name, v);
            return;
        }
        let mut t = TextBox::new(&now);
        t.select_all();
        self.typing = Some(Typing::Field(i, t));
    }
    /// The pointer moves with the button held down. Answers how far the pages should be scrolled meanwhile.
    pub fn moved(&mut self, sh: &Shared, (x, y): At, (wx, wy): At, view: Rect) -> f32 {
        self.dirty = true;
        self.at = (wx, wy);
        match &mut self.grab {
            Some(Grab::Pad) => {
                if let Some(l) = self.pad.as_mut().and_then(|v| v.last_mut()) {
                    if l.last().is_none_or(|p| (p.0 - wx).hypot(p.1 - wy) > 1.2) {
                        l.push((wx, wy));
                    }
                }
            }
            Some(Grab::Pages(from, going)) => {
                *going |= (from.0 - wx).hypot(from.1 - wy) > 6.0;
                if *going {
                    self.gap = Some(self.between(x, y));
                    let edge = 40.0;
                    if wy < view.y + edge {
                        return -14.0;
                    } else if wy > view.bottom() - edge {
                        return 14.0;
                    }
                }
            }
            Some(Grab::Shift(id, i, was)) => {
                let (id, i, d) = (*id, *i, (x - was.0, y - was.1));
                *was = (x, y);
                self.change(id, i, |r, turn, _, m| {
                    let go = |a: &mut At| {
                        let s = on(r, seen(*a, turn));
                        *a = own(part(r, s.0 + d.0, s.1 + d.1), turn);
                    };
                    match m {
                        Mark::Lines { lines, .. } => lines.iter_mut().flatten().for_each(go),
                        Mark::Text { at, .. } => go(at),
                    }
                });
            }
            Some(Grab::Size(id, i)) => {
                let (id, i) = (*id, *i);
                let Some(n) = self.index(id) else { return 0.0 };
                let b = self.bounds(sh, &self.now.pages[n], self.rects[n], &self.now.pages[n].marks[i]);
                let k = ((x - b.x) / b.w).max((y - b.y) / b.h).max(24.0 / b.w.max(b.h));
                self.change(id, i, |r, turn, _, m| match m {
                    Mark::Lines { lines, .. } => {
                        for a in lines.iter_mut().flatten() {
                            let s = on(r, seen(*a, turn));
                            *a = own(part(r, b.x + (s.0 - b.x) * k, b.y + (s.1 - b.y) * k), turn);
                        }
                    }
                    Mark::Text { size, .. } => *size = (*size * k).clamp(5.0, 200.0),
                });
            }
            None => {}
        }
        0.0
    }
    fn change(&mut self, id: u32, i: usize, f: impl FnOnce(Rect, u8, f32, &mut Mark)) {
        let Some(n) = self.index(id) else { return };
        let (r, u) = (self.rects[n], self.unit(&self.now.pages[n], self.rects[n]));
        let p = &mut self.now.pages[n];
        if let Some(m) = p.marks.get_mut(i) {
            f(r, p.turn, u, m);
        }
    }
    /// Before which page something let go there belongs.
    fn between(&self, x: f32, y: f32) -> usize {
        let row = |r: &Rect| (y - r.cy()).abs() < CELL.1 / 2.0;
        match self.rects.iter().enumerate().filter(|(_, r)| row(r)).find(|(_, r)| x < r.cx()) {
            Some((i, _)) => i,
            None => self.rects.iter().rposition(row).map_or(if y < 0.0 { 0 } else { self.rects.len() }, |i| i + 1),
        }
    }
    pub fn release(&mut self) {
        self.dirty = true;
        let gap = self.gap.take();
        match self.grab.take() {
            Some(Grab::Pages(_, true)) => {
                if let Some(gap) = gap {
                    self.go(gap);
                }
            }
            Some(Grab::Shift(..) | Grab::Size(..)) if self.past.last() == Some(&self.now) => _ = self.past.pop(),
            _ => {}
        }
    }
    /// The chosen pages go before that one.
    fn go(&mut self, gap: usize) {
        let mine = |p: &Page| self.chosen.contains(&p.id);
        let (taken, rest): (Vec<Page>, Vec<Page>) = self.now.pages.iter().cloned().partition(mine);
        let at = self.now.pages[..gap].iter().filter(|p| !mine(p)).count();
        let mut new = rest;
        new.splice(at..at, taken);
        if new != self.now.pages {
            self.note();
            self.now.pages = new;
        }
    }
    pub fn letter(&mut self, c: char) {
        if c < ' ' || c == '\u{7f}' {
            return;
        }
        self.dirty = true;
        match &mut self.typing {
            Some(Typing::Field(_, t)) => t.insert(c.encode_utf8(&mut [0; 4])),
            Some(Typing::Mark(id, i)) => {
                let (id, i) = (*id, *i);
                self.change(id, i, |_, _, _, m| {
                    if let Mark::Text { text, .. } = m {
                        text.push(c);
                    }
                });
            }
            None => {}
        }
    }
    /// Answers whether the key meant something here.
    pub fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool, win: isize) -> bool {
        self.dirty = true;
        if self.pad.is_some() {
            match k {
                VK_ESCAPE => self.act(Do::Shut),
                VK_RETURN => self.act(Do::Use),
                _ => {}
            }
            return true;
        }
        match &mut self.typing {
            Some(Typing::Field(i, t)) => {
                let i = *i;
                match k {
                    VK_ESCAPE | VK_RETURN => self.finish(),
                    VK_TAB => {
                        self.finish();
                        let n = self.fields.len();
                        let order = (1..=n).map(|d| if shift { (i + n * 2 - d) % n } else { (i + d) % n });
                        let next = order.into_iter().find(|j| !matches!(self.fields[*j].kind, FieldKind::Tick(_)));
                        if let Some(j) = next {
                            self.enter(j);
                        }
                    }
                    VK_UP | VK_DOWN => {
                        if let FieldKind::Choice(all) = &self.fields[i].kind {
                            let n = all.len().max(1);
                            let at = all.iter().position(|o| *o == t.text);
                            let to = match at {
                                Some(a) if k == VK_UP => (a + n - 1) % n,
                                Some(a) => (a + 1) % n,
                                None => 0,
                            };
                            t.set(all.get(to).map_or("", |s| s));
                            t.select_all();
                        }
                    }
                    _ => return kit::edit_key(t, k.0, win).is_some() || !ctrl,
                }
                return true;
            }
            Some(Typing::Mark(id, i)) => {
                let (id, i) = (*id, *i);
                let add = match k {
                    VK_ESCAPE => {
                        self.finish();
                        return true;
                    }
                    VK_RETURN if ctrl => {
                        self.finish();
                        return true;
                    }
                    VK_RETURN => Some("\n".to_string()),
                    VK_V if ctrl => match rancor_platform::clipboard::read(win) {
                        Some(rancor_platform::clipboard::Clip::Text(s)) => Some(s.replace("\r\n", "\n")),
                        _ => None,
                    },
                    VK_BACK => None,
                    _ => return !ctrl,
                };
                self.change(id, i, |_, _, _, m| {
                    if let Mark::Text { text, .. } = m {
                        match add {
                            Some(s) => text.push_str(&s),
                            None => _ = text.pop(),
                        }
                    }
                });
                return true;
            }
            None => {}
        }
        match k {
            VK_Z if ctrl => self.act(if shift { Do::Redo } else { Do::Undo }),
            VK_Y if ctrl => self.act(Do::Redo),
            VK_DELETE | VK_BACK if !self.grid => {
                let Some((id, i)) = self.mark.take() else { return true };
                self.note();
                if let Some(n) = self.index(id) {
                    self.now.pages[n].marks.remove(i);
                }
            }
            VK_DELETE | VK_BACK => self.act(Do::Delete),
            VK_A if ctrl && self.grid => self.chosen = self.now.pages.iter().map(|p| p.id).collect(),
            VK_R if self.grid && !ctrl => self.act(Do::Turn(!shift)),
            VK_LEFT | VK_RIGHT if self.grid => {
                let at = self.chosen.last().and_then(|c| self.index(*c));
                let last = self.now.pages.len().saturating_sub(1);
                if ctrl {
                    // The pages themselves go one further.
                    let v: Vec<usize> = self.chosen.iter().filter_map(|c| self.index(*c)).collect();
                    if let (Some(a), Some(b)) = (v.iter().min(), v.iter().max()) {
                        self.go(if k == VK_LEFT { a.saturating_sub(1) } else { (b + 2).min(last + 1) });
                    }
                } else {
                    let to = at.map_or(0, |a| if k == VK_LEFT { a.saturating_sub(1) } else { (a + 1).min(last) });
                    self.chosen = self.now.pages.get(to).map(|p| p.id).into_iter().collect();
                }
            }
            VK_ESCAPE if self.mark.is_some() || (self.grid && !self.chosen.is_empty()) => {
                self.mark = None;
                self.chosen.clear();
            }
            VK_ESCAPE if !self.grid && self.tool != Tool::Hand => self.tool = Tool::Hand,
            _ => return false,
        }
        true
    }
    /// What the pointer should look like there: a cross, or that of text.
    pub fn pointer(&self, sh: &Shared, at: Option<At>) -> (bool, bool) {
        let Some((x, y)) = at.filter(|_| self.edit && !self.grid && self.pad.is_none()) else { return (self.pad.is_some(), false) };
        let Some(n) = self.hit_page(x, y) else { return (false, false) };
        if self.hit_mark(sh, n, x, y).is_some() {
            return (false, self.tool == Tool::Text);
        }
        let box_ = self.hit_field(n, x, y).is_some_and(|i| !matches!(self.fields[i].kind, FieldKind::Tick(_)));
        (matches!(self.tool, Tool::Sign | Tool::Tick), self.tool == Tool::Text || box_)
    }
    pub fn says(&self) -> String {
        let s = match self.tool {
            _ if self.grid && self.chosen.is_empty() => tr("Drag pages into another order"),
            _ if self.grid => return format!("{} / {}", self.chosen.len(), self.now.pages.len()),
            Tool::Sign => tr("Click where you sign"),
            Tool::Text => tr("Click where you want to write"),
            Tool::Tick => tr("Click where the tick goes"),
            Tool::Hand if self.fields.is_empty() => tr("Choose what to put on the page"),
            Tool::Hand => tr("Click a box to fill it in"),
        };
        s.into()
    }

    // What becomes of it.

    /// `only`: the chosen pages and nothing else.
    pub fn book(&mut self, only: bool) -> Book {
        self.finish();
        let pages: Vec<&Page> = self.now.pages.iter().filter(|p| !only || self.chosen.contains(&p.id)).collect();
        let key = self.docs[0].key.clone();
        Book {
            files: self.docs.iter().map(|d| (d.path.clone(), d.key.clone())).collect(),
            sheets: pages.iter().map(|p| Sheet { file: p.file, page: p.page, turn: p.turn }).collect(),
            marks: pages.iter().enumerate().flat_map(|(i, p)| p.marks.iter().map(move |m| (i, m.clone()))).collect(),
            fields: self.now.values.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            // What was locked stays locked.
            lock: (!key.is_empty()).then_some(key),
            ..Default::default()
        }
    }

    // Painting.

    fn draw_page(&self, p: &Painter, page: &Page, r: Rect) {
        p.fill(r.offset(0.0, 1.5).inset(-0.5, -0.5), 2.0, Color::BLACK.alpha(0.22));
        p.fill(r, 1.0, Color::WHITE);
        if let Some(b) = self.docs[page.file].drawn.get(&page.page) {
            if page.turn == 0 {
                p.image(b, r, 1.0, 1.0);
            } else {
                let q = if page.turn % 2 == 1 { r.center(r.h, r.w) } else { r };
                p.turned(page.turn as f32 * std::f32::consts::FRAC_PI_2, (r.cx(), r.cy()), |p| p.image(b, q, 1.0, 1.0));
            }
        }
    }
    fn draw_marks(&self, p: &mut Painter, c: &Palette, page: &Page, r: Rect) {
        let u = self.unit(page, r);
        let col = |c: &[f32; 3]| Color { r: c[0], g: c[1], b: c[2], a: 1.0 };
        if page.file == 0 {
            for (i, f) in self.fields.iter().enumerate().filter(|(_, f)| f.page == page.page) {
                let b = place(r, page.turn, f.r);
                let new = self.now.values.get(&f.name);
                let typed = match &self.typing {
                    Some(Typing::Field(j, t)) if *j == i => Some(t),
                    _ => None,
                };
                if new.is_some() || typed.is_some() {
                    p.fill(b, 0.0, Color::WHITE);
                }
                if self.edit && !self.grid {
                    p.fill(b, 2.0, c.accent.alpha(if typed.is_some() { 0.05 } else { 0.13 }));
                    if typed.is_some() {
                        p.stroke(b.inset(-1.0, -1.0), 3.0, 1.5, c.accent);
                    }
                }
                let size = paper::letters(&f.kind, b.h / u) * u;
                let room = b.inset(3.0 * u, 0.0);
                if let Some(t) = typed {
                    // The paper is white, whatever the window is.
                    let day = Palette::new(false, c.accent, 0.5);
                    let caret = kit::edit(p, &day, t, room, size);
                    p.fill(caret, 0.75, c.accent);
                } else if let Some(v) = new {
                    match &f.kind {
                        FieldKind::Tick(yes) if v == yes => p.icon(g::CHECK, b, b.h * 0.8, rgb(0)),
                        FieldKind::Tick(_) => {}
                        FieldKind::Text(true) => p.text(v, rect(room.x, room.y + 3.0 * u, room.w, room.h), words(size, rgb(0))),
                        _ => p.text(v, room, style(size, 400, rgb(0), Align::Left)),
                    }
                }
            }
        }
        for (i, m) in page.marks.iter().enumerate() {
            match m {
                Mark::Lines { lines, thick, color } => {
                    for l in lines {
                        let v: Vec<At> = l.iter().map(|a| on(r, seen(*a, page.turn))).collect();
                        p.pen(&v, thick * u, col(color));
                    }
                }
                Mark::Text { at, size, text, color, turn } => {
                    let a = on(r, seen(*at, page.turn));
                    let q = (page.turn + 4 - turn % 4) % 4;
                    let z = size * u;
                    let show = |p: &Painter| p.rich(text, rect(a.0, a.1, 60_000.0, 60_000.0), words(z, col(color)), &[]);
                    if q == 0 {
                        show(p);
                    } else {
                        p.turned(q as f32 * std::f32::consts::FRAC_PI_2, a, show);
                    }
                    if matches!(self.typing, Some(Typing::Mark(id, j)) if id == page.id && j == i) {
                        let last = text.rsplit('\n').next().unwrap_or("");
                        let line = p.shared().rich_size("x", z, 400, None, &[]).1;
                        let x = if last.is_empty() { 0.0 } else { p.shared().rich_size(last, z, 400, Some(60_000.0), &[]).0 };
                        p.fill(rect(a.0 + x + 1.0, a.1 + text.matches('\n').count() as f32 * line + line * 0.1, 1.5, line * 0.8), 0.75, c.accent);
                    }
                }
            }
        }
        if let Some((_, i)) = self.mark.filter(|m| m.0 == page.id && self.edit && !self.grid) {
            if let Some(m) = page.marks.get(i) {
                let b = self.bounds(p.shared(), page, r, m);
                p.stroke(b, 4.0, 1.5, c.accent.alpha(0.85));
                kit::dot(p, c, (b.right(), b.bottom()));
            }
        }
    }
    pub fn paint(&self, p: &mut Painter, c: &Palette) {
        let going = matches!(self.grab, Some(Grab::Pages(_, true)));
        for (i, (page, r)) in self.now.pages.iter().zip(&self.rects).enumerate() {
            if !p.sees(r.inset(-8.0, -26.0)) {
                continue;
            }
            let chosen = self.grid() && self.chosen.contains(&page.id);
            if chosen {
                p.fill(r.inset(-8.0, -8.0), 9.0, c.accent.alpha(if going { 0.10 } else { 0.24 }));
            }
            self.draw_page(p, page, *r);
            self.draw_marks(p, c, page, *r);
            if chosen {
                p.stroke(r.inset(-1.5, -1.5), 2.0, 2.0, c.accent);
            }
            if self.grid() {
                let n = (i + 1).to_string();
                let w = p.measure(&n, 11.5, 600) + 14.0;
                let b = rect(r.cx() - w / 2.0, r.bottom() + 10.0, w, 18.0);
                if chosen {
                    p.fill(b, 9.0, c.accent);
                }
                p.text(&n, b, style(11.5, 600, if chosen { Color::WHITE } else { c.dim }, Align::Center));
            }
        }
        if let Some(gap) = self.gap {
            // Before the next one, or behind the last one of a row.
            let r = match (gap.checked_sub(1).and_then(|i| self.rects.get(i)), self.rects.get(gap)) {
                (Some(a), Some(b)) if (a.cy() - b.cy()).abs() < 60.0 => rect((a.right() + b.x) / 2.0 - 1.5, a.cy() - 74.0, 3.0, 148.0),
                (_, Some(b)) => rect(b.x - 14.0, b.cy() - 74.0, 3.0, 148.0),
                (Some(a), None) => rect(a.right() + 12.0, a.cy() - 74.0, 3.0, 148.0),
                _ => return,
            };
            p.fill(r, 1.5, c.accent);
        }
    }
    /// The pad for a signature, or the pages under the pointer.
    pub fn paint_float(&self, float: &mut Pane<Act>, s: &Stage, c: &Palette) -> Result<()> {
        let going = matches!(self.grab, Some(Grab::Pages(_, true)));
        float.layer.visual.SetOpacity((going || self.pad.is_some()) as u8 as f32)?;
        if let Some(lines) = &self.pad {
            let (w, h) = ((s.w - 60.0).min(560.0), 300.0);
            let b = rect((s.w - w) / 2.0, (s.hgt - h) / 2.0, w, h);
            let ok = Signature::of(lines).is_some();
            return float.paint(s, rect(0.0, 0.0, s.w, s.hgt), |p, v| {
                p.fill(rect(0.0, 0.0, s.w, s.hgt), 0.0, Color::BLACK.alpha(0.38));
                p.fill(b, 18.0, if c.dark { rgb(0x29292d) } else { rgb(0xf6f6f8) });
                p.stroke(b.inset(0.5, 0.5), 17.5, 1.0, c.text.alpha(0.14));
                p.text(tr("Your signature"), rect(b.x + 20.0, b.y + 12.0, w - 40.0, 22.0), style(15.0, 650, c.text, Align::Left));
                p.text(tr("Drawn once, kept locked for your account on this computer"), rect(b.x + 20.0, b.y + 34.0, w - 40.0, 18.0), style(12.0, 400, c.dim, Align::Left));
                let a = rect(b.x + 16.0, b.y + 62.0, w - 32.0, h - 118.0);
                p.fill(a, 12.0, Color::WHITE);
                p.fill(rect(a.x + 24.0, a.bottom() - 42.0, a.w - 48.0, 1.0), 0.0, Color::BLACK.alpha(0.16));
                p.text("×", rect(a.x + 24.0, a.bottom() - 66.0, 20.0, 22.0), style(16.0, 400, Color::BLACK.alpha(0.35), Align::Left));
                lines.iter().for_each(|l| p.pen(l, 2.6, Color { r: INK[0], g: INK[1], b: INK[2], a: 1.0 }));
                let mut x = b.right() - 16.0;
                for (label, act, on, main) in [(tr("Use it"), Do::Use, ok, true), (tr("Clear"), Do::Clear, !lines.is_empty(), false), (tr("Cancel"), Do::Shut, true, false)] {
                    let bw = p.measure(label, 13.0, 600) + 30.0;
                    let r = rect(x - bw, b.bottom() - 44.0, bw, 30.0);
                    let col = match (main && on, on) {
                        (true, _) => Color::WHITE,
                        (_, true) => c.text,
                        _ => c.faint,
                    };
                    p.fill(r, 15.0, if main && on { c.accent } else { c.text.alpha(0.09) });
                    p.text(label, r, style(13.0, 600, col, Align::Center));
                    if on {
                        spot(v, r, 15.0, Act::Leaf(act));
                    }
                    x -= bw + 8.0;
                }
            });
        }
        if !going {
            float.spots.clear();
            return Ok(());
        }
        let first = self.chosen.first().and_then(|c| self.index(*c)).unwrap_or(0);
        let (n, size) = (self.chosen.len(), self.rects.get(first).copied().unwrap_or_default());
        let (x, y) = self.at;
        let r = rect(x - size.w * 0.4, y - size.h * 0.4, size.w * 0.8, size.h * 0.8);
        let page = &self.now.pages[first];
        float.paint(s, rect(r.x - 20.0, r.y - 20.0, r.w + 40.0, r.h + 40.0), |p, _| {
            if n > 1 {
                p.fill(r.offset(6.0, 6.0), 1.0, Color::WHITE);
                p.stroke(r.offset(6.0, 6.0), 1.0, 1.0, Color::BLACK.alpha(0.3));
            }
            self.draw_page(p, page, r);
            if n > 1 {
                p.circle(r.right(), r.y, 11.0, c.accent);
                p.text(&n.to_string(), rect(r.right() - 11.0, r.y - 11.0, 22.0, 22.0), style(12.0, 700, Color::WHITE, Align::Center));
            }
        })
    }
    pub fn paint_bar(&self, bar: &mut Pane<Act>, sh: &Shared, s: &Stage, c: &Palette) -> Result<()> {
        bar.layer.visual.SetOpacity((self.edit && self.pad.is_none()) as u8 as f32)?;
        if !self.edit || self.pad.is_some() {
            bar.spots.clear();
            return Ok(());
        }
        let (grid, tool, any) = (self.grid, self.tool, !self.chosen.is_empty());
        let can = (!self.past.is_empty(), !self.ahead.is_empty());
        let some = any && self.chosen.len() < self.now.pages.len();
        let signed = self.sign.is_some();
        let ways = [(tr("Pages"), true), (tr("Fill in and sign"), false)];
        let tools: Vec<(char, Do, bool, bool)> = if grid {
            vec![(g::TURN, Do::Turn(true), true, false), (g::ADD, Do::Add, true, false), (g::OPEN, Do::Out, some, false), (g::DELETE, Do::Delete, some, false)]
        } else {
            vec![
                (g::HAND, Do::Tool(Tool::Hand), true, tool == Tool::Hand),
                (g::SIGN, Do::Tool(Tool::Sign), true, tool == Tool::Sign),
                (g::TEXT, Do::Tool(Tool::Text), true, tool == Tool::Text),
                (g::CHECK, Do::Tool(Tool::Tick), true, tool == Tool::Tick),
            ]
        };
        let new = tr("New signature");
        let more = !grid && tool == Tool::Sign && signed;
        // Wide enough for whatever language it speaks.
        let c = *c;
        let wide = |t: &str| sh.measure(t, 12.5, 600, None).0;
        let width = 6.0 + ways.iter().map(|w| wide(w.0) + 28.0).sum::<f32>() + 17.0 + tools.len() as f32 * 36.0 + if more { wide(new) + 32.0 } else { 0.0 } + 17.0 + 68.0 + 6.0;
        let b = rect((s.w - width) / 2.0, s.hgt - 56.0, width, 46.0);
        bar.paint(s, b, |p, v| {
            p.fill(b, 23.0, if c.dark { rgb(0x29292d).alpha(0.97) } else { Color::WHITE.alpha(0.97) });
            p.stroke_gradient(b.inset(0.5, 0.5), 23.0, 1.0, &[(0.0, c.text.alpha(0.2)), (1.0, c.text.alpha(0.09))], false);
            let mut x = b.x + 6.0;
            for (label, g) in ways {
                let w = p.measure(label, 12.5, 600) + 26.0;
                let r = rect(x, b.y + 6.0, w, 34.0);
                if g == grid {
                    p.fill(r, 17.0, c.text.alpha(0.13));
                }
                p.text(label, r, style(12.5, 600, if g == grid { c.text } else { c.dim }, Align::Center));
                spot(v, r, if g == grid { -1.0 } else { 17.0 }, Act::Leaf(Do::Grid(g)));
                x += w + 2.0;
            }
            let line = |p: &Painter, x: f32| p.fill(rect(x + 8.0, b.y + 13.0, 1.0, 20.0), 0.0, c.line);
            line(p, x);
            x += 17.0;
            for (icon, d, on, lit) in &tools {
                let r = rect(x, b.y + 6.0, 34.0, 34.0);
                if *lit {
                    p.fill(r, 17.0, c.accent);
                    p.icon(*icon, r, 14.0, Color::WHITE);
                    spot(v, r, -1.0, Act::Leaf(*d));
                } else {
                    kit::glyph(p, &c, v, r, *icon, *on, Act::Leaf(*d));
                }
                x += 36.0;
            }
            if more {
                let w = p.measure(new, 12.5, 600) + 24.0;
                let r = rect(x + 4.0, b.y + 8.0, w, 30.0);
                p.fill(r, 15.0, c.text.alpha(0.08));
                p.text(new, r, style(12.5, 600, c.text, Align::Center));
                spot(v, r, 15.0, Act::Leaf(Do::Pad));
                x += w + 8.0;
            }
            line(p, x);
            x += 17.0;
            for (icon, on, d) in [(g::UNDO, can.0, Do::Undo), (g::REDO, can.1, Do::Redo)] {
                kit::glyph(p, &c, v, rect(x, b.y + 6.0, 34.0, 34.0), icon, on, Act::Leaf(d));
                x += 34.0;
            }
        })
    }
}
