//! The terminal: command lines in tabs, or one that comes down from the top of the screen.
use super::kit::{entry, sub, tick, Entry};
use super::room::{hint, Body, Face, TOP};
use super::sheet::{Look, Sheet, Tabbed};
use super::win::{self, Button, Cursor, Ev};
use super::{Env, Which, Wish};
use crate::ui::{g, Role};
use crate::uia;
use crate::win::{capture, held};
use rancor_compose::parts::{glide, Caret};
use rancor_compose::{Cells, Layer, Painter};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::tr;
use rancor_core::term::{self, Ink, Mouse, Shape};
use rancor_core::{rect, store, Rect};
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::pty::{shells, Pty, Shell};
use rancor_platform::{keys, util};
use rancor_vt::{Move, Press, Term};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows_numerics::Vector3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Colours {
    #[default]
    Same,
    Dark,
    Light,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(u64),
    Shut(u64),
    Add(usize),
    New,
    Kinds,
    Find,
    Next(bool),
    NoFind,
    Tune,
    Done,
    Fonts,
    Font(String),
    Size(i32),
    Colours(Colours),
    Keep(usize),
    Usual,
    First(String),
    Copy,
    Paste,
    /// The question about it was answered.
    Really,
    All,
    Clear,
    Open(String),
    Name,
    Window,
    High(u8),
}
use Act::*;
const FIND: u16 = 1;
const NAME: u16 = 2;
/// Timers: more has been written, the page glides, the choice goes on beyond the edge.
const NEWS: usize = 1;
const GLIDE: usize = 2;
const PULL: usize = 3;
/// Nothing has been written for a while: what has gone out can be made smaller in memory.
const REST: usize = 4;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    font: String,
    size: f32,
    colours: Colours,
    keep: usize,
    /// The name of the command line that a new tab begins with; empty: the best one.
    first: String,
    /// Of the one that comes from the top, in tenths of the screen.
    high: u8,
}
impl Default for Kept {
    fn default() -> Self {
        Kept { font: "Cascadia Mono".into(), size: 13.0, colours: Colours::Same, keep: 10_000, first: String::new(), high: 5 }
    }
}
fn file() -> PathBuf {
    util::data_dir().join("terminal.json")
}

/// A place in everything that was ever written: the row since the beginning, and the column.
type Spot = (u64, usize);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Chosen {
    /// The word or line it began with, and where it goes to now.
    first: (Spot, Spot),
    to: Spot,
    /// 1 letters, 2 words, 3 lines.
    by: u8,
}
struct Tab {
    id: u64,
    shell: Shell,
    folder: String,
    pty: Option<Pty>,
    term: Arc<Mutex<Term>>,
    told: Arc<AtomicBool>,
    since: Instant,
    /// What the user calls it.
    name: String,
    /// How many rows it is scrolled up, and how many it is going to be.
    up: f32,
    goal: f32,
    chosen: Option<Chosen>,
    /// It has ended, with this.
    over: Option<u32>,
    news: bool,
    gone: u64,
}
impl Tab {
    fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let t = self.term.lock().unwrap().title.trim().to_string();
        let t = t.strip_prefix("Administrator: ").unwrap_or(&t);
        // cmd says where it lies before it says what it runs.
        let t = t.split_once(".exe - ").filter(|p| p.0.contains('\\')).map_or(t, |p| p.1).trim();
        // The path of the command line itself says nothing.
        if t.is_empty() || t.to_lowercase().ends_with(".exe") || t == "Windows PowerShell" {
            return self.shell.name.clone();
        }
        t.chars().take(120).collect()
    }
    fn send(&self, b: Vec<u8>) {
        if let Some(p) = &self.pty {
            p.write(b);
        }
    }
}
struct Found {
    at: Vec<(u64, usize, usize)>,
    now: usize,
    /// What it was looked for in.
    turn: u64,
    what: String,
}
enum Panel {
    Paste(String),
    /// Something still runs: in this tab, or in the whole window.
    Shut(Option<u64>),
    Tune,
    Name(u64),
}
enum Pull {
    Choose,
    Bar(f32),
    /// The program itself follows the mouse.
    Told(u8),
}
pub struct Console {
    /// It is the one that comes down from the top.
    drop: bool,
    k: Kept,
    kinds: Vec<Shell>,
    tabs: Vec<Tab>,
    here: usize,
    count: u64,
    cells: Cells,
    fonts: Vec<String>,
    layer: Layer,
    caret: Caret,
    caret_at: Option<Rect>,
    dirty: bool,
    painted: Instant,
    found: Option<Found>,
    panel: Option<Panel>,
    pull: Option<Pull>,
    /// Where it was clicked last and how often there.
    clicks: (Instant, (f32, f32), u8),
    pointer: (f32, f32),
    /// The letter that comes after this key was dealt with already.
    eaten: bool,
    /// The key that is down.
    down: u16,
    /// The link under the pointer while Ctrl is held: its row, from where to where.
    link: Option<(u64, usize, usize, String)>,
    told: (usize, usize),
    /// What is left of the wheel, for programs that hear of it and for those that get keys instead.
    turned: (i32, i32),
    out: bool,
    glided: Instant,
    /// The last name a program gave itself.
    titles: String,
    spent: (u32, Duration),
}

const LEFT: f32 = 14.0;
const DARK: [u32; 16] = [0x3c3c42, 0xff6b63, 0x5fd068, 0xf0c550, 0x5aa9ff, 0xc792ea, 0x56c8d8, 0xd2d2d7, 0x76767f, 0xff918a, 0x8ae391, 0xffdc78, 0x8cc4ff, 0xddb3f8, 0x88e2ed, 0xffffff];
const LIGHT: [u32; 16] = [0x1d1d1f, 0xc2281e, 0x1c7a2c, 0x8a6100, 0x0a5cc9, 0x8a3fb5, 0x0a7083, 0xdcdce1, 0x6e6e76, 0xd63a30, 0x258f38, 0xa07200, 0x1f72e0, 0xa04fcd, 0x128aa0, 0xffffff];

/// A letter's colour, and the one behind it if that is something of its own.
type Shade = (Color, Option<Color>);
struct Looks {
    dark: bool,
    text: Color,
    back: Color,
    accent: Color,
}
impl Looks {
    fn new(k: &Kept, c: &Palette) -> Looks {
        let dark = match k.colours {
            Colours::Same => c.dark,
            Colours::Dark => true,
            Colours::Light => false,
        };
        if c.stark && k.colours == Colours::Same {
            return Looks { dark, text: c.text, back: c.solid, accent: c.accent };
        }
        Looks { dark, text: if dark { rgb(0xe4e4e8) } else { rgb(0x1d1d1f) }, back: if dark { rgb(0x1c1c20) } else { rgb(0xfcfcfd) }, accent: c.accent }
    }
    fn ink(&self, i: Ink, text: bool) -> Color {
        match i {
            Ink::Usual => {
                if text {
                    self.text
                } else {
                    self.back
                }
            }
            Ink::Of(n @ 0..=15) => rgb(if self.dark { DARK } else { LIGHT }[n as usize]),
            Ink::Of(n @ 16..=231) => {
                let step = |v: u8| if v == 0 { 0 } else { 55 + v as u32 * 40 };
                let n = n - 16;
                rgb(step(n / 36) << 16 | step(n / 6 % 6) << 8 | step(n % 6))
            }
            Ink::Of(n) => rgb((8 + (n as u32 - 232) * 10) * 0x010101),
            Ink::Rgb(r, g, b) => rgb((r as u32) << 16 | (g as u32) << 8 | b as u32),
        }
    }
    /// Tell a page about its colours; programs ask for them.
    fn tell(&self, t: &mut Term) {
        t.colours(bytes(self.text), bytes(self.back), &std::array::from_fn(|n| bytes(self.ink(Ink::Of(n as u8), true))));
    }
    /// The colour of a letter and what is behind it, if that is something of its own.
    fn of(&self, c: &term::Cell) -> Shade {
        let (mut fg, mut bg) = (c.fg, c.bg);
        // Bold letters in one of the eight colours are meant to be the bright ones.
        if let (Ink::Of(n @ 0..=7), true) = (fg, c.style & term::BOLD != 0) {
            fg = Ink::Of(n + 8);
        }
        let turned = c.style & term::TURNED != 0;
        if turned {
            std::mem::swap(&mut fg, &mut bg);
        }
        let back = (bg != Ink::Usual || turned).then(|| self.ink(bg, turned));
        let on = back.unwrap_or(self.back);
        let mut f = self.ink(fg, !turned);
        // Programs choose colours for a dark window. What could not be read is moved towards what can.
        let least = if fg == Ink::Usual { 3.0 } else { 2.0 };
        if f.contrast(on) < least && c.fg != c.bg {
            let to = if on.luminance() > 0.35 { rgb(0x101012) } else { Color::WHITE };
            f = (1..=5).map(|i| f.mix(to, i as f32 / 5.0)).find(|x| x.contrast(on) >= least + 1.2).unwrap_or(to);
        }
        if c.style & term::DIM != 0 {
            f = f.mix(on, 0.42);
        }
        (f, back)
    }
}
fn bytes(c: Color) -> (u8, u8, u8) {
    let v = c.bits();
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn order(a: Spot, b: Spot) -> (Spot, Spot) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}
impl Chosen {
    /// From where to where, the end not part of it.
    fn span(&self, t: &Term) -> (Spot, Spot) {
        let to = unit(t, self.to, self.by);
        let (a, b) = (order(self.first.0, to.0).0, order(self.first.1, to.1).1);
        (a, b)
    }
}
fn base(t: &Term) -> u64 {
    t.gone - t.past as u64
}
/// The letter, word or line at a place.
fn unit(t: &Term, at: Spot, by: u8) -> (Spot, Spot) {
    let y = at.0.saturating_sub(base(t)).min(t.rows() as u64 - 1) as usize;
    match by {
        2 => {
            let (a, b) = t.word_at(y, at.1.min(t.w - 1));
            ((at.0, a), (at.0, b))
        }
        3 => {
            let (mut a, mut b) = (y, y);
            while a > 0 && t.row(a - 1).goes_on {
                a -= 1;
            }
            while b + 1 < t.rows() && t.row(b).goes_on {
                b += 1;
            }
            ((base(t) + a as u64, 0), (base(t) + b as u64, t.w))
        }
        _ => (at, at),
    }
}

