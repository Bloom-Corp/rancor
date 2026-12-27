//! The same setup on every computer: reads what the others wrote into the folder they share, and writes our file there.
//! Nothing happens until something changes, here or in the folder.
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::same::{Book, Part, Setup, Sheet, EXT};
use rancor_core::store;
use rancor_platform::{folder, util};
use std::path::Path;

/// What can be pressed on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Sm {
    /// Ask which folder.
    Choose,
    Show,
    Turn(Part),
    Stop,
}
#[derive(Default)]
pub struct Keep {
    book: Book,
    watch: Option<folder::Watch>,
    /// The folder is being read; and once more after that.
    busy: bool,
    again: bool,
}
/// For the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    /// The other computers, and when they changed something last, in seconds.
    pub others: Vec<(String, i64)>,
    /// The folder cannot be read right now.
    pub lost: bool,
}

/// All files in the folder that are readable; `None` if the folder is not there.
fn read(dir: &str) -> Option<Vec<Sheet>> {
    const MOST: u64 = 40 << 20;
    let mut v = vec![];
    for f in std::fs::read_dir(dir).ok()?.flatten() {
        let p = f.path();
        if p.extension().is_some_and(|e| e == EXT) && f.metadata().is_ok_and(|m| m.is_file() && m.len() < MOST) {
            v.extend(std::fs::read_to_string(&p).ok().as_deref().and_then(Sheet::read));
        }
    }
    Some(v)
}

impl App {
    /// The folder was chosen, or left, or Rancor has just begun.
    pub fn start_same(&mut self) {
        let dir = self.st.cfg.same.folder.clone();
        self.cancel(Tick::Same);
        self.same.watch = None;
        self.st.same = Shared::default();
        self.dirty |= topic::VIEW;
        if dir.is_empty() {
            if !self.same.book.folder.is_empty() {
                let b = std::mem::take(&mut self.same.book);
                let _ = store::save(&file("same.json"), &Book::new(b.sheet.id, b.sheet.name));
            }
            return;
        }
        let mut b: Book = store::load(&file("same.json"));
        if b.sheet.id.is_empty() {
            b.sheet.id = format!("{:x}", rancor_core::notes::fresh());
        }
        if b.folder != dir {
            // As it was before, in case that is not what was wanted.
            let _ = store::write_atomic(&file(&format!("before.{}", rancor_core::backup::EXT)), self.packed().as_bytes());
            b = Book { folder: dir.clone(), ..Book::new(b.sheet.id, String::new()) };
        }
        b.sheet.name = std::env::var("COMPUTERNAME").unwrap_or_default();
        self.same.book = b;
        self.after(Tick::Same, 300);
    }
    /// Read the folder.
    pub fn look_at_same(&mut self) {
        let dir = self.st.cfg.same.folder.clone();
        if dir.is_empty() {
            return;
        }
        if std::mem::replace(&mut self.same.busy, true) {
            self.same.again = true;
            return;
        }
        if self.same.watch.is_none() {
            let link = self.link.clone();
            self.same.watch = folder::watch(&dir, move || link.send(Msg::SameMoved));
        }
        let link = self.link.clone();
        util::thread("same", move || {
            let v = read(&dir);
            link.send(Msg::Same(dir, v));
        });
    }
    pub fn same_read(&mut self, dir: String, all: Option<Vec<Sheet>>) {
        self.same.busy = false;
        if std::mem::take(&mut self.same.again) {
            self.after(Tick::Same, 500);
        }
        if dir != self.st.cfg.same.folder {
            return;
        }
        let Some(all) = all else {
            // A disk that is not plugged in, a cloud that is not signed in yet.
            self.st.same.lost = true;
            self.same.watch = None;
            self.dirty |= topic::VIEW;
            return self.later(Tick::Same, 600_000);
        };
        let id = self.same.book.sheet.id.clone();
        let mine_there = all.iter().any(|s| s.id == id);
        let others: Vec<Sheet> = all.into_iter().filter(|s| s.id != id).collect();
        let mut names: Vec<(String, i64)> = others.iter().map(|s| (s.name.clone(), s.at / 1000)).collect();
        names.order_key(|n| std::cmp::Reverse(n.1));
        names.dedup_by(|a, b| a.0 == b.0);
        self.st.same = Shared { others: names, lost: false };
        self.dirty |= topic::VIEW;

        let base = match &self.worn {
            Some(w) => w.under(&self.st.cfg),
            None => self.st.cfg.clone(),
        };
        let st = &self.st;
        let mut here = Setup { cfg: base, notes: st.jots.clone(), todos: st.todos.clone(), events: st.own.clone(), layouts: st.layouts.clone() };
        let was = self.same.book.clone();
        let changed = self.same.book.meet(&self.st.cfg.same, &mut here, &others, util::now_ms());
        if self.same.book != was || !mine_there {
            if self.same.book.sheet != was.sheet || !mine_there {
                self.same.book.sheet.at = util::now_ms();
                let (text, to) = (serde_json::to_vec(&self.same.book.sheet), Path::new(&dir).join(self.same.book.sheet.file()));
                util::thread("same", move || {
                    if let Ok(t) = text {
                        let _ = store::write_atomic(&to, &t);
                    }
                });
            }
            let _ = store::save(&file("same.json"), &self.same.book);
        }
        if changed {
            self.put_same(here);
        }
    }
    fn put_same(&mut self, new: Setup) {
        let (st, u) = (&mut self.st, &mut self.unsaved);
        if st.todos != new.todos {
            (st.todos, u.todos) = (new.todos, true);
        }
        if st.own != new.events {
            (st.own, u.own) = (new.events, true);
        }
        if st.layouts != new.layouts {
            (st.layouts, u.layouts) = (new.layouts, true);
        }
        if st.jots != new.notes {
            // The empty page somebody has just begun is not in what the others know, and stays.
            (st.jots, u.jots) = (new.notes, true);
            if let Some(n) = self.on_notes().and_then(|id| self.st.jots.get(id)) {
                let t = n.text.clone();
                if self.st.draft(Field::Jot) != t {
                    self.st.drafts.insert(Field::Jot, TextBox::new(&t));
                }
            }
        }
        let cfg = match &mut self.worn {
            Some(w) => {
                let c = w.again(&self.st.cfg, new.cfg);
                let _ = store::save(&file("profile.json"), &self.worn);
                c
            }
            None => new.cfg,
        };
        self.set(|c| *c = cfg);
        self.after(Tick::Save, 400);
        self.dirty |= topic::ALL;
    }
    pub fn same_act(&mut self, a: Sm) {
        match a {
            Sm::Choose => {
                let link = self.link.clone();
                util::thread("same", move || {
                    if let Some(p) = crate::pick::folder() {
                        link.send(Msg::SameFolder(p));
                    }
                });
            }
            Sm::Show => {
                let f = self.st.cfg.same.folder.clone();
                self.close(false);
                util::thread("open", move || _ = util::open(&f));
            }
            Sm::Turn(p) => self.set(|c| c.same.turn(p)),
            Sm::Stop => {
                self.set(|c| c.same.folder.clear());
                self.say(tr("This computer goes its own way again"), tr("Everything stays as it is now"));
            }
        }
        self.dirty |= topic::VIEW;
    }
}
