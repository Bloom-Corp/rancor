//! Writing quick notes: what the keys do on a page with several lines, and taking it back.
use crate::app::{App, Tick};
use crate::overlay::Slot;
use crate::state::*;
use crate::views::{notes as view, topic};
use crate::win;
use rancor_compose::Laid;
use rancor_core::edit::{Move, TextBox};
use rancor_core::i18n::tr;
use rancor_core::{notes, Rect};
use rancor_platform::{clipboard, util};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What is typed without a break is taken back at once.
const BREATH: Duration = Duration::from_millis(900);
const STEPS: usize = 80;

/// What to do with a note.
#[derive(Clone, Debug, PartialEq)]
pub enum Jot {
    New,
    /// One with this in it, without opening it.
    Add(String),
    Pin(u64),
    Copy(u64),
    Delete(u64),
    /// The one just deleted comes back.
    Back,
    /// The line with the caret is something to do.
    List,
    /// The box at this character.
    Tick(usize),
}
/// What happened to the open page.
#[derive(Default)]
pub struct Pen {
    past: Vec<TextBox>,
    future: Vec<TextBox>,
    /// The last change, and whether it was a letter.
    last: Option<(Instant, bool)>,
    /// Going up and down keeps to this place.
    x: Option<f32>,
    /// Where it was clicked, and when.
    click: Option<(Instant, usize)>,
}

impl App {
    pub fn on_notes(&self) -> Option<u64> {
        match self.panel() {
            Some(What::Notes(n)) => Some(*n),
            _ => None,
        }
    }
    /// The one to open when nobody said which: the last one, or an empty one.
    pub fn some_note(&mut self) -> u64 {
        match self.st.jots.list("").first() {
            Some(n) => *n,
            None => self.st.jots.add("", util::local_now()),
        }
    }
    /// It is about to be seen.
    pub fn open_jot(&mut self, id: u64) {
        let text = self.st.jots.get(id).map_or(String::new(), |n| n.text.clone());
        self.st.drafts.insert(Field::Jot, TextBox::new(&text));
        self.pen = Pen::default();
        self.st.jots.tidy(Some(id));
        self.set_field(Some(Field::Jot));
        self.reveal = true;
    }
    pub fn close_notes(&mut self) {
        self.st.jots.tidy(None);
        for f in [Field::Jot, Field::Jots] {
            self.st.drafts.remove(&f);
        }
        self.st.jot_gone = None;
    }
    fn jots_changed(&mut self) {
        self.unsaved.jots = true;
        self.after(Tick::Save, 700);
        self.dirty |= topic::EDIT;
    }
    fn show_note(&mut self, id: u64) {
        let on = self.shown.panel.as_ref().map(|p| p.monitor);
        self.open(What::Notes(id), on, None);
    }
    pub fn jot(&mut self, j: Jot) {
        let now = util::local_now();
        match j {
            Jot::New => {
                self.st.drafts.remove(&Field::Jots);
                let id = self.st.jots.add("", now);
                self.show_note(id);
            }
            Jot::Add(t) => {
                // An empty page somebody has just begun is not taken for it.
                self.st.jots.add(&t, now);
                self.jots_changed();
                self.close(true);
                self.say(tr("Noted"), &t);
            }
            Jot::Pin(id) => {
                self.st.jots.pin(id);
                self.jots_changed();
            }
            Jot::Copy(id) => {
                if let Some(t) = self.st.jots.get(id).map(|n| n.text.clone()) {
                    clipboard::write(self.link_host(), &clipboard::Clip::Text(t));
                    self.say(tr("Copied"), "");
                }
            }
            Jot::Delete(id) => {
                let list = self.st.jots.list(self.st.draft(Field::Jots));
                let at = list.iter().position(|n| *n == id).unwrap_or(0);
                let next = list.get(at + 1).or(at.checked_sub(1).and_then(|n| list.get(n))).copied();
                self.st.jot_gone = self.st.jots.remove(id).filter(|n| !n.empty());
                self.jots_changed();
                if self.on_notes() == Some(id) {
                    let next = next.unwrap_or_else(|| self.some_note());
                    self.show_note(next);
                }
            }
            Jot::Back => {
                if let Some(n) = self.st.jot_gone.take() {
                    let id = n.id;
                    self.st.jots.0.push(n);
                    self.jots_changed();
                    self.show_note(id);
                }
            }
            Jot::List => self.write(false, |t| {
                let (text, by) = notes::check(&t.text, t.caret);
                let to = t.caret.saturating_add_signed(by as isize);
                *t = TextBox::new(&text);
                t.place(to, false);
            }),
            Jot::Tick(at) => self.write(false, |t| t.text = notes::tick(&t.text, at)),
        }
    }