impl Console {
    fn tab(&self) -> &Tab {
        &self.tabs[self.here]
    }
    fn save(&self) {
        let _ = store::save(&file(), &self.k);
    }
    fn first(&self) -> usize {
        self.kinds.iter().position(|s| s.name == self.k.first).unwrap_or(0)
    }
    /// How many letters fit, beside each other and one below the other.
    fn fits(&self, f: &Face) -> (usize, usize) {
        let r = f.room();
        (((r.w - LEFT - 10.0) / self.cells.w).floor().max(8.0) as usize, ((r.h - 12.0) / self.cells.h).floor().max(2.0) as usize)
    }
    fn add(&mut self, e: &Env, f: &Face, shell: Shell, folder: String) {
        self.count += 1;
        let (id, size) = (self.count, self.fits(f));
        let mut t = Term::new(size.0, size.1);
        t.keep(self.k.keep);
        Looks::new(&self.k, &e.pal).tell(&mut t);
        t.letter((self.cells.w * f.s.scale) as u32, (self.cells.h * f.s.scale) as u32);
        let tab = Tab {
            id,
            shell,
            folder,
            pty: None,
            term: Arc::new(Mutex::new(t)),
            told: Default::default(),
            since: Instant::now(),
            name: String::new(),
            up: 0.0,
            goal: 0.0,
            chosen: None,
            over: None,
            news: false,
            gone: 0,
        };
        let at = if self.tabs.is_empty() { 0 } else { self.here + 1 };
        self.tabs.insert(at, tab);
        self.here = at;
        self.begin(e, f, at);
    }
    /// Run its command line, also once more after it has ended.
    fn begin(&mut self, e: &Env, f: &Face, i: usize) {
        let t = &mut self.tabs[i];
        let (id, h, link) = (t.id, f.h(), e.link.clone());
        let (term, told, say) = (t.term.clone(), t.told.clone(), link.clone());
        let heard = move |b: &[u8]| {
            let answer = {
                let mut t = term.lock().unwrap();
                t.feed(b);
                std::mem::take(&mut t.answer)
            };
            if !told.swap(true, SeqCst) {
                hint::<Self>(&say, h, move |b, _, f| {
                    // One that cannot be seen need not be looked at that often.
                    if b.tabs.get(b.here).is_some_and(|t| t.id == id) {
                        b.dirty = true;
                    } else {
                        f.timer(NEWS, Some(60));
                    }
                });
            }
            answer
        };
        let over = move |code| hint::<Self>(&link, h, move |b, e, f| b.over(e, f, id, code));
        let size = {
            let t = t.term.lock().unwrap();
            (t.w, t.h)
        };
        (t.since, t.over) = (Instant::now(), None);
        match Pty::open(&t.shell.command, &t.folder, size, heard, over) {
            Ok(p) => t.pty = Some(p),
            Err(e) => {
                t.term.lock().unwrap().feed(format!("{}\r\n{}\r\n", tr("Failed to start this shell."), e.message()).as_bytes());
                t.over = Some(1);
            }
        }
        self.dirty = true;
    }
    /// Something was written in this tab.
    fn heard(&mut self, f: &mut Face, i: usize) {
        let here = i == self.here;
        let t = &mut self.tabs[i];
        t.told.store(false, SeqCst);
        let (bell, title, gone, folder, copied) = {
            let mut m = t.term.lock().unwrap();
            let title = m.title.clone();
            (std::mem::take(&mut m.bell), title, m.gone, m.folder.clone(), m.copied.take())
        };
        // A program may copy something while the user is with it, and only then.
        if let Some(s) = copied.filter(|_| here && f.active) {
            clipboard::write(f.h(), &Clip::Text(s));
        }
        f.timer(REST, Some(3000));
        if !folder.is_empty() {
            t.folder = folder;
        }
        // Whoever reads further up stays where they are.
        if t.goal > 0.0 {
            let more = (gone - t.gone) as f32;
            let most = t.term.lock().unwrap().past as f32;
            (t.goal, t.up) = ((t.goal + more).min(most), (t.up + more).min(most));
        }
        t.gone = gone;
        if !here && !t.news {
            t.news = true;
            f.fresh = true;
        }
        if bell && !(here && f.active) {
            f.s.flash();
        }
        if self.titles != title && (here || self.tabs.len() > 1) {
            self.titles = title;
            f.fresh = true;
        }
    }
    fn over(&mut self, e: &mut Env, f: &mut Face, id: u64, code: u32) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        // One that ends at once has something to say about it.
        if code != 0 && self.tabs[i].since.elapsed() < Duration::from_secs(3) {
            let t = &mut self.tabs[i];
            (t.over, t.pty) = (Some(code), None);
            let s = format!("\r\n\x1b[0;2m{}\x1b[0m\r\n", tr("Exited with code {}. Press Enter to restart.").replace("{}", &(code as i32).to_string()));
            t.term.lock().unwrap().feed(s.as_bytes());
            self.dirty = true;
            return;
        }
        self.drop_tab(e, f, i);
    }
    fn drop_tab(&mut self, e: &mut Env, f: &mut Face, i: usize) {
        self.tabs.remove(i);
        if i < self.here || self.here >= self.tabs.len() {
            self.here = self.here.saturating_sub(1);
        }
        (self.found, self.dirty, f.fresh) = (None, true, true);
        if self.tabs.is_empty() {
            if self.drop {
                f.s.hide();
            }
            e.link.event(f.h(), Ev::Close);
        } else {
            self.go(e, f, self.here);
        }
    }
    fn go(&mut self, e: &mut Env, f: &mut Face, i: usize) {
        self.here = i.min(self.tabs.len() - 1);
        self.tabs[self.here].news = false;
        (self.dirty, f.fresh, self.link) = (true, true, None);
        if self.found.is_some() {
            self.look(f, false);
        }
        let _ = e;
        self.size(f);
    }
    /// Every tab gets the size of the window.
    fn size(&mut self, f: &Face) {
        let (w, h) = self.fits(f);
        let k = f.s.scale;
        for t in &mut self.tabs {
            let mut m = t.term.lock().unwrap();
            m.letter((self.cells.w * k) as u32, (self.cells.h * k) as u32);
            if (m.w, m.h) != (w, h) {
                m.resize(w, h);
                t.gone = m.gone;
                drop(m);
                t.chosen = None;
                (t.up, t.goal) = (0.0, 0.0);
                if let Some(p) = &t.pty {
                    p.resize(w, h);
                }
            }
        }
        self.dirty = true;
    }
    fn letters(&mut self, e: &Env, f: &Face) {
        if let Ok(c) = Cells::new(&e.gfx.shared, &self.k.font, self.k.size, 400, 1.0, f.s.scale) {
            f.pace.set(Some(c.h / 40.0));
            self.cells = c;
        }
        self.size(f);
    }
    /// The place under a point of the window. The column may be one beyond the last letter.
    fn at(&self, f: &Face, (x, y): (f32, f32), half: bool) -> Spot {
        let t = self.tab();
        let m = t.term.lock().unwrap();
        let r = f.room();
        let row = ((y - r.y - 6.0) / self.cells.h - t.up + m.past as f32).floor().clamp(0.0, m.rows() as f32 - 1.0) as u64;
        let col = (x - r.x - LEFT) / self.cells.w + if half { 0.5 } else { 0.0 };
        (base(&m) + row, col.max(0.0).min(m.w as f32) as usize)
    }
    fn say(&mut self, b: Vec<u8>) {
        let t = &mut self.tabs[self.here];
        t.send(b);
        // What is typed is to be seen.
        if t.goal > 0.0 {
            t.goal = 0.0;
        }
        if t.up > 0.0 {
            t.up = 0.0;
            self.dirty = true;
        }
        if t.chosen.take().is_some() {
            self.dirty = true;
        }
    }
    fn paste(&mut self, f: &mut Face, s: String, sure: bool) {
        let m = self.tab().term.lock().unwrap().mode;
        // Every line of it would be run at once.
        if !sure && !m.paste && s.trim_end().contains('\n') {
            self.panel = Some(Panel::Paste(s));
            f.fresh = true;
            return;
        }
        let s = if m.paste { s } else { s.trim_end_matches(['\r', '\n']).to_string() };
        self.say(term::paste(&s, &m));
    }
    /// Files as the command line of this tab writes them.
    fn paths(&self, v: &[String]) -> String {
        let linux = self.tab().shell.linux;
        let one = |p: &String| {
            let p = match p.as_bytes() {
                [d, b':', ..] if linux => format!("/mnt/{}{}", d.to_ascii_lowercase() as char, p[2..].replace('\\', "/")),
                _ => p.clone(),
            };
            if p.chars().all(|c| c.is_alphanumeric() || "\\/:._-".contains(c)) {
                p
            } else {
                format!("\"{p}\"")
            }
        };
        v.iter().map(one).collect::<Vec<_>>().join(" ")
    }
    fn chosen(&self) -> Option<String> {
        let t = self.tab();
        let m = t.term.lock().unwrap();
        let (a, b) = t.chosen?.span(&m);
        let from = base(&m);
        let s = m.text((a.0.checked_sub(from)? as usize, a.1), (b.0.checked_sub(from)? as usize, b.1));
        Some(s).filter(|s| !s.is_empty())
    }
    fn copy(&mut self, f: &mut Face) -> bool {
        let Some(s) = self.chosen() else { return false };
        clipboard::write(f.h(), &Clip::Text(s.replace('\n', "\r\n")));
        self.tabs[self.here].chosen = None;
        self.dirty = true;
        true
    }
    fn scroll(&mut self, f: &Face, rows: f32, glide: bool) {
        let t = &mut self.tabs[self.here];
        let most = t.term.lock().unwrap().past as f32;
        t.goal = (t.goal + rows).clamp(0.0, most);
        if glide {
            // It always comes to rest on a whole row.
            t.goal = t.goal.round();
            self.glided = Instant::now();
            f.timer(GLIDE, Some(8));
        } else {
            t.up = t.goal;
        }
        self.dirty = true;
    }
    fn look(&mut self, f: &mut Face, fresh: bool) {
        let what = f.text(FIND).to_string();
        let t = &self.tabs[self.here];
        let m = t.term.lock().unwrap();
        let from = base(&m);
        let at: Vec<(u64, usize, usize)> = m.find(&what).into_iter().map(|(y, a, b)| (from + y as u64, a, b)).collect();
        let turn = m.turn;
        drop(m);
        // The one that was looked at stays it when more is written.
        let old = self.found.as_ref().and_then(|f| f.at.get(f.now).copied());
        let now = old.filter(|_| !fresh).map_or(usize::MAX, |o| at.partition_point(|a| *a < o)).min(at.len().saturating_sub(1));
        self.found = Some(Found { at, now, turn, what });
        self.dirty = true;
        if fresh {
            self.show_found(f);
        }
    }
    fn show_found(&mut self, f: &mut Face) {
        f.fresh = true;
        let Some(&(y, ..)) = self.found.as_ref().and_then(|v| v.at.get(v.now)) else { return };
        let t = &self.tabs[self.here];
        let m = t.term.lock().unwrap();
        // How far it is above the last page, in its middle if it cannot be seen now.
        let below = m.past as f32 - (y - base(&m)) as f32;
        let h = m.h as f32;
        drop(m);
        let top = t.goal - below;
        if top < 0.0 || top > h - 1.0 {
            let by = below + (h / 2.0).floor() - t.goal;
            self.scroll(f, by, true);
        }
        self.dirty = true;
    }
    fn draw(&self, p: &mut Painter, e: &Env, f: &Face, r: Rect) -> Option<(Rect, Shape)> {
        let l = Looks::new(&self.k, &e.pal);
        let t = self.tab();
        let m = t.term.lock().unwrap();
        if l.dark != e.pal.dark {
            p.fill(r, 0.0, l.back);
        }
        let (cw, ch, k) = (self.cells.w, self.cells.h, f.s.scale);
        let snap = |v: f32| (v * k).round() / k;
        let top = m.past as f32 - t.up;
        let from = top.floor().max(0.0) as usize;
        let x0 = snap(r.x + LEFT);
        let y0 = |i: usize| snap(r.y + 6.0 + (i as f32 - top) * ch);
        let chosen = t.chosen.map(|c| c.span(&m)).filter(|c| c.0 != c.1);
        let first = base(&m);
        // Most letters look like the one before.
        #[allow(clippy::type_complexity)]
        let last: std::cell::Cell<Option<((Ink, Ink, u8), Shade)>> = std::cell::Cell::new(None);
        let of = |c: &term::Cell| {
            let key = (c.fg, c.bg, c.style & !(term::UNDER | term::STRUCK | term::ITALIC | term::HIDDEN));
            match last.get().filter(|v| v.0 == key) {
                Some(v) => v.1,
                None => {
                    let v = l.of(c);
                    last.set(Some((key, v)));
                    v
                }
            }
        };
        let blind = |c: &term::Cell| c.style & term::HIDDEN != 0;
        for i in from..m.rows() {
            let y = y0(i);
            if y > r.bottom() {
                break;
            }
            let row = m.row(i);
            let abs = first + i as u64;
            let at = |x: usize| x0 + x as f32 * cw;
            let part = |a: usize, b: usize| rect(at(a), y, (b - a) as f32 * cw, ch);
            // What is behind the letters, in as few pieces as possible.
            let mut x = 0;
            while x < row.cells.len() {
                let bg = of(&row.cells[x]).1;
                let a = x;
                while x < row.cells.len() && of(&row.cells[x]).1 == bg {
                    x += 1;
                }
                if let Some(bg) = bg {
                    p.fill(part(a, x), 0.0, bg);
                }
            }
            if let Some((a, b)) = chosen.filter(|c| c.0 .0 <= abs && c.1 .0 >= abs) {
                let (from, to) = (if a.0 == abs { a.1 } else { 0 }, if b.0 == abs { b.1.min(m.w) } else { row.cells.len().max(from_end(&row)) + 1 });
                if to > from {
                    p.fill(part(from, to.min(m.w)), 0.0, l.accent.alpha(if l.dark { 0.42 } else { 0.28 }));
                }
            }
            if let Some(v) = &self.found {
                let s = v.at.partition_point(|q| q.0 < abs);
                for (n, q) in v.at.iter().enumerate().skip(s).take_while(|q| q.1 .0 == abs) {
                    p.fill(part(q.1, q.2), 2.0, if n == v.now { rgb(0xffb020).alpha(0.75) } else { rgb(0xffd34d).alpha(0.32) });
                }
            }
            // Letters of one kind are drawn together.
            let mut x = 0;
            while x < row.cells.len() {
                let c = row.cells[x];
                let more = row.more.iter().any(|m| m.0 as usize == x);
                if c.c == ' ' && !more || c.half == 2 || blind(&c) {
                    x += 1;
                    continue;
                }
                let (fg, _) = of(&c);
                if self.cells.shape(p, c.c, at(x), y, k, fg) {
                    x += 1;
                    continue;
                }
                let (bold, slant) = (c.style & term::BOLD != 0, c.style & term::ITALIC != 0);
                if c.half == 1 || more || !self.cells.has(c.c) {
                    let n = if c.half == 1 { 2 } else { 1 };
                    self.cells.guest(p, &row.text(x, x + 1), at(x), y, n, fg);
                    x += n;
                    continue;
                }
                let a = x;
                let mut s = vec![];
                while x < row.cells.len() {
                    let d = row.cells[x];
                    let same = d.c == ' '
                        || (d.style & (term::BOLD | term::ITALIC | term::DIM | term::TURNED | term::HIDDEN), d.fg, d.bg)
                            == (c.style & (term::BOLD | term::ITALIC | term::DIM | term::TURNED | term::HIDDEN), c.fg, c.bg);
                    let plain = d.half == 0 && !(0x2500..0x25A0).contains(&(d.c as u32)) && self.cells.has(d.c) && (row.more.is_empty() || !row.more.iter().any(|m| m.0 as usize == x));
                    if x > a && !(same && plain) {
                        break;
                    }
                    s.push(d.c);
                    x += 1;
                }
                while s.last() == Some(&' ') {
                    s.pop();
                }
                self.cells.draw(p, &s, at(a), y, fg, bold, slant);
            }
            // Lines below and through them.
            let thin = snap((self.k.size / 13.0).max(1.0 / k));
            for (x, c) in row.cells.iter().enumerate().filter(|c| c.1.style & (term::UNDER | term::STRUCK) != 0 || c.1.link > 0) {
                let fg = of(c).0;
                if c.style & term::UNDER != 0 {
                    p.fill(rect(at(x), snap(y + ch * 0.88), cw, thin), 0.0, fg);
                } else if c.link > 0 {
                    p.fill(rect(at(x) + cw * 0.2, snap(y + ch * 0.88), cw * 0.4, thin), 0.0, fg.alpha(0.6));
                }
                if c.style & term::STRUCK != 0 {
                    p.fill(rect(at(x), snap(y + ch * 0.54), cw, thin), 0.0, fg);
                }
            }
            if let Some((_, a, b, _)) = self.link.as_ref().filter(|v| v.0 == abs) {
                p.fill(rect(at(*a), snap(y + ch * 0.88), (b - a) as f32 * cw, thin), 0.0, l.accent);
            }
        }
        // How far up this is.
        if t.up > 0.01 || matches!(self.pull, Some(Pull::Bar(_))) {
            let b = self.bar(r, &m, t.up);
            p.fill(b, b.w / 2.0, l.text.alpha(0.35));
        }
        // The place of the next letter.
        let (cx, cy) = m.cursor();
        let (y, x) = (y0(m.past + cy), x0 + cx as f32 * cw);
        if !m.mode.cursor || t.over.is_some() || y > r.bottom() - 4.0 {
            return None;
        }
        let c = m.row(m.past + cy).get(cx);
        let wide = if c.half == 1 { 2.0 } else { 1.0 };
        let place = rect(x, y, cw * wide, ch);
        if !f.active || f.focus.is_some() {
            p.stroke(place.inset(0.5, 0.5), 1.0, 1.0, l.text.alpha(0.5));
            return None;
        }
        if m.mode.shape == Shape::Block {
            p.fill(place, 1.0, l.text);
            if c.c != ' ' {
                if self.cells.has(c.c) {
                    self.cells.draw(p, &[c.c], x, y, l.back, c.style & term::BOLD != 0, false);
                } else {
                    self.cells.guest(p, &c.c.to_string(), x, y, wide as usize, l.back);
                }
            }
            return Some((place, Shape::Block));
        }
        Some((place, m.mode.shape))
    }
    fn bar(&self, r: Rect, m: &Term, up: f32) -> Rect {
        let all = m.rows() as f32;
        let room = r.h - 8.0;
        let h = (room * m.h as f32 / all).max(28.0).min(room);
        let past = (m.past as f32).max(1.0);
        rect(r.right() - 9.0, r.y + 4.0 + (room - h) * (1.0 - up / past), 5.0, h)
    }
    fn mods() -> u8 {
        held(VK_SHIFT) as u8 | (held(VK_MENU) as u8) << 1 | (held(VK_CONTROL) as u8) << 2
    }
    /// Tell the program about the mouse, if it wants to know. True: it does.
    fn told(&mut self, f: &Face, b: u8, p: (f32, f32), down: bool, moved: bool) -> bool {
        let m = self.tab().term.lock().unwrap().mode;
        let wants = match m.mouse {
            Mouse::Off => false,
            Mouse::Clicks => !moved,
            Mouse::Drags => !moved || b < 3,
            Mouse::Moves => true,
        };
        if m.mouse == Mouse::Off || held(VK_SHIFT) && !matches!(self.pull, Some(Pull::Told(_))) {
            return false;
        }
        let r = f.room();
        let (w, h) = self.fits(f);
        let at = ((((p.0 - r.x - LEFT) / self.cells.w).max(0.0) as usize).min(w - 1), (((p.1 - r.y - 6.0) / self.cells.h).max(0.0) as usize).min(h - 1));
        if wants && !(moved && at == self.told) {
            self.told = at;
            self.tab().send(term::mouse(b, at.0, at.1, down, moved, Self::mods() & 6, &m));
        }
        true
    }
    fn over_link(&mut self, f: &Face, p: (f32, f32)) {
        let new = (held(VK_CONTROL) && !f.stands(p.0, p.1) && p.1 > TOP).then(|| self.at(f, p, false)).and_then(|(y, x)| {
            let m = self.tab().term.lock().unwrap();
            let i = (y - base(&m)) as usize;
            let url = m.link_at(i, x)?;
            let same = |x: &usize| m.link_at(i, *x).as_deref() == Some(&url);
            let a = (0..x).rev().take_while(same).last().unwrap_or(x);
            let b = (x..m.w).take_while(same).last().unwrap_or(x) + 1;
            Some((y, a, b, url))
        });
        if new != self.link {
            self.link = new;
            self.dirty = true;
        }
    }
    fn zoom(&mut self, e: &Env, f: &mut Face, by: i32) {
        self.k.size = if by == 0 { Kept::default().size } else { (self.k.size + by as f32).clamp(8.0, 36.0) };
        self.save();
        self.letters(e, f);
        f.fresh = true;
    }
    /// A key of ours. False: it belongs to the program.
    fn ours(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY) -> Result<bool> {
        let (ctrl, shift, alt) = (held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU));
        let page = self.fits(f).1 as f32 - 1.0;
        let whole = self.tab().term.lock().unwrap().whole();
        let n = self.tabs.len();
        match k {
            VK_TAB if ctrl => self.go(e, f, (self.here + if shift { n - 1 } else { 1 }) % n),
            VK_INSERT if ctrl && !shift => _ = self.copy(f),
            VK_INSERT if shift && !ctrl => self.act(e, f, Paste)?,
            VK_PRIOR if shift && !ctrl && !whole => self.scroll(f, page, true),
            VK_NEXT if shift && !ctrl && !whole => self.scroll(f, -page, true),
            VK_UP if ctrl && shift => self.scroll(f, 1.0, true),
            VK_DOWN if ctrl && shift => self.scroll(f, -1.0, true),
            VK_HOME if ctrl && shift => self.scroll(f, 1e9, true),
            VK_END if ctrl && shift => self.scroll(f, -1e9, true),
            VK_C if ctrl && !shift && !alt => return Ok(self.copy(f)),
            VK_V if ctrl && !alt => self.act(e, f, Paste)?,
            VK_C if ctrl && shift => _ = self.copy(f),
            VK_T if ctrl && shift => self.act(e, f, New)?,
            VK_W if ctrl && shift => self.act(e, f, Shut(self.tab().id))?,
            VK_F if ctrl && shift => self.act(e, f, Find)?,
            VK_A if ctrl && shift => self.act(e, f, All)?,
            VK_K if ctrl && shift => self.act(e, f, Clear)?,
            VK_N if ctrl && shift => self.act(e, f, Window)?,
            VK_OEM_COMMA if ctrl && !alt => self.act(e, f, Tune)?,
            VK_OEM_PLUS | VK_ADD if ctrl && !alt => self.zoom(e, f, 1),
            VK_OEM_MINUS | VK_SUBTRACT if ctrl && !alt && !shift => self.zoom(e, f, -1),
            VK_0 if ctrl && !alt && !shift => self.zoom(e, f, 0),
            VIRTUAL_KEY(d @ 0x31..=0x39) if ctrl && alt && !held(VK_RMENU) => {
                let i = (d - 0x31) as usize;
                if i < n {
                    self.go(e, f, i);
                }
            }
            VK_RETURN if self.tab().over.is_some() => self.begin(e, f, self.here),
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// A key for the program. False: its letter will come.
    fn typed_key(&mut self, k: VIRTUAL_KEY) -> bool {
        // Whole words from an input method, and keys that are only held for others.
        if [VK_PROCESSKEY, VK_PACKET, VK_SHIFT, VK_CONTROL, VK_MENU, VK_CAPITAL, VK_NUMLOCK].contains(&k) {
            return false;
        }
        let mods = Self::mods();
        let mut p = press(k, mods);
        let writes = p.plain.is_some_and(|c| c > ' ') || k == VK_SPACE;
        // AltGr writes letters. Everything else with Ctrl or Alt is an order.
        let order = mods & 6 != 0 && !(mods & 4 != 0 && held(VK_RMENU));
        let b = {
            let mut t = self.tab().term.lock().unwrap();
            if writes && !order && t.kitty & 8 == 0 || !writes && p.plain.is_none() && !p.known() {
                return false;
            }
            if k == VK_RETURN && mods == 1 && t.mode.paste && t.kitty == 0 {
                // Programs that read whole pastes also know this as a new line.
                b"\x1b\r".to_vec()
            } else {
                if self.down == k.0 {
                    p.move_ = Move::Again;
                }
                t.key(&p)
            }
        };
        self.say(b);
        true
    }
    fn mouse(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        match *ev {
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                self.pointer = p;
                match self.pull {
                    Some(Pull::Choose) => {
                        let at = self.at(f, p, true);
                        let r = f.room();
                        f.timer(PULL, (p.1 < r.y || p.1 > r.bottom()).then_some(40));
                        if let Some(c) = &mut self.tabs[self.here].chosen {
                            c.to = at;
                        }
                        self.dirty = true;
                        return Ok(true);
                    }
                    Some(Pull::Bar(by)) => {
                        let r = f.room();
                        let t = self.tab();
                        let m = t.term.lock().unwrap();
                        let b = self.bar(r, &m, t.up);
                        let along = ((p.1 - by - r.y - 4.0) / (r.h - 8.0 - b.h).max(1.0)).clamp(0.0, 1.0);
                        let to = (1.0 - along) * m.past as f32 - t.goal;
                        drop(m);
                        self.scroll(f, to, false);
                        return Ok(true);
                    }
                    Some(Pull::Told(b)) => {
                        self.told(f, b, p, true, true);
                        return Ok(true);
                    }
                    None => {}
                }
                if p.1 < TOP || f.stands(p.0, p.1) {
                    self.over_link(f, p);
                    return Ok(false);
                }
                self.over_link(f, p);
                let told = self.told(f, 35, p, true, true);
                f.pointer = None;
                win::cursor(if self.link.is_some() {
                    Cursor::Hand
                } else if told {
                    Cursor::Arrow
                } else {
                    Cursor::Text
                });
                f.no_hover(e)?;
                return Ok(true);
            }
            Ev::Press(b, x, y, twice) => {
                let p = f.s.point(x, y);
                if p.1 < TOP || f.stands(p.0, p.1) {
                    if b == Button::Middle {
                        if let Some(id) = self.tabs.iter().map(|t| t.id).find(|id| f.where_is(&Tab(*id)).is_some_and(|r| r.contains(p.0, p.1))) {
                            self.act(e, f, Shut(id))?;
                        }
                        return Ok(true);
                    }
                    return Ok(false);
                }
                if f.focus.is_some() {
                    f.no_focus();
                }
                self.over_link(f, p);
                if let Some((.., url)) = self.link.clone().filter(|_| b == Button::Left) {
                    util::open(&url);
                    return Ok(true);
                }
                let r = f.room();
                if b == Button::Left && p.0 > r.right() - 13.0 && self.tab().up > 0.0 {
                    let t = self.tab();
                    let bar = self.bar(r, &t.term.lock().unwrap(), t.up);
                    let by = if bar.inset(-6.0, 0.0).contains(p.0, p.1) { p.1 - bar.y } else { bar.h / 2.0 };
                    self.pull = Some(Pull::Bar(by));
                    capture(Some(f.h()));
                    return Ok(true);
                }
                let code = match b {
                    Button::Left => 0,
                    Button::Middle => 1,
                    Button::Right => 2,
                };
                if self.told(f, code, p, true, false) {
                    self.pull = Some(Pull::Told(code));
                    capture(Some(f.h()));
                    return Ok(true);
                }
                match b {
                    Button::Left => {
                        let near = (p.0 - self.clicks.1 .0).hypot(p.1 - self.clicks.1 .1) < 5.0 && self.clicks.0.elapsed() < Duration::from_millis(500);
                        let n = if near { self.clicks.2 % 3 + 1 } else { 1 + twice as u8 };
                        self.clicks = (Instant::now(), p, n);
                        let at = self.at(f, p, n == 1);
                        let t = &mut self.tabs[self.here];
                        match &mut t.chosen {
                            Some(c) if held(VK_SHIFT) => c.to = at,
                            c => {
                                let first = unit(&t.term.lock().unwrap(), at, n);
                                *c = Some(Chosen { first, to: at, by: n });
                            }
                        }
                        self.pull = Some(Pull::Choose);
                        capture(Some(f.h()));
                        self.dirty = true;
                    }
                    Button::Middle => self.act(e, f, Paste)?,
                    Button::Right => {
                        let v = self.menu(f, p);
                        f.pop(e, p, false, v)?;
                    }
                }
                return Ok(true);
            }
            Ev::Release(b, x, y) => {
                let Some(p) = self.pull.take() else { return Ok(false) };
                capture(None);
                f.timer(PULL, None);
                if let Pull::Told(c) = p {
                    self.pull = Some(Pull::Told(c));
                    let at = f.s.point(x, y);
                    self.told(f, c, at, false, false);
                    self.pull = None;
                }
                let t = &mut self.tabs[self.here];
                if t.chosen.is_some_and(|c| c.by == 1 && c.first.0 == c.to) {
                    t.chosen = None;
                }
                (self.dirty, _) = (true, b);
                return Ok(true);
            }
            Ev::Lost => {
                self.pull = None;
                f.timer(PULL, None);
            }
            Ev::Wheel(d, x, y) => {
                let p = f.s.point(x, y);
                if held(VK_CONTROL) {
                    self.zoom(e, f, d.signum());
                    return Ok(true);
                }
                // Fingers speak in small steps; programs only know whole ones.
                let whole = |had: &mut i32, one: i32| {
                    *had = if *had * d < 0 { d } else { *had + d };
                    let n = *had / one;
                    *had %= one;
                    n.unsigned_abs() as usize
                };
                let (notch, rows) = (whole(&mut self.turned.0, 120), whole(&mut self.turned.1, 40));
                if self.tab().term.lock().unwrap().mode.mouse != Mouse::Off && !held(VK_SHIFT) && notch == 0 {
                    return Ok(true);
                }
                if (0..notch).any(|_| self.told(f, if d > 0 { 64 } else { 65 }, p, true, false)) {
                    // Every notch is one of its own.
                    return Ok(true);
                }
                let m = {
                    let mut t = self.tab().term.lock().unwrap();
                    let whole = t.whole();
                    whole.then(|| t.key(&press(if d > 0 { VK_UP } else { VK_DOWN }, 0)))
                };
                if let Some(b) = m {
                    self.tab().send(b.repeat(rows));
                } else {
                    self.scroll(f, d as f32 / 40.0, d.abs() >= 120);
                }
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
    fn menu(&mut self, f: &Face, p: (f32, f32)) -> Vec<Entry<Act>> {
        let mut v = vec![];
        let (y, x) = self.at(f, p, false);
        let url = {
            let m = self.tab().term.lock().unwrap();
            m.link_at((y - base(&m)) as usize, x)
        };
        if let Some(u) = url {
            v.push(entry(g::LINK, tr("Open link"), "", Open(u)));
            v.push(Entry::Line);
        }
        if self.chosen().is_some() {
            v.push(entry(g::COPY, tr("Copy"), "Ctrl+C", Copy));
        }
        v.push(entry(g::PASTE, tr("Paste"), "Ctrl+V", Paste));
        v.push(entry(g::ALL, tr("Select all"), "Ctrl+Shift+A", All));
        v.push(Entry::Line);
        v.push(entry(g::SEARCH, tr("Find"), "Ctrl+Shift+F", Find));
        v.push(entry(g::DELETE, tr("Clear"), "Ctrl+Shift+K", Clear));
        v.push(entry(g::EDIT, tr("Rename tab…"), "", Name));
        v.push(Entry::Line);
        v.push(entry(g::ADD, tr("New tab"), "Ctrl+Shift+T", New));
        if !self.drop {
            v.push(entry(g::NEW_WINDOW, tr("New window"), "Ctrl+Shift+N", Window));
        }
        v.push(entry(g::SETTINGS, tr("Settings"), "Ctrl+,", Tune));
        v
    }
    /// The one from the top comes or goes.
    fn slide(&mut self, e: &Env, f: &mut Face, on: bool) -> Result<()> {
        self.out = on;
        if on {
            f.s.hang(self.k.high as f32 / 10.0);
            f.fresh = true;
            self.size(f);
            f.s.root.SetOffset(Vector3 { X: 0.0, Y: -f.s.hgt * f.s.scale, Z: 0.0 })?;
            f.s.show();
            glide(&f.s.root, 0.0, 0.0, e.motion.follow())
        } else {
            f.s.hide();
            Ok(())
        }
    }
    fn step(&self, t: &mut Sheet, r: Rect, name: &str, size: String, less: Act, more: Act) {
        let c = t.c;
        t.fill(r, r.h / 2.0, c.well);
        t.center(&size, r, 13.0, 600, c.text);
        for (glyph, x, act) in [('\u{E738}', r.x, less), (g::ADD, r.right() - r.h, more)] {
            let b = rect(x, r.y, r.h, r.h);
            t.icon(glyph, b, 11.0, c.dim);
            t.place(b, name, r.h / 2.0, act);
        }
    }
}
/// A key as Windows would tell about it.
fn press(k: VIRTUAL_KEY, mods: u8) -> Press {
    let (scan, extended, text, plain) = keys::meaning(k.0, mods & 1 != 0);
    Press { key: k.0, scan, extended, mods, text, plain, move_: Move::Down }
}
/// How much of a row is written.
fn from_end(r: &term::Row) -> usize {
    r.cells.iter().rposition(|c| c.c != ' ').map_or(0, |i| i + 1)
}

impl super::sheet::Acts for Act {}
impl Body for Console {
    type Act = Act;
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)> {
        let tab = self.tabs.get(self.here)?;
        let mut t = uia::Thing::new(f.room().scale(f.s.scale), tab.title(), Role::Field);
        let m = tab.term.lock().unwrap();
        // The lines that can be seen.
        let last = (m.rows() - 1).saturating_sub(tab.goal.max(0.0) as usize);
        t.text = Some(m.text((last.saturating_sub(m.h - 1), 0), (last, usize::MAX)).trim_end().into());
        Some((uia::Group { things: vec![t], ..Default::default() }, Some(0)))
    }
    fn asked(&mut self, _: &mut Env, _: &mut Face, _: usize, _: &uia::Ask) -> bool {
        true
    }
    const WHICH: Which = Which::Terminal;
    const SIZE: (f32, f32) = (900.0, 580.0);
    const LEAST: (f32, f32) = (360.0, 200.0);
    const HAS_SIDE: bool = false;
    const BARE: bool = true;
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self> {
        let k: Kept = store::load(&file());
        let drop = f.which() == Which::Drop;
        win::with_alt(f.h());
        if drop {
            f.plain = true;
            f.s.hang(k.high as f32 / 10.0);
        }
        let cells = Cells::new(&e.gfx.shared, &k.font, k.size, 400, 1.0, f.s.scale)?;
        f.pace.set(Some(cells.h / 40.0));
        let mut me = Console {
            drop,
            k,
            kinds: shells(),
            tabs: vec![],
            here: 0,
            count: 0,
            cells,
            fonts: vec![],
            layer: e.gfx.layer()?,
            caret: Caret::new(&e.gfx, e.pal.text)?,
            caret_at: None,
            dirty: true,
            painted: Instant::now(),
            found: None,
            panel: None,
            pull: None,
            clicks: (Instant::now(), (-99.0, 0.0), 0),
            pointer: (0.0, 0.0),
            eaten: false,
            down: 0,
            link: None,
            told: (usize::MAX, 0),
            turned: (0, 0),
            out: false,
            glided: Instant::now(),
            titles: String::new(),
            spent: Default::default(),
        };
        me.open(e, f, what);
        if me.tabs.is_empty() {
            let s = me.kinds[me.first()].clone();
            me.add(e, f, s, String::new());
        }
        Ok(me)
    }
    /// `in <folder>`: a tab there. `run <command>`: a tab with this in it. `toggle`: the one from the top.
    fn open(&mut self, e: &mut Env, f: &mut Face, what: &str) {
        let first = self.kinds[self.first()].clone();
        if let Some(d) = what.strip_prefix("in ") {
            self.add(e, f, first, d.trim_matches('"').to_string());
        } else if let Some(c) = what.strip_prefix("run ") {
            self.add(e, f, Shell { name: c.split([' ', '"']).find(|s| !s.is_empty()).unwrap_or(c).into(), command: c.into(), linux: false }, String::new());
        } else if let Some(s) = what.strip_prefix("say ") {
            self.say(format!("{s}\r").into_bytes());
        } else if what == "toggle" && self.drop && !self.tabs.is_empty() {
            let on = !(f.s.seen() && f.active);
            let _ = self.slide(e, f, on);
        }
    }
    fn show(&mut self, e: &mut Env, f: &mut Face) {
        if self.drop {
            let _ = self.slide(e, f, true);
        } else {
            f.s.show();
        }
    }
    fn title(&self) -> String {
        if self.tabs.len() == 1 {
            self.tab().title()
        } else {
            String::new()
        }
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let a = t.area;
        let items = vec![
            (g::SEARCH, tr("Find"), true, self.found.is_some(), Find),
            (g::SETTINGS, tr("Settings"), true, false, Tune),
            (g::ADD, tr("New tab"), true, false, New),
            (g::DOWN, tr("Other command lines"), true, false, Kinds),
        ];
        let end = t.tools(a.right() - 4.0, a.cy(), items) - 12.0;
        if self.tabs.len() < 2 {
            return;
        }
        let v = self.tabs.iter().enumerate().map(|(i, x)| Tabbed { name: x.title(), on: i == self.here, dot: x.news, act: Tab(x.id), shut: Shut(x.id) }).collect();
        t.tabs(end, v);
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        let Some(v) = &self.found else { return };
        let c = t.c;
        let a = t.area;
        let r = rect(a.right() - 356.0, a.y + 10.0, 340.0, 44.0);
        t.draw(r, move |p| {
            p.fill(r.inset(-1.0, -1.0).offset(0.0, 2.0), 23.0, Color::BLACK.alpha(0.16));
            p.fill(r, 22.0, c.sheet(rgb(0x333338), rgb(0xffffff)));
            p.stroke(r.inset(0.5, 0.5), 21.5, 1.0, c.line);
        });
        t.icon(g::SEARCH, rect(r.x + 14.0, r.y, 16.0, r.h), 13.0, c.dim);
        t.bare(rect(r.x + 38.0, r.y + 7.0, 140.0, 30.0), FIND, tr("Find"), 13.0);
        let n = if t.typed(FIND).is_empty() {
            String::new()
        } else if v.at.is_empty() {
            tr("Nothing").into()
        } else {
            format!("{} / {}", v.now + 1, v.at.len())
        };
        t.right(&n, rect(r.x + 180.0, r.y, 62.0, r.h), 12.0, 400, c.dim);
        for (i, (glyph, name, act)) in [(g::UP, tr("Previous"), Next(false)), (g::DOWN, tr("Next"), Next(true)), (g::CLOSE, tr("Close"), NoFind)].into_iter().enumerate() {
            let b = rect(r.x + 248.0 + i as f32 * 29.0, r.y + 8.0, 28.0, 28.0);
            t.icon(glyph, b, 11.0, c.text);
            t.place(b, name, 14.0, act);
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.panel.as_ref().map(|p| match p {
            Panel::Tune => 440.0,
            Panel::Paste(_) => 460.0,
            _ => 380.0,
        })
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let a = t.area;
        let (x, w) = (a.x + 24.0, a.w - 48.0);
        let Some(p) = &self.panel else { return };
        let head = match p {
            Panel::Paste(s) => tr("Paste {} lines?").replace("{}", &s.trim_end().lines().count().to_string()),
            Panel::Shut(_) => tr("Something is still running").into(),
            Panel::Tune => tr("Terminal").into(),
            Panel::Name(_) => tr("Rename tab").into(),
        };
        t.text(&head, rect(x, a.y + 20.0, w, 26.0), 17.0, 650, c.text);
        let mut y = a.y + 54.0;
        let ok = match p {
            Panel::Paste(s) => {
                y += t.para(tr("The shell executes each line immediately when pasted."), (x, y), w, 13.0, 400, c.dim) + 12.0;
                let lines: Vec<String> = s.trim_end().lines().take(8).map(|l| l.chars().take(200).collect()).collect();
                let r = rect(x, y, w, lines.len() as f32 * 19.0 + 18.0);
                t.fill(r, 10.0, c.well);
                for (i, l) in lines.iter().enumerate() {
                    let at = rect(r.x + 12.0, r.y + 9.0 + i as f32 * 19.0, r.w - 24.0, 19.0);
                    t.text(l, at, 12.0, 400, c.text);
                }
                y = r.bottom() + 18.0;
                Some((tr("Paste"), Look::Strong))
            }
            Panel::Shut(one) => {
                let s = if one.is_some() { tr("Closing this tab ends the running process.") } else { tr("Closing this window ends the running process.") };
                y += t.para(s, (x, y), w, 13.0, 400, c.dim) + 20.0;
                Some((tr("Close"), Look::Bad))
            }
            Panel::Name(_) => {
                t.field(rect(x, y, w, 34.0), NAME, tr("Name"), None, 13.0);
                y += 52.0;
                Some((tr("Done"), Look::Strong))
            }
            Panel::Tune => {
                let mut row = |t: &mut Sheet, name: &str, wide: f32| {
                    let r = rect(x, y, w, 32.0);
                    t.text(name, r, 13.0, 450, c.text);
                    // The one from the top is not high.
                    y += if self.drop { 36.0 } else { 44.0 };
                    rect(r.right() - wide, r.y, wide, 32.0)
                };
                let r = row(t, tr("Typeface"), 220.0);
                t.drop(r, &self.k.font, Fonts);
                let r = row(t, tr("Text size"), 120.0);
                self.step(t, r, tr("Text size"), format!("{}", self.k.size), Size(-1), Size(1));
                let r = row(t, tr("Colours"), 250.0);
                t.choice(r, [(tr("As Rancor"), Colours::Same), (tr("Dark"), Colours::Dark), (tr("Light"), Colours::Light)].map(|(n, v)| (n.into(), self.k.colours == v, Act::Colours(v))).into());
                let r = row(t, tr("Lines to keep"), 250.0);
                t.choice(r, [1_000, 10_000, 100_000].map(|n| (rancor_core::calc::grouped(n as f64), self.k.keep == n, Keep(n))).into());
                let r = row(t, tr("New tabs begin with"), 220.0);
                t.drop(r, &self.kinds[self.first()].name, Usual);
                if self.drop {
                    let r = row(t, tr("Height"), 250.0);
                    t.choice(r, [4, 5, 7, 10].map(|n| (format!("{} %", n as u32 * 10), self.k.high == n, High(n))).into());
                }
                y += 8.0;
                None
            }
        };
        let mut right = a.right() - 24.0;
        let b = match ok {
            Some((label, look)) => t.small_right(right, y, None, label, look, Really),
            None => t.small_right(right, y, None, tr("Done"), Look::Strong, Done),
        };
        right = b.x - 10.0;
        if ok.is_some() {
            t.small_right(right, y, None, tr("Cancel"), Look::Plain, Done);
        }
        t.reach(y + 30.0 + 22.0);
    }
    fn shut_panel(&mut self, _: &mut Env, f: &mut Face) {
        self.panel = None;
        f.no_focus();
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        f.fresh = true;
        match a {
            Tab(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.go(e, f, i);
                }
            }
            Shut(id) => {
                let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return Ok(()) };
                let t = &self.tabs[i];
                if t.pty.as_ref().is_some_and(|p| p.busy()) || t.shell.linux && t.term.lock().unwrap().whole() {
                    self.panel = Some(Panel::Shut(Some(id)));
                } else {
                    self.drop_tab(e, f, i);
                }
            }
            New => self.act(e, f, Add(self.first()))?,
            Add(i) => {
                let s = self.kinds[i].clone();
                // Beside its neighbour, if they speak of folders in the same way.
                let d = self.tabs.get(self.here).filter(|t| t.shell.linux == s.linux && !s.linux).map(|t| t.folder.clone()).unwrap_or_default();
                self.add(e, f, s, d);
                self.go(e, f, self.here);
            }
            Kinds => {
                let v = self.kinds.iter().enumerate().map(|(i, s)| entry(if s.linux { g::CODE } else { g::PROMPT }, &s.name, "", Add(i))).collect();
                f.pop_under(e, &Kinds, v)?;
            }
            Find => {
                if let Some(s) = self.chosen().filter(|s| !s.contains('\n')) {
                    f.set(FIND, &s);
                }
                self.look(f, true);
                f.go_to(FIND);
            }
            Next(on) => {
                if let Some(v) = self.found.as_mut().filter(|v| !v.at.is_empty()) {
                    let n = v.at.len();
                    v.now = (v.now + if on { 1 } else { n - 1 }) % n;
                    self.show_found(f);
                }
            }
            NoFind => {
                (self.found, self.dirty) = (None, true);
                f.no_focus();
            }
            Tune => {
                if self.fonts.is_empty() {
                    self.fonts = e.gfx.shared.even_families();
                }
                self.panel = Some(Panel::Tune);
            }
            Done => self.shut_panel(e, f),
            Fonts => {
                let v = self.fonts.iter().map(|n| tick(*n == self.k.font, n, Font(n.clone()))).collect();
                f.pop_under(e, &Fonts, v)?;
            }
            Font(n) => {
                self.k.font = n;
                self.save();
                self.letters(e, f);
            }
            Size(by) => self.zoom(e, f, by),
            Act::Colours(v) => {
                self.k.colours = v;
                self.save();
                self.dress(e, f)?;
            }
            Keep(n) => {
                self.k.keep = n;
                self.save();
                self.tabs.iter().for_each(|t| t.term.lock().unwrap().keep(n));
            }
            Usual => {
                let v = self.kinds.iter().map(|s| tick(self.kinds[self.first()] == *s, &s.name, First(s.name.clone()))).collect();
                f.pop_under(e, &Usual, v)?;
            }
            First(n) => {
                self.k.first = n;
                self.save();
            }
            High(n) => {
                self.k.high = n;
                self.save();
                f.s.hang(n as f32 / 10.0);
                self.size(f);
            }
            Copy => _ = self.copy(f),
            Paste => {
                if let Some(Clip::Files(v)) = clipboard::read(f.h()) {
                    let s = self.paths(&v);
                    self.paste(f, s, true);
                } else if let Some(s) = clipboard::text(f.h()) {
                    self.paste(f, s, false);
                }
            }
            Really => match self.panel.take() {
                Some(Panel::Paste(s)) => self.paste(f, s, true),
                Some(Panel::Shut(Some(id))) => {
                    if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                        self.drop_tab(e, f, i);
                    }
                }
                Some(Panel::Shut(None)) => {
                    self.tabs.clear();
                    e.link.event(f.h(), Ev::Close);
                }
                Some(Panel::Name(id)) => {
                    let n = f.text(NAME).trim().to_string();
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                        t.name = n;
                    }
                    f.no_focus();
                }
                _ => {}
            },
            All => {
                let t = &mut self.tabs[self.here];
                let m = t.term.lock().unwrap();
                let end = (base(&m) + m.rows() as u64 - 1, m.w);
                t.chosen = Some(Chosen { first: ((base(&m), 0), (base(&m), 0)), to: end, by: 1 });
                self.dirty = true;
            }
            Clear => {
                let t = &mut self.tabs[self.here];
                t.term.lock().unwrap().forget();
                (t.up, t.goal, t.chosen) = (0.0, 0.0, None);
                // The program writes its line again.
                let old = self.tab().shell.command.contains("cmd.exe");
                self.say(if old { b"\x1bcls\r".to_vec() } else { vec![12] });
                self.dirty = true;
            }
            Open(u) => _ = util::open(&u),
            Name => {
                f.set(NAME, &self.tab().title());
                self.panel = Some(Panel::Name(self.tab().id));
                f.go_to(NAME);
            }
            Window => e.wishes.push(Wish::Another(Which::Terminal, String::new())),
        }
        Ok(())
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face, id: u16) {
        if id == FIND {
            self.look(f, true);
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16) {
        let _ = self.act(e, f, if id == FIND { Next(held(VK_SHIFT)) } else { Really });
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        match ev {
            Ev::Active(on) => {
                self.dirty = true;
                let t = self.tabs.get(self.here);
                if let Some(t) = t.filter(|t| t.term.lock().unwrap().mode.focus) {
                    t.send(if *on { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
                }
                if self.drop && !on && self.out && self.panel.is_none() {
                    self.slide(e, f, false)?;
                }
                return Ok(false);
            }
            Ev::Leave => self.pointer = (-1.0, -1.0),
            _ => {}
        }
        if self.tabs.is_empty() || f.busy() {
            return Ok(false);
        }
        match ev {
            Ev::Key(k) => {
                let k = VIRTUAL_KEY(*k);
                if k == VK_CONTROL {
                    self.over_link(f, self.pointer);
                    return Ok(true);
                }
                if f.focus.is_some() {
                    if k == VK_ESCAPE {
                        self.act(e, f, NoFind)?;
                        return Ok(true);
                    }
                    let own = held(VK_CONTROL) && held(VK_SHIFT) && k != VK_LEFT && k != VK_RIGHT;
                    return Ok(own && self.ours(e, f, k)?);
                }
                self.eaten = self.ours(e, f, k)? || self.typed_key(k);
                self.down = k.0;
                Ok(true)
            }
            Ev::Up(k) => {
                (self.down, self.eaten) = (0, false);
                let t = self.tab();
                let mut m = t.term.lock().unwrap();
                // Only few want to know that, and only in exact words.
                if m.kitty & 2 != 0 && f.focus.is_none() {
                    let b = m.key(&Press { move_: Move::Up, ..press(VIRTUAL_KEY(*k), Self::mods()) });
                    drop(m);
                    t.send(b);
                }
                Ok(true)
            }
            Ev::Char(c) if f.focus.is_none() => {
                if std::mem::take(&mut self.eaten) {
                    return Ok(true);
                }
                let mut s = String::new();
                if held(VK_MENU) && !held(VK_CONTROL) {
                    s.push('\x1b');
                }
                s.push(*c);
                self.say(s.into_bytes());
                Ok(true)
            }
            Ev::Drop(v, ..) => {
                let s = self.paths(v);
                self.paste(f, s, true);
                Ok(true)
            }
            _ => self.mouse(e, f, ev),
        }
    }
    fn tick(&mut self, _: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        match id {
            NEWS => {
                f.timer(NEWS, None);
                for i in 0..self.tabs.len() {
                    if i != self.here && self.tabs[i].told.load(SeqCst) {
                        self.heard(f, i);
                    }
                }
            }
            REST => {
                let since = Instant::now();
                let more = self.tabs.iter().any(|t| {
                    let mut m = t.term.lock().unwrap();
                    while !m.packed && since.elapsed() < Duration::from_millis(4) {
                        m.pack();
                    }
                    !m.packed
                });
                f.timer(REST, more.then_some(50));
            }
            GLIDE => {
                let by = 1.0 - (-self.glided.elapsed().as_secs_f32() / 0.045).exp();
                self.glided = Instant::now();
                let t = &mut self.tabs[self.here];
                t.up += (t.goal - t.up) * by;
                if (t.goal - t.up).abs() < 0.02 {
                    t.up = t.goal;
                    f.timer(GLIDE, None);
                }
                self.dirty = true;
            }
            PULL => {
                let r = f.room();
                let (_, y) = self.pointer;
                let by = if y < r.y { (r.y - y) / 14.0 } else { -(y - r.bottom()) / 14.0 };
                self.scroll(f, by.clamp(-6.0, 6.0), false);
                let at = self.at(f, self.pointer, true);
                if let Some(c) = &mut self.tabs[self.here].chosen {
                    c.to = at;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn context(&mut self, _: &mut Env, _: &mut Face, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Tab(id)) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.here = i;
                    self.dirty = true;
                }
                let kinds = self.kinds.iter().enumerate().map(|(i, s)| entry(g::PROMPT, &s.name, "", Add(i))).collect();
                vec![entry(g::EDIT, tr("Rename tab…"), "", Name), sub(g::ADD, tr("New tab"), kinds), Entry::Line, entry(g::CLOSE, tr("Close"), "Ctrl+Shift+W", Shut(id))]
            }
            _ => vec![],
        }
    }
    fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()> {
        let l = Looks::new(&self.k, &e.pal);
        self.layer = e.gfx.layer()?;
        self.caret = Caret::new(&e.gfx, l.text)?;
        self.caret_at = None;
        let all = f.under.Children()?;
        all.RemoveAll()?;
        all.InsertAtTop(&self.layer.visual)?;
        all.InsertAtTop(&self.caret.visual)?;
        for t in &self.tabs {
            l.tell(&mut t.term.lock().unwrap());
        }
        self.dirty = true;
        Ok(())
    }
    fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()> {
        if self.tabs.is_empty() {
            return Ok(());
        }
        let (w, h) = self.fits(f);
        let size = {
            let t = self.tab().term.lock().unwrap();
            (t.w, t.h)
        };
        if size != (w, h) {
            self.size(f);
        }
        if !self.dirty && !self.layer.stale() {
            return Ok(());
        }
        // No screen shows more than this, and a program that writes a lot is not held up by it.
        let since = self.painted.elapsed().as_millis() as u32;
        let held = self.tab().term.lock().unwrap().held;
        let wait = if held { 60 } else { 7 };
        if since < wait {
            f.timer(NEWS, Some(wait - since));
            return Ok(());
        }
        (self.dirty, self.painted) = (false, Instant::now());
        if self.tab().told.load(SeqCst) {
            self.heard(f, self.here);
            if f.fresh {
                // The name of the tab is painted with everything else, in a moment.
                self.dirty = true;
                f.timer(NEWS, Some(1));
            }
        }
        if let Some(v) = &self.found {
            let turn = self.tab().term.lock().unwrap().turn;
            if v.turn != turn && !v.what.is_empty() {
                self.look(f, false);
                self.dirty = false;
            }
        }
        let r = f.room();
        let k = f.s.scale;
        self.layer.visual.SetOffset(Vector3 { X: 0.0, Y: (r.y * k).round(), Z: 0.0 })?;
        let mut at = None;
        let since = Instant::now();
        self.layer.paint(r.w, r.h, k, |p| at = self.draw(p, e, f, rect(0.0, 0.0, r.w, r.h)))?;
        if std::env::var_os("RANCOR_TEST").is_some() {
            self.spent = (self.spent.0 + 1, self.spent.1 + since.elapsed());
            if self.spent.0.is_multiple_of(100) {
                println!("{} pages, {:?} each", self.spent.0, self.spent.1 / self.spent.0);
            }
        }
        let line =
            at.filter(|a| a.1 != Shape::Block).map(|(a, s)| if s == Shape::Bar { rect(a.x, a.y + 1.0, (1.6 * self.k.size / 13.0).max(1.0), a.h - 2.0) } else { rect(a.x, a.bottom() - 2.5, a.w, 2.0) });
        let line = line.map(|a| a.offset(0.0, r.y));
        self.caret.visual.SetIsVisible(line.is_some())?;
        if line != self.caret_at {
            self.caret_at = line;
            if let Some(c) = line {
                self.caret.place(c.scale(k))?;
            }
        }
        if let Some((a, _)) = at {
            crate::win::caret(f.h(), (a.x * k) as i32, ((a.y + r.y) * k) as i32, (a.h * k) as i32);
        }
        Ok(())
    }
    fn portrait(&mut self, e: &Env, f: &Face, p: &mut Painter) {
        if self.tabs.is_empty() {
            return;
        }
        if let Some((a, s)) = self.draw(p, e, f, f.room()) {
            if s == Shape::Bar {
                p.fill(rect(a.x, a.y + 1.0, 1.6, a.h - 2.0), 0.0, e.pal.text);
            }
        }
    }
    fn shut(&mut self, e: &mut Env, f: &mut Face) -> bool {
        if self.drop && !self.tabs.is_empty() {
            let _ = self.slide(e, f, false);
            return false;
        }
        if self.tabs.iter().any(|t| t.pty.as_ref().is_some_and(|p| p.busy()) || t.shell.linux && t.over.is_none() && t.term.lock().unwrap().whole()) {
            self.panel = Some(Panel::Shut(None));
            f.fresh = true;
            return false;
        }
        true
    }
}