    /// Change the page. `letter`: one of many that belong together.
    fn write(&mut self, letter: bool, f: impl FnOnce(&mut TextBox)) {
        let t = self.st.drafts.entry(Field::Jot).or_default();
        let before = t.clone();
        f(t);
        self.pen.x = None;
        self.dirty |= topic::EDIT;
        self.reveal = true;
        if t.text == before.text {
            return;
        }
        let now = Instant::now();
        let goes_on = letter && self.pen.last.is_some_and(|(at, l)| l && now - at < BREATH);
        if !goes_on {
            self.pen.past.push(before);
            if self.pen.past.len() > STEPS {
                self.pen.past.remove(0);
            }
        }
        self.pen.future.clear();
        self.pen.last = Some((now, letter));
        self.note_written();
    }
    fn note_written(&mut self) {
        let Some(id) = self.on_notes() else { return };
        let text = self.st.draft(Field::Jot).to_string();
        if self.st.jots.write(id, &text, util::local_now()) {
            self.jots_changed();
        }
    }
    /// The text came from somewhere else than these keys.
    pub fn note_edited(&mut self) {
        self.note_written();
    }
    fn undo(&mut self, back: bool) {
        let p = &mut self.pen;
        let (from, to) = if back { (&mut p.past, &mut p.future) } else { (&mut p.future, &mut p.past) };
        let Some(t) = from.pop() else { return };
        let now = self.st.drafts.insert(Field::Jot, t).unwrap_or_default();
        to.push(now);
        p.last = None;
        self.reveal = true;
        self.dirty |= topic::EDIT;
        self.note_written();
    }
    pub fn note_typed(&mut self, c: char) {
        self.write(!c.is_whitespace(), |t| {
            t.write(c.encode_utf8(&mut [0; 4]));
            if c == ' ' {
                if let Some((n, to)) = notes::shape(&t.before(t.caret)) {
                    t.anchor = t.caret - n;
                    t.write(&to);
                }
            }
        });
    }
    /// Where the page is on the screen, and what is where on it.
    fn with_page<T>(&mut self, f: impl FnOnce(&TextBox, &Laid, Rect) -> T) -> Option<T> {
        let r = self.screens.iter().find_map(|s| {
            let s = [Slot::Sheet, Slot::Pop].into_iter().find_map(|l| s.surface(l))?;
            Some(s.page.edit(Field::Jot)?.0.offset(s.rect.x, s.rect.y))
        })?;
        let t = self.st.drafts.get(&Field::Jot)?;
        let marks = view::runs(&t.text, &self.st.pal);
        let text = view::shown(&t.text);
        let l = self.gfx.shared.lay(&view::block(&text, &marks, r.w))?;
        Some(f(t, &l, r))
    }
    /// The page was pressed there, or the pointer is being pulled over it.
    pub fn note_pressed(&mut self, x: f32, y: f32, select: bool, pulled: bool) {
        let Some(at) = self.with_page(|_, l, r| l.near(x - r.x, y - r.y)) else { return };
        let now = Instant::now();
        let twice = !pulled && self.pen.click.is_some_and(|(t, n)| n == at && now - t < Duration::from_millis(unsafe { GetDoubleClickTime() } as u64));
        if !pulled {
            self.pen.click = Some((now, at));
        }
        (self.pen.x, self.pen.last) = (None, None);
        if let Some(t) = self.st.drafts.get_mut(&Field::Jot) {
            if twice {
                // The whole word.
                let c: Vec<char> = t.text.chars().collect();
                let word = |c: &char| c.is_alphanumeric() || *c == '_';
                let from = c[..at.min(c.len())].iter().rposition(|c| !word(c)).map_or(0, |n| n + 1);
                let to = c[at.min(c.len())..].iter().position(|c| !word(c)).map_or(c.len(), |n| at + n);
                (t.anchor, t.caret) = (from, to);
            } else {
                let at = if select { at } else { notes::beside_mark(&t.text, usize::MAX, at) };
                t.place(at, select);
            }
        }
        self.dirty |= topic::EDIT;
    }
    /// The keyboard; `false` when the key means nothing here.
    pub fn note_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let Some(id) = self.on_notes() else { return false };
        if self.focus.is_some() || self.shown.menu.is_some() || win::held(VK_MENU) {
            return false;
        }
        match k {
            VK_N if ctrl => {
                self.jot(Jot::New);
                return true;
            }
            VK_F if ctrl => {
                self.set_field(Some(Field::Jots));
                return true;
            }
            _ => {}
        }
        if self.st.field == Some(Field::Jots) {
            let list = self.st.jots.list(self.st.draft(Field::Jots));
            let at = list.iter().position(|n| *n == id);
            match k {
                VK_UP | VK_DOWN if !list.is_empty() => {
                    let to = match at {
                        None => 0,
                        Some(n) if k == VK_UP => n.saturating_sub(1),
                        Some(n) => (n + 1).min(list.len() - 1),
                    };
                    self.show_note(list[to]);
                    self.set_field(Some(Field::Jots));
                }
                VK_RETURN => match list.first().filter(|_| at.is_none()) {
                    Some(n) => self.show_note(*n),
                    None => self.set_field(Some(Field::Jot)),
                },
                _ => return false,
            }
            return true;
        }
        if self.st.field != Some(Field::Jot) {
            return false;
        }
        let host = self.link_host();
        match k {
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END => self.note_moves(k, ctrl, shift),
            VK_LEFT | VK_RIGHT => {
                let m = match (k == VK_LEFT, ctrl) {
                    (true, true) => Move::WordLeft,
                    (true, false) => Move::Left,
                    (false, true) => Move::WordRight,
                    (false, false) => Move::Right,
                };
                self.pen.last = None;
                self.write(false, |t| {
                    let was = t.caret;
                    t.go(m, shift);
                    if !shift {
                        t.place(notes::beside_mark(&t.text, was, t.caret), false);
                    }
                });
            }
            VK_BACK => self.write(!ctrl, |t| {
                // The mark goes as one.
                if let Some((_, from, _)) = notes::mark(&t.text, t.caret).filter(|m| t.caret == t.anchor && t.caret == m.2) {
                    t.anchor = from;
                }
                t.delete(if ctrl { Move::WordLeft } else { Move::Left })
            }),
            VK_DELETE => self.write(!ctrl, |t| t.delete(if ctrl { Move::WordRight } else { Move::Right })),
            VK_RETURN => self.write(false, |t| {
                let before = t.before(t.selection().0);
                let line = before.rsplit('\n').next().unwrap_or("");
                let (next, gone) = notes::next_line(line);
                if gone > 0 && t.caret == t.anchor {
                    // An empty point ends the list.
                    t.anchor = t.caret - gone;
                }
                t.write(&next);
            }),
            VK_TAB => self.write(false, |t| t.write("\t")),
            VK_A if ctrl => self.write(false, TextBox::select_all),
            VK_Z if ctrl => self.undo(!shift),
            VK_Y if ctrl => self.undo(false),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = self.st.drafts.get(&Field::Jot).map_or(String::new(), |t| t.selected());
                if !s.is_empty() {
                    clipboard::write(host, &clipboard::Clip::Text(s.replace('\n', "\r\n")));
                    if k == VK_X {
                        self.write(false, |t| t.write(""));
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    self.write(false, |t| t.write(&notes::paste(&s)));
                }
            }
            _ => return false,
        }
        true
    }
    /// Up, down, and to the ends of what is seen as a line.
    fn note_moves(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let keep = self.pen.x;
        let Some((to, x)) = self.with_page(|t, l, _| {
            let c = l.caret(t.caret);
            let x = keep.unwrap_or(c.x);
            let to = match k {
                VK_HOME if ctrl => 0,
                VK_END if ctrl => t.len(),
                VK_HOME => l.near(-10.0, c.cy()),
                VK_END => l.near(1e5, c.cy()),
                _ => {
                    let by = match k {
                        VK_UP => -c.h / 2.0 - 2.0,
                        VK_DOWN => c.h / 2.0 + 2.0,
                        VK_PRIOR => -400.0,
                        _ => 400.0,
                    };
                    match c.cy() + by {
                        y if y < 0.0 => 0,
                        y if y > l.height() => t.len(),
                        y => l.near(x, y),
                    }
                }
            };
            (to, x)
        }) else {
            return;
        };
        self.pen.last = None;
        self.write(false, |t| {
            // Not taken for a step to the left.
            let to = if shift { to } else { notes::beside_mark(&t.text, usize::MAX, to) };
            t.place(to, shift)
        });
        self.pen.x = (!matches!(k, VK_HOME | VK_END)).then_some(x);
    }
}
