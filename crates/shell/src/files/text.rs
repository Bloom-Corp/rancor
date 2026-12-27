//! The text editor: plain text, Markdown and code in tabs. What is not saved is kept all the same,
//! so closing the window or losing power costs nothing.
use super::kit::{entry, style, sub, tick, Entry};
use super::look::{draw_block, lay, tint, Laid};
use super::room::{tell, Body, Face, TOP};
use super::sheet::{Look, Sheet, Tabbed};
use super::win::{self, Button, Cursor, Ev};
use super::{Env, Which, Wish};
use crate::ui::{g, Role};
use crate::uia;
use crate::win::{capture, held};
use rancor_compose::parts::Caret;
use rancor_compose::{Align, Cells, Layer, Painter};
use rancor_core::color::{rgb, Color};
use rancor_core::colouring::{self, Inside, Tint, Tongue};
use rancor_core::doc::{At, Code, Doc, Go, Grid, Sel};
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::{json, listing, markdown, rect, store, Rect};
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::util;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows_numerics::Vector3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Craft {
    Upper,
    Lower,
    Title,
    Sort,
    Once,
    Trim,
    Tidy,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(u64),
    Shut(u64),
    New,
    Files,
    Choose,
    Open(String),
    Save,
    SaveAs,
    Find,
    Swap,
    Next(bool),
    NoFind,
    Exact,
    Whole,
    One,
    Every,
    Read,
    Tune,
    Done,
    Drop,
    Fonts,
    Font(String),
    Size(i32),
    Wrap,
    Numbers,
    Help,
    Line,
    Codes,
    Code(Code),
    Ends,
    End(bool),
    Tongues,
    Tongue(String),
    Units,
    Unit(String),
    Cut,
    Copy,
    Paste,
    All,
    Undo,
    Redo,
    Craft(Craft),
    Again,
    Mine,
    Window,
    Show,
    Look(String),
}
use Act::*;
const FIND: u16 = 1;
const SWAP: u16 = 2;
const LINE: u16 = 3;
/// Timers: what is written is kept, the page glides, the choice goes on beyond the edge.
const KEEP: usize = 1;
const GLIDE: usize = 2;
const PULL: usize = 3;
const FOOT: f32 = 28.0;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    font: String,
    size: f32,
    wrap: bool,
    numbers: bool,
    /// Brackets are closed and lines moved in by themselves, in code.
    help: bool,
    recent: Vec<String>,
    pages: Vec<Old>,
    here: usize,
}
impl Default for Kept {
    fn default() -> Self {
        Kept { font: "Cascadia Mono".into(), size: 13.5, wrap: true, numbers: true, help: true, recent: vec![], pages: vec![], here: 0 }
    }
}
/// A page as it was left.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Old {
    id: u64,
    path: Option<String>,
    /// There is a copy with what was not saved.
    draft: bool,
    code: Code,
    crlf: bool,
    stamp: u64,
    at: At,
    top: usize,
    tongue: String,
}
fn dir() -> PathBuf {
    util::data_dir().join("text")
}
fn file() -> PathBuf {
    dir().join("text.json")
}
fn draft(id: u64) -> PathBuf {
    dir().join(format!("{id}.txt"))
}
fn stamp(p: &str) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}
fn last(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

struct Leaf {
    id: u64,
    path: Option<String>,
    doc: Doc,
    code: Code,
    crlf: bool,
    /// When the file was changed last, as far as we know.
    stamp: u64,
    /// The kind of code, as the ending of a file.
    tongue: String,
    unit: String,
    /// The first line that can be seen, which part of it, and how far it is pushed up.
    top: (usize, usize),
    shift: f32,
    x: f32,
    /// What each line begins inside of, as far as it is known.
    inside: Vec<Inside>,
    kept: u64,
    /// Somebody else has changed the file.
    other: bool,
    read: bool,
    read_y: f32,
    laid: RefCell<(u64, f32, Vec<Laid>)>,
}
impl Leaf {
    fn new(id: u64, text: &str) -> Leaf {
        let doc = Doc::new(text);
        let unit = doc.unit().unwrap_or("    ".into());
        Leaf {
            id,
            path: None,
            doc,
            code: Code::Utf8,
            crlf: true,
            stamp: 0,
            tongue: String::new(),
            unit,
            top: (0, 0),
            shift: 0.0,
            x: 0.0,
            inside: vec![],
            kept: 0,
            other: false,
            read: false,
            read_y: 0.0,
            laid: RefCell::new((u64::MAX, 0.0, vec![])),
        }
    }
    fn name(&self) -> String {
        if let Some(p) = &self.path {
            return last(p).into();
        }
        // The first words of what has no name yet.
        let s: String = (0..self.doc.len().min(20)).map(|i| self.doc.line(i).trim().trim_start_matches(['#', ' '])).find(|l| !l.is_empty()).unwrap_or("").chars().take(30).collect();
        if s.is_empty() {
            tr("Untitled").into()
        } else {
            s
        }
    }
    fn is_code(&self) -> bool {
        !matches!(self.tongue.as_str(), "" | "txt" | "md" | "markdown" | "log" | "csv")
    }
    fn is_md(&self) -> bool {
        matches!(self.tongue.as_str(), "md" | "markdown")
    }
    fn grid(&self, cols: usize) -> Grid {
        Grid { cols, tab: if self.unit == "\t" { 4 } else { self.unit.len().max(1) } }
    }
    fn mark(&self) -> &'static str {
        match self.tongue.as_str() {
            "py" | "sh" | "rb" | "ps1" | "psm1" | "toml" | "yaml" | "yml" | "conf" | "r" | "pl" | "gitignore" | "env" => "#",
            "sql" | "lua" | "hs" => "--",
            "ini" | "reg" => ";",
            "bat" | "cmd" => "REM",
            _ if self.is_code() && !matches!(self.tongue.as_str(), "html" | "xml" | "svg" | "json" | "css") => "//",
            _ => "",
        }
    }
    /// The coloured parts of a line.
    fn tints(&mut self, y: usize) -> Vec<(Range<usize>, Tint)> {
        if self.is_md() {
            let l = self.doc.line(y);
            let s = l.trim_start();
            if s.starts_with('#') || s.starts_with("```") {
                return vec![(0..l.len(), Tint::Word)];
            }
            if s.starts_with('>') {
                return vec![(0..l.len(), Tint::Comment)];
            }
            // What stands between two signs for code.
            let v: Vec<usize> = l.match_indices('`').map(|m| m.0).take(200).collect();
            return v.chunks_exact(2).map(|c| (c[0]..c[1] + 1, Tint::String)).collect();
        }
        if !self.is_code() {
            return vec![];
        }
        let t = Tongue::of(&self.tongue);
        self.inside.truncate(self.doc.touched.saturating_add(1));
        self.doc.touched = usize::MAX;
        if self.inside.is_empty() {
            self.inside.push(Inside::Nothing);
        }
        // Far down in a large file a guess is good enough.
        if y > self.inside.len() + 40_000 {
            self.inside.resize(y - 2_000, Inside::Nothing);
        }
        while self.inside.len() <= y {
            let i = self.inside.len() - 1;
            let mut s = self.inside[i];
            if self.doc.line(i).len() < 20_000 {
                colouring::line(self.doc.line(i), t, &mut s);
            }
            self.inside.push(s);
        }
        let l = self.doc.line(y);
        if l.len() > 20_000 {
            return vec![];
        }
        colouring::line(l, t, &mut self.inside[y].clone())
    }
}
const TONGUES: &[(&str, &str)] = &[
    ("txt", "Text"),
    ("md", "Markdown"),
    ("json", "JSON"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("js", "JavaScript"),
    ("ts", "TypeScript"),
    ("py", "Python"),
    ("rs", "Rust"),
    ("c", "C"),
    ("cpp", "C++"),
    ("cs", "C#"),
    ("java", "Java"),
    ("go", "Go"),
    ("php", "PHP"),
    ("sql", "SQL"),
    ("sh", "Shell"),
    ("ps1", "PowerShell"),
    ("bat", "Batch"),
    ("toml", "TOML"),
    ("yaml", "YAML"),
    ("ini", "INI"),
    ("xml", "XML"),
    ("lua", "Lua"),
];
fn tongue_name(t: &str) -> String {
    match TONGUES.iter().find(|x| {
        x.0 == t
            || x.0 == "yaml" && t == "yml"
            || x.0 == "js" && matches!(t, "jsx" | "mjs" | "cjs")
            || x.0 == "ts" && t == "tsx"
            || x.0 == "cpp" && matches!(t, "h" | "hpp" | "cc")
            || x.0 == "html" && t == "htm"
            || x.0 == "bat" && t == "cmd"
            || x.0 == "md" && t == "markdown"
    }) {
        Some(("txt", _)) => tr("Text").into(),
        Some(x) => x.1.into(),
        None if t.is_empty() => tr("Text").into(),
        None => t.to_uppercase(),
    }
}
/// What is painted in one row: the line, and from where to where.
#[derive(Clone, Copy)]
struct Seen {
    line: usize,
    from: usize,
    to: usize,
    y: f32,
}
struct Found {
    all: Vec<(At, At)>,
    now: usize,
    turn: u64,
    swap: bool,
    exact: bool,
    whole: bool,
}
enum Panel {
    /// This tab is not saved.
    Shut(u64),
    Line,
    Tune,
    /// Its letters do not fit into the old code.
    Lost,
}
enum Pull {
    /// By letters, words or lines.
    Choose(u8, At, At),
    Bar(f32),
}
enum Job {
    Write(PathBuf, String),
    Gone(PathBuf),
    Session(String),
    Done(Sender<()>),
}
pub struct Text {
    k: Kept,
    pages: Vec<Leaf>,
    here: usize,
    cells: Cells,
    fonts: Vec<String>,
    layer: Layer,
    caret: Caret,
    caret_at: Option<Rect>,
    dirty: bool,
    seen: Vec<Seen>,
    found: Option<Found>,
    panel: Option<Panel>,
    pull: Option<Pull>,
    clicks: (Instant, (f32, f32), u8),
    pointer: (f32, f32),
    /// Rows it still has to glide.
    roll: f32,
    glided: Instant,
    keeper: Sender<Job>,
    /// What stood in the bar and below when they were painted.
    said: String,
    wide: f32,
}

impl Text {
    fn leaf(&self) -> &Leaf {
        &self.pages[self.here]
    }
    fn leaf_mut(&mut self) -> &mut Leaf {
        &mut self.pages[self.here]
    }
    fn id(&self) -> u64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        now.max(self.pages.iter().map(|p| p.id + 1).max().unwrap_or(0))
    }
    /// Remember how everything is, and what is not saved.
    fn keep(&mut self) {
        for p in &mut self.pages {
            if p.kept != p.doc.turn {
                p.kept = p.doc.turn;
                let _ = self.keeper.send(if p.doc.dirty() { Job::Write(draft(p.id), p.doc.text("\n")) } else { Job::Gone(draft(p.id)) });
            }
        }
        self.k.pages = self
            .pages
            .iter()
            .filter(|p| p.path.is_some() || !p.doc.is_empty())
            .map(|p| Old { id: p.id, path: p.path.clone(), draft: p.doc.dirty(), code: p.code, crlf: p.crlf, stamp: p.stamp, at: p.doc.main().at, top: p.top.0, tongue: p.tongue.clone() })
            .collect();
        self.k.here = self.here;
        let _ = self.keeper.send(Job::Session(serde_json::to_string(&self.k).unwrap_or_default()));
    }
    fn add(&mut self, f: &mut Face, l: Leaf) {
        // An empty page without a name makes room.
        if let Some(p) = self.pages.get(self.here).filter(|p| p.path.is_none() && p.doc.is_empty() && !p.doc.dirty()) {
            let _ = p;
            self.pages[self.here] = l;
        } else {
            self.pages.push(l);
            self.here = self.pages.len() - 1;
        }
        self.go(f, self.here);
    }
    fn blank(&mut self, f: &mut Face) {
        let l = Leaf::new(self.id(), "");
        self.pages.push(l);
        self.go(f, self.pages.len() - 1);
    }
    fn go(&mut self, f: &mut Face, i: usize) {
        self.here = i.min(self.pages.len() - 1);
        f.no_focus();
        (self.dirty, f.fresh, self.roll) = (true, true, 0.0);
        if self.found.is_some() {
            self.look(f, false);
        }
        f.timer(KEEP, Some(800));
    }
    fn load(&mut self, f: &mut Face, path: &str) -> bool {
        if let Some(i) = self.pages.iter().position(|p| p.path.as_deref().is_some_and(|q| same(q, path))) {
            self.go(f, i);
            return true;
        }
        let start = Instant::now();
        let Some((text, code, crlf)) = self.bytes(f, path, None) else { return false };
        let mut l = Leaf::new(self.id(), &text);
        (l.code, l.crlf, l.stamp) = (code, crlf, stamp(path));
        l.tongue = listing::extension(path);
        l.path = Some(path.into());
        self.k.recent.retain(|r| !same(r, path));
        self.k.recent.insert(0, path.into());
        self.k.recent.truncate(20);
        if std::env::var_os("RANCOR_TEST").is_some() {
            println!("read in {:?}", start.elapsed());
        }
        self.add(f, l);
        true
    }
    /// The text of a file, how it is written, and whether its lines end as Windows wants them.
    fn bytes(&self, f: &mut Face, path: &str, code: Option<Code>) -> Option<(String, Code, bool)> {
        let big = std::fs::metadata(path).map_or(0, |m| m.len()) > 300_000_000;
        let b = if big { None } else { std::fs::read(path).ok() };
        let Some(b) = b else {
            f.say(if big { tr("This file is too large") } else { tr("The file could not be opened") });
            return None;
        };
        let Some(code) = code.or_else(|| Code::guess(&b)) else {
            f.say(tr("This is not a text"));
            return None;
        };
        let s = code.read(&b, util::old_text);
        let n = s.bytes().take(200_000).filter(|b| *b == b'\n').count();
        let crlf = if n == 0 { true } else { s.as_bytes().windows(2).take(200_000).filter(|w| *w == b"\r\n").count() * 2 > n };
        Some((s, code, crlf))
    }
    fn write(&mut self, e: &mut Env, f: &mut Face, i: usize, to: Option<String>) -> bool {
        let p = &mut self.pages[i];
        let Some(path) = to.clone().or(p.path.clone()) else { return false };
        let s = p.doc.text(if p.crlf { "\r\n" } else { "\n" });
        let Some(b) = p.code.write(&s, util::to_old) else {
            self.panel = Some(Panel::Lost);
            f.fresh = true;
            return false;
        };
        if let Err(e) = util::write_over(Path::new(&path), &b) {
            f.say(if e.kind() == std::io::ErrorKind::PermissionDenied { tr("Windows does not allow writing there").to_string() } else { format!("{} {e}", tr("It could not be saved.")) });
            return false;
        }
        p.doc.set_saved(true);
        (p.stamp, p.other) = (stamp(&path), false);
        if to.is_some() {
            p.tongue = listing::extension(&path);
            p.inside.clear();
            p.path = Some(path.clone());
            self.k.recent.retain(|r| !same(r, &path));
            self.k.recent.insert(0, path);
            self.k.recent.truncate(20);
        }
        p.kept = u64::MAX;
        self.keep();
        (self.dirty, f.fresh) = (true, true);
        let _ = e;
        true
    }
    /// Ask where it goes, and close it afterwards if that was the reason.
    fn save_as(&mut self, e: &Env, f: &Face, i: usize, shut: bool) {
        let p = &self.pages[i];
        let (id, h, link) = (p.id, f.h(), e.link.clone());
        let mut name: String = p.name().chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
        if p.path.is_none() {
            name = format!("{}.{}", name.trim(), if p.tongue.is_empty() { "txt" } else { &p.tongue });
        }
        let folder = p.path.as_deref().and_then(|p| Path::new(p).parent()).map(|p| p.to_string_lossy().into_owned());
        let folder = folder.or_else(|| rancor_platform::folder::known(rancor_platform::folder::Known::Documents)).unwrap_or_default();
        util::thread("save", move || {
            let to = crate::pick::put(&name, &folder);
            tell::<Text>(&link, h, move |b, e, f| {
                crate::win::focus(f.h());
                let Some((to, i)) = to.zip(b.pages.iter().position(|p| p.id == id)) else { return };
                if b.write(e, f, i, Some(to)) && shut {
                    b.drop_page(e, f, i);
                }
            });
        });
    }
    fn drop_page(&mut self, e: &mut Env, f: &mut Face, i: usize) {
        let p = self.pages.remove(i);
        let _ = self.keeper.send(Job::Gone(draft(p.id)));
        if i < self.here {
            self.here -= 1;
        }
        self.panel = None;
        if self.pages.is_empty() {
            self.pages.push(Leaf::new(self.id(), ""));
            self.keep();
            e.link.event(f.h(), Ev::Close);
        }
        self.go(f, self.here);
    }
    /// Has somebody else changed the files?
    fn check(&mut self, f: &mut Face) {
        for i in 0..self.pages.len() {
            let p = &self.pages[i];
            let Some(path) = p.path.clone() else { continue };
            let now = stamp(&path);
            if now == p.stamp || now == 0 {
                continue;
            }
            if p.doc.dirty() {
                self.pages[i].other = true;
                f.fresh = true;
            } else {
                self.reload(f, i, None);
            }
            self.pages[i].stamp = now;
        }
    }
    fn reload(&mut self, f: &mut Face, i: usize, code: Option<Code>) {
        let Some(path) = self.pages[i].path.clone() else { return };
        let code = code.or(Some(self.pages[i].code).filter(|c| *c == Code::Old));
        let Some((s, code, crlf)) = self.bytes(f, &path, code) else { return };
        let p = &mut self.pages[i];
        // It can be undone, like everything else.
        p.doc.replace_all(&s);
        p.doc.set_saved(true);
        (p.code, p.crlf, p.other, p.stamp) = (code, crlf, false, stamp(&path));
        p.top.0 = p.top.0.min(p.doc.len() - 1);
        p.top.1 = 0;
        (self.dirty, f.fresh) = (true, true);
    }

    // Where everything is.

    /// The part of the window with the text, the width of the numbers beside it, and how many columns fit.
    fn room(&self, f: &Face) -> (Rect, f32, usize) {
        let r = f.room();
        let mut r = rect(r.x, r.y, r.w, r.h - FOOT);
        if self.leaf().read {
            r.w = if r.w > 860.0 { (r.w * 0.5).round() } else { 0.0 };
        }
        let side = if self.k.numbers { (self.leaf().doc.len().ilog10().max(2) + 1) as f32 * self.cells.w + 26.0 } else { 16.0 };
        let cols = ((r.w - side - 22.0) / self.cells.w).floor().max(8.0) as usize;
        (r, side, cols)
    }
    /// What stands below on the left, as it changes with every key.
    fn place(&self) -> String {
        let d = &self.leaf().doc;
        let s = d.main();
        if d.sel.len() > 1 {
            return tr("{} places").replace("{}", &d.sel.len().to_string());
        }
        if !s.empty() {
            let (a, b) = s.span();
            let n = if b.0 - a.0 > 20_000 { String::new() } else { format!("{} {}", d.slice(a, b).chars().count(), tr("signs chosen")) };
            return if a.0 == b.0 { n } else { format!("{} {}  {n}", b.0 - a.0 + 1, tr("lines")) };
        }
        let col = d.line(s.at.0)[..s.at.1].chars().count() + 1;
        tr("Line {}, column {}").replacen("{}", &(s.at.0 + 1).to_string(), 1).replacen("{}", &col.to_string(), 1)
    }
    fn grid(&self, f: &Face) -> Grid {
        self.leaf().grid(if self.k.wrap { self.room(f).2 } else { 0 })
    }
    fn parts(&self, g: Grid, y: usize) -> usize {
        g.parts(self.leaf().doc.line(y)).len()
    }
    /// So many rows on from a place, or as many as there are. Answers how many it were.
    fn walk(&self, g: Grid, mut at: (usize, usize), rows: i64) -> ((usize, usize), i64) {
        let mut n = 0;
        while n != rows {
            if rows > 0 {
                if at.1 + 1 < self.parts(g, at.0) {
                    at.1 += 1;
                } else if at.0 + 1 < self.leaf().doc.len() {
                    at = (at.0 + 1, 0);
                } else {
                    break;
                }
                n += 1;
            } else {
                if at.1 > 0 {
                    at.1 -= 1;
                } else if at.0 > 0 {
                    at.0 -= 1;
                    at.1 = self.parts(g, at.0) - 1;
                } else {
                    break;
                }
                n -= 1;
            }
        }
        (at, n)
    }
    /// The lowest place the page can begin at: some rows can still be seen.
    fn floor(&self, f: &Face, g: Grid) -> (usize, usize) {
        let rows = (self.room(f).0.h / self.cells.h) as i64;
        let y = self.leaf().doc.len() - 1;
        let last = (y, self.parts(g, y) - 1);
        self.walk(g, last, -(rows - 4).max(0)).0
    }
    fn scroll(&mut self, f: &Face, px: f32) {
        let g = self.grid(f);
        let h = self.cells.h;
        let floor = self.floor(f, g);
        let all = self.leaf().shift + px;
        let rows = (all / h).floor();
        let (at, n) = self.walk(g, self.leaf().top, rows as i64);
        let p = self.leaf_mut();
        (p.top, p.shift) = (at, if n == rows as i64 { all - rows * h } else { 0.0 });
        if at >= floor {
            (p.top, p.shift) = (floor, 0.0);
        }
        self.dirty = true;
    }
    fn glide(&mut self, f: &Face, px: f32) {
        self.roll += px;
        self.glided = Instant::now();
        f.timer(GLIDE, Some(8));
    }
    /// Where a place is on the page: its line, part and column.
    fn cell(&self, g: Grid, at: At) -> ((usize, usize), usize) {
        let l = self.leaf().doc.line(at.0);
        let parts = g.parts(l);
        let p = parts.partition_point(|b| *b <= at.1) - 1;
        ((at.0, p), g.col(&l[parts[p]..], at.1 - parts[p]))
    }
    /// The page moves so that the last place can be seen.
    fn show(&mut self, f: &Face) {
        let g = self.grid(f);
        let (r, side, _) = self.room(f);
        let rows = (r.h / self.cells.h) as i64;
        let ((y, part), col) = self.cell(g, self.leaf().doc.main().at);
        let to = (y, part);
        let top = self.leaf().top;
        self.roll = 0.0;
        if to < top || to == top && self.leaf().shift > 0.5 {
            let near = top.0 - y < 60;
            let at = self.walk(g, to, if near { 0 } else { -rows / 2 }).0;
            let p = self.leaf_mut();
            (p.top, p.shift) = (at, 0.0);
        } else {
            let last = if y - top.0 > rows as usize + 60 { None } else { Some(self.walk(g, top, rows - 1).0) };
            if last.is_none_or(|l| to > l) {
                let far = last.is_none_or(|l| y - l.0 > 40);
                let at = self.walk(g, to, if far { -rows / 2 } else { 2 - rows }).0;
                let p = self.leaf_mut();
                (p.top, p.shift) = (at.max(p.top), 0.0);
            }
        }
        if !self.k.wrap {
            let (x, w) = (col as f32 * self.cells.w, r.w - side - 24.0);
            let p = self.leaf_mut();
            if x < p.x + 20.0 {
                p.x = (x - 60.0).max(0.0);
            } else if x > p.x + w - 20.0 {
                p.x = x - w + 80.0;
            }
        } else {
            self.leaf_mut().x = 0.0;
        }
        self.dirty = true;
    }
    fn at(&self, f: &Face, (x, y): (f32, f32)) -> At {
        let (r, side, _) = self.room(f);
        let g = self.grid(f);
        let p = self.leaf();
        let row = ((y - r.y + p.shift) / self.cells.h).floor();
        let Some(s) = self.seen.get(row.max(0.0) as usize).or(self.seen.last()) else { return p.doc.end() };
        if row > (s.y - r.y + p.shift) / self.cells.h + 0.5 && s.line + 1 == p.doc.len() {
            return p.doc.end();
        }
        let l = p.doc.line(s.line);
        let mut b = s.from + g.byte(&l[s.from..s.to], (x - r.x - side + p.x) / self.cells.w);
        if b == s.to && s.to < l.len() {
            b = l[..s.to].char_indices().next_back().map_or(s.to, |c| c.0).max(s.from);
        }
        (s.line, b)
    }
    fn changed(&mut self, f: &mut Face) {
        self.show(f);
        f.timer(KEEP, Some(700));
        self.status(f);
        if self.found.is_some() {
            self.look(f, false);
        }
    }
    /// The words below and in the bar are painted again if they are others now.
    fn status(&mut self, f: &mut Face) {
        let s = format!("{} {} {}", self.leaf().doc.dirty(), self.leaf().name(), self.pages.len());
        if s != self.said {
            self.said = s;
            f.fresh = true;
        }
    }
    fn letters(&mut self, e: &Env, f: &Face) {
        if let Ok(c) = Cells::new(&e.gfx.shared, &self.k.font, self.k.size, 400, 1.12, f.s.scale) {
            f.pace.set(Some(c.h / 40.0));
            self.cells = c;
        }
        self.dirty = true;
    }
    fn zoom(&mut self, e: &Env, f: &mut Face, by: i32) {
        self.k.size = if by == 0 { Kept::default().size } else { (self.k.size + by as f32).clamp(8.0, 40.0) };
        self.letters(e, f);
        f.fresh = true;
    }

    // Finding.

    fn look(&mut self, f: &mut Face, fresh: bool) {
        let what = f.text(FIND).to_string();
        let Some(v) = &mut self.found else { return };
        let p = &self.pages[self.here];
        v.all = p.doc.find(&what, v.exact, v.whole);
        v.turn = p.doc.turn;
        let from = p.doc.main().span().0;
        v.now = v.all.partition_point(|a| a.0 < from).min(v.all.len().saturating_sub(1));
        (self.dirty, f.fresh) = (true, true);
        if fresh {
            self.show_found(f);
        }
    }
    fn show_found(&mut self, f: &mut Face) {
        let Some(&(a, b)) = self.found.as_ref().and_then(|v| v.all.get(v.now)) else { return };
        self.leaf_mut().doc.set(a, b);
        self.show(f);
        f.fresh = true;
    }
    fn copy(&mut self, f: &Face, cut: bool) {
        let p = &mut self.pages[self.here];
        let s = p.doc.chosen();
        if s.is_empty() {
            // Nothing is chosen: the whole line.
            let l = p.doc.line(p.doc.main().at.0).to_string();
            clipboard::write(f.h(), &Clip::Text(format!("{l}\r\n")));
            if cut {
                p.doc.drop_lines();
            }
            return;
        }
        clipboard::write(f.h(), &Clip::Text(s.replace('\n', "\r\n")));
        if cut {
            p.doc.insert("");
        }
    }
    fn craft(&mut self, f: &mut Face, c: Craft) {
        let p = &mut self.pages[self.here];
        if p.doc.main().empty() {
            p.doc.all();
        }
        let failed = std::cell::Cell::new(false);
        p.doc.each(|s| match c {
            Craft::Upper => s.to_uppercase(),
            Craft::Lower => s.to_lowercase(),
            Craft::Title => {
                let mut start = true;
                s.chars()
                    .flat_map(|c| {
                        let v: Vec<char> = if start { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
                        start = !(c.is_alphanumeric() || c == '\'' || c == '’');
                        v
                    })
                    .collect()
            }
            Craft::Sort | Craft::Once => {
                let end = s.ends_with('\n');
                let mut v: Vec<&str> = s.strip_suffix('\n').unwrap_or(s).split('\n').collect();
                if c == Craft::Sort {
                    v.order_key(|l| l.to_lowercase());
                } else {
                    let mut seen = std::collections::HashSet::new();
                    v.retain(|l| seen.insert(*l));
                }
                format!("{}{}", v.join("\n"), if end { "\n" } else { "" })
            }
            Craft::Trim => s.split('\n').map(|l| l.trim_end()).collect::<Vec<_>>().join("\n"),
            Craft::Tidy => json::tidy(s).unwrap_or_else(|| {
                failed.set(true);
                s.into()
            }),
        });
        if failed.get() {
            f.say(tr("This is not JSON"));
        }
        self.changed(f);
    }

    // Painting.

    fn draw(&mut self, p: &mut Painter, e: &Env, f: &Face, off: f32) -> Option<Rect> {
        let c = e.pal;
        let spot = self.draw_text(p, e, f, off);
        let all = f.room();
        let y = all.bottom() - FOOT + off;
        p.fill(rect(all.x, y, all.w, FOOT), 0.0, c.sheet(rgb(0x232327), rgb(0xf3f3f5)));
        p.fill(rect(all.x, y, all.w, 1.0), 0.0, c.line);
        p.text(&self.place(), rect(all.x + 16.0, y + 1.0, 260.0, FOOT - 1.0), style(12.0, 450, c.dim, Align::Left));
        spot
    }
    fn draw_text(&mut self, p: &mut Painter, e: &Env, f: &Face, off: f32) -> Option<Rect> {
        let c = e.pal;
        let (r, side, _) = self.room(f);
        let r = r.offset(0.0, off);
        let g = self.grid(f);
        let k = f.s.scale;
        let snap = |v: f32| (v * k).round() / k;
        let (cw, ch) = (self.cells.w, self.cells.h);
        self.draw_read(p, e, f, off);
        if r.w <= 0.0 {
            self.seen.clear();
            return None;
        }
        let Text { pages, here, cells, seen, found, k: own, .. } = self;
        let l = &mut pages[*here];
        seen.clear();
        let x0 = snap(r.x + side - l.x);
        let text = rect(r.x + side - 4.0, r.y, r.w - side + 4.0, r.h);
        let sels: Vec<(At, At)> = l.doc.sel.iter().map(|s| s.span()).filter(|s| s.0 != s.1).collect();
        let main = l.doc.main();
        let pair = (f.active && main.empty()).then(|| l.doc.bracket(main.at)).flatten();
        let glow = c.accent.alpha(if f.active {
            if c.dark {
                0.42
            } else {
                0.26
            }
        } else {
            0.16
        });
        let (mut y, mut part) = (l.top.0, l.top.1);
        let mut py = r.y - l.shift;
        let mut spot = None;
        while y < l.doc.len() && py < r.bottom() {
            let tints = l.tints(y);
            let line = l.doc.line(y);
            let parts = g.parts(line);
            for q in part..parts.len() {
                if py >= r.bottom() {
                    break;
                }
                let (from, to) = (parts[q], parts.get(q + 1).copied().unwrap_or(line.len()));
                let ry = snap(py);
                seen.push(Seen { line: y, from, to, y: ry - off });
                py += ch;
                let s = &line[from..to];
                let col = |b: usize| g.col(s, b.clamp(from, to) - from);
                // The line that is written in.
                if main.at.0 == y && main.empty() && f.active {
                    p.fill(rect(r.x, ry, r.w, ch), 0.0, c.text.alpha(0.045));
                }
                if own.numbers && q == 0 {
                    let n = (y + 1).to_string();
                    let v: Vec<char> = n.chars().collect();
                    cells.draw(p, &v, snap(r.x + side - 16.0 - v.len() as f32 * cw), ry, if main.at.0 == y { c.dim } else { c.faint }, false, false);
                }
                let inner = |p: &mut Painter| {
                    let at = |b: usize| x0 + col(b) as f32 * cw;
                    for (a, b) in sels.iter().filter(|s| s.0 .0 <= y && s.1 .0 >= y) {
                        let a = if a.0 == y { a.1 } else { 0 };
                        let whole = b.0 > y;
                        let b = if whole { line.len() } else { b.1 };
                        if a <= to && b >= from && (a < to || whole && q + 1 == parts.len()) {
                            // A line end that is chosen shows as half a letter.
                            let more = if whole && q + 1 == parts.len() { cw * 0.6 } else { 0.0 };
                            p.fill(rect(at(a), ry, at(b) - at(a) + more, ch), 0.0, glow);
                        }
                    }
                    if let Some(v) = found.as_ref() {
                        let n = v.all.partition_point(|a| a.0 .0 < y);
                        for (i, (a, b)) in v.all.iter().enumerate().skip(n).take_while(|a| a.1 .0 .0 == y) {
                            if a.1 < to && b.1 > from {
                                let w = rect(at(a.1), ry, at(b.1) - at(a.1), ch);
                                p.fill(w, 3.0, rgb(0xffc53d).alpha(if i == v.now { 0.65 } else { 0.28 }));
                            }
                        }
                    }
                    if let Some((a, b)) = pair {
                        for m in [a, b].into_iter().filter(|m| m.0 == y && m.1 >= from && m.1 < to) {
                            p.stroke(rect(at(m.1), ry, cw, ch).inset(0.5, 0.5), 2.0, 1.0, c.dim);
                        }
                    }
                    let wide = |c: char, n: usize| g.width(c, n);
                    // The letters, piece by piece; far to the right of a long line none of them is seen.
                    let (mut b, mut n) = (from, 0);
                    let mut put = |p: &mut Painter, t: &str, k: Color| n = cells.write(p, t, (x0, ry), n, wide, f.s.scale, k, false, false);
                    if to - from > 4000 {
                        let first = from + g.byte(s, (text.x - x0) / cw - 2.0);
                        let last = from + g.byte(s, (text.right() - x0) / cw + 2.0);
                        n = g.col(s, first - from);
                        cells.write(p, &line[first..last], (x0, ry), n, wide, f.s.scale, c.text, false, false);
                        return;
                    }
                    for (t, i) in &tints {
                        let (a, z) = (t.start.clamp(b, to), t.end.clamp(b, to));
                        put(p, &line[b..a], c.text);
                        put(p, &line[a..z], tint(*i, &c));
                        b = z;
                    }
                    put(p, &line[b..to], c.text);
                };
                p.clip(text);
                inner(p);
                p.unclip();
                let here = |a: At| a.0 == y && a.1 >= from && (a.1 < to || q + 1 == parts.len());
                for s in &l.doc.sel {
                    if here(s.at) {
                        let b = rect(snap(x0 + col(s.at.1) as f32 * cw), ry + 1.0, (own.size / 9.0).max(1.0), ch - 2.0);
                        if b.x < text.x - 1.0 || b.x > text.right() {
                        } else if s.at == main.at {
                            spot = Some(b);
                        } else {
                            p.fill(b, 0.0, c.accent);
                        }
                    }
                }
            }
            (y, part) = (y + 1, 0);
        }
        // How far down this is.
        if let Some(b) = self.bar(f, r) {
            p.fill(b, 2.5, c.text.alpha(if matches!(self.pull, Some(Pull::Bar(_))) { 0.4 } else { 0.2 }));
        }
        spot
    }
    fn bar(&self, f: &Face, r: Rect) -> Option<Rect> {
        let n = self.leaf().doc.len() as f32;
        let rows = r.h / self.cells.h;
        if n < rows - 3.0 && self.leaf().top == (0, 0) && !self.k.wrap
            || self.seen.is_empty()
            || self.leaf().top == (0, 0) && self.seen.last().is_some_and(|s| s.line + 1 == self.leaf().doc.len() && s.y + self.cells.h < f.room().bottom() - FOOT)
        {
            return None;
        }
        let h = ((r.h - 8.0) * rows / (n + rows)).max(28.0);
        let most = (self.floor(f, self.grid(f)).0 as f32).max(1.0);
        Some(rect(r.right() - 9.0, r.y + 4.0 + (r.h - 8.0 - h) * (self.leaf().top.0 as f32 / most).min(1.0), 5.0, h))
    }
    /// The page as it is read, beside the text or in its place.
    fn draw_read(&self, p: &mut Painter, e: &Env, f: &Face, off: f32) {
        let l = self.leaf();
        if !l.read {
            return;
        }
        let all = f.room();
        let left = self.room(f).0.w;
        let r = rect(all.x + left, all.y + off, all.w - left, all.h - FOOT);
        let mut laid = l.laid.borrow_mut();
        if (laid.0, laid.1) != (l.doc.turn, r.w) {
            *laid = (l.doc.turn, r.w, lay(&e.gfx.shared, &markdown::parse(&l.doc.text("\n")), r.w));
        }
        if left > 0.0 {
            p.fill(rect(r.x, r.y, 1.0, r.h), 0.0, e.pal.line);
        }
        let y = l.read_y;
        p.clip(r);
        p.inner(rect(r.x, r.y - y, r.w, 1e6), |p| {
            for b in laid.2.iter().filter(|b| b.r.bottom() > y && b.r.y < y + r.h) {
                draw_block(p, &e.pal, b);
            }
        });
        p.unclip();
    }
    fn read_high(&self) -> f32 {
        self.leaf().laid.borrow().2.last().map_or(0.0, |b| b.r.bottom() + 60.0)
    }
    fn menu(&self) -> Vec<Entry<Act>> {
        let p = self.leaf();
        let can = p.doc.can();
        let mut v = vec![];
        if !p.doc.main().empty() {
            v.push(entry(g::CUT, tr("Cut"), "Ctrl+X", Cut));
            v.push(entry(g::COPY, tr("Copy"), "Ctrl+C", Copy));
        }
        v.push(entry(g::PASTE, tr("Paste"), "Ctrl+V", Paste));
        v.push(entry(g::ALL, tr("Select all"), "Ctrl+A", All));
        v.push(Entry::Line);
        if can.0 {
            v.push(entry(g::UNDO, tr("Undo"), "Ctrl+Z", Undo));
        }
        if can.1 {
            v.push(entry(g::REDO, tr("Redo"), "Ctrl+Y", Redo));
        }
        let craft = [
            (tr("CAPITAL LETTERS"), Craft::Upper),
            (tr("small letters"), Craft::Lower),
            (tr("Every Word Capital"), Craft::Title),
            (tr("Sort lines"), Craft::Sort),
            (tr("Each line only once"), Craft::Once),
            (tr("No spaces at line ends"), Craft::Trim),
            (tr("Tidy JSON"), Craft::Tidy),
        ];
        v.push(sub(g::BRUSH, tr("Change"), craft.map(|(n, c)| tick(false, n, Craft(c))).into()));
        v.push(Entry::Line);
        v.push(entry(g::SEARCH, tr("Find"), "Ctrl+F", Find));
        v.push(entry(g::REFRESH, tr("Replace"), "Ctrl+H", Swap));
        if p.path.is_some() {
            v.push(Entry::Line);
            v.push(entry(g::FOLDER, tr("Show in Files"), "", Show));
        }
        v
    }
    fn key_down(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY) -> Result<bool> {
        let (ctrl, shift, alt) = (held(VK_CONTROL) && !held(VK_RMENU), held(VK_SHIFT), held(VK_MENU) && !held(VK_CONTROL));
        let g = self.grid(f);
        let rows = (self.room(f).0.h / self.cells.h) as usize;
        let code = self.k.help && self.leaf().is_code();
        let own = match k {
            VK_S if ctrl && shift => Some(SaveAs),
            VK_S if ctrl => Some(Save),
            VK_O if ctrl => Some(Choose),
            VK_N if ctrl && shift => Some(Window),
            VK_N | VK_T if ctrl => Some(New),
            VK_W if ctrl => Some(Shut(self.leaf().id)),
            VK_F if ctrl => Some(Find),
            VK_H if ctrl => Some(Swap),
            VK_G if ctrl => Some(Line),
            VK_F3 => Some(Next(!shift)),
            VK_P if ctrl && shift && self.leaf().is_md() => Some(Read),
            VK_OEM_COMMA if ctrl => Some(Tune),
            VK_C | VK_INSERT if ctrl => Some(Copy),
            VK_X if ctrl => Some(Cut),
            VK_V if ctrl => Some(Paste),
            VK_INSERT if shift => Some(Paste),
            VK_Z if ctrl && shift => Some(Redo),
            VK_Z if ctrl => Some(Undo),
            VK_Y if ctrl => Some(Redo),
            VK_A if ctrl => Some(All),
            _ => None,
        };
        if let Some(a) = own {
            self.act(e, f, a)?;
            return Ok(true);
        }
        let p = &mut self.pages[self.here];
        let unit = p.unit.clone();
        let turn = p.doc.turn;
        match k {
            VK_TAB if ctrl => {
                let n = self.pages.len();
                self.go(f, (self.here + if shift { n - 1 } else { 1 }) % n);
                return Ok(true);
            }
            VK_LEFT => p.doc.go(if ctrl { Go::WordLeft } else { Go::Left }, shift, g),
            VK_RIGHT => p.doc.go(if ctrl { Go::WordRight } else { Go::Right }, shift, g),
            VK_UP | VK_DOWN if alt && shift => {
                p.doc.twice();
                if k == VK_UP {
                    p.doc.go(Go::Up(1), false, g);
                }
            }
            VK_UP | VK_DOWN if alt => p.doc.carry(k == VK_UP),
            VK_UP | VK_DOWN if ctrl && shift => {
                // One more place above or below.
                let s = if k == VK_UP { p.doc.sel.iter().map(|s| s.at).min() } else { p.doc.sel.iter().map(|s| s.at).max() }.unwrap();
                let y = if k == VK_UP { s.0.checked_sub(1) } else { Some(s.0 + 1).filter(|y| *y < p.doc.len()) };
                if let Some(y) = y {
                    let at = (y, g.byte(p.doc.line(y), g.col(p.doc.line(s.0), s.1) as f32));
                    p.doc.also(at, at);
                }
            }
            VK_UP | VK_DOWN if ctrl => {
                self.scroll(f, if k == VK_UP { -self.cells.h } else { self.cells.h });
                return Ok(true);
            }
            VK_UP => p.doc.go(Go::Up(1), shift, g),
            VK_DOWN => p.doc.go(Go::Down(1), shift, g),
            VK_PRIOR => p.doc.go(Go::Up(rows - 2), shift, g),
            VK_NEXT => p.doc.go(Go::Down(rows - 2), shift, g),
            VK_HOME => p.doc.go(if ctrl { Go::Top } else { Go::Home }, shift, g),
            VK_END => p.doc.go(if ctrl { Go::Bottom } else { Go::End }, shift, g),
            VK_BACK => p.doc.wipe(if ctrl { Go::WordLeft } else { Go::Left }, g),
            VK_DELETE if shift => self.copy(f, true),
            VK_DELETE => p.doc.wipe(if ctrl { Go::WordRight } else { Go::Right }, g),
            VK_RETURN if ctrl => p.doc.open_line(shift),
            VK_RETURN => p.doc.enter(code, &unit),
            VK_TAB if shift => p.doc.indent(true, &unit),
            VK_TAB => p.doc.tab(&unit),
            VK_D if ctrl => _ = p.doc.next_same(),
            VK_L if ctrl && shift => p.doc.every_same(),
            VK_L if ctrl => {
                let v = p.doc.picked();
                let (a, b) = (v[0].start, v.last().unwrap().end);
                p.doc.set((a, 0), if b < p.doc.len() { (b, 0) } else { p.doc.end() });
            }
            VK_K if ctrl && shift => p.doc.drop_lines(),
            VK_OEM_2 | VK_DIVIDE if ctrl => p.doc.comment(p.mark()),
            VK_OEM_4 if ctrl => p.doc.indent(true, &unit),
            VK_OEM_6 if ctrl => p.doc.indent(false, &unit),
            VK_OEM_PLUS | VK_ADD if ctrl => {
                self.zoom(e, f, 1);
                return Ok(true);
            }
            VK_OEM_MINUS | VK_SUBTRACT if ctrl => {
                self.zoom(e, f, -1);
                return Ok(true);
            }
            VK_0 if ctrl => {
                self.zoom(e, f, 0);
                return Ok(true);
            }
            VK_ESCAPE => {
                if self.found.is_some() {
                    self.act(e, f, NoFind)?;
                } else {
                    let at = p.doc.main().at;
                    p.doc.set(at, at);
                }
            }
            _ => return Ok(false),
        }
        if self.leaf().doc.turn != turn {
            self.changed(f);
        } else {
            self.show(f);
            f.timer(KEEP, Some(1500));
        }
        Ok(true)
    }
    fn mouse(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        let foot = f.s.hgt - FOOT;
        match *ev {
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                self.pointer = p;
                match self.pull {
                    Some(Pull::Choose(by, a, b)) => {
                        let at = self.at(f, p);
                        let r = self.room(f).0;
                        f.timer(PULL, (p.1 < r.y || p.1 > r.bottom()).then_some(40));
                        self.stretch(at, by, a, b);
                        return Ok(true);
                    }
                    Some(Pull::Bar(by)) => {
                        let r = self.room(f).0;
                        if let Some(b) = self.bar(f, r) {
                            let v = ((p.1 - by - r.y - 4.0) / (r.h - 8.0 - b.h).max(1.0)).clamp(0.0, 1.0);
                            let most = self.floor(f, self.grid(f));
                            let l = self.leaf_mut();
                            (l.top, l.shift) = (((most.0 as f32 * v).round() as usize, 0).min(most), 0.0);
                            self.dirty = true;
                        }
                        return Ok(true);
                    }
                    None => {}
                }
                let r = self.room(f).0;
                if !r.contains(p.0, p.1) || p.1 > foot || f.stands(p.0, p.1) {
                    return Ok(false);
                }
                f.pointer = None;
                f.no_hover(e)?;
                let side = self.room(f).1;
                win::cursor(if held(VK_CONTROL) && self.link(f, p).is_some() {
                    Cursor::Hand
                } else if p.0 < r.x + side - 6.0 || p.0 > r.right() - 13.0 {
                    Cursor::Arrow
                } else {
                    Cursor::Text
                });
                Ok(true)
            }
            Ev::Press(b, x, y, twice) => {
                let p = f.s.point(x, y);
                let (r, side, _) = self.room(f);
                if b == Button::Middle && p.1 < TOP {
                    if let Some(id) = self.pages.iter().map(|t| t.id).find(|id| f.where_is(&Tab(*id)).is_some_and(|r| r.contains(p.0, p.1))) {
                        self.act(e, f, Shut(id))?;
                    }
                    return Ok(true);
                }
                if !r.contains(p.0, p.1) || p.1 > foot || f.stands(p.0, p.1) {
                    return Ok(false);
                }
                if f.focus.is_some() {
                    f.no_focus();
                }
                if let Some(u) = self.link(f, p).filter(|_| b == Button::Left && held(VK_CONTROL)) {
                    util::open(&u);
                    return Ok(true);
                }
                if let Some(q) = self.bar(f, r).filter(|_| p.0 > r.right() - 13.0 && b == Button::Left) {
                    self.pull = Some(Pull::Bar(if q.inset(-6.0, 0.0).contains(p.0, p.1) { p.1 - q.y } else { q.h / 2.0 }));
                    capture(Some(f.h()));
                    return Ok(true);
                }
                let at = self.at(f, p);
                let near = (p.0 - self.clicks.1 .0).hypot(p.1 - self.clicks.1 .1) < 5.0 && self.clicks.0.elapsed() < Duration::from_millis(500);
                let l = &mut self.pages[self.here];
                if b == Button::Right {
                    let inside = l.doc.sel.iter().any(|s| s.span().0 <= at && at <= s.span().1 && !s.empty());
                    if !inside {
                        l.doc.set(at, at);
                    }
                    self.dirty = true;
                    let v = self.menu();
                    f.pop(e, p, false, v)?;
                    return Ok(true);
                }
                if b != Button::Left {
                    return Ok(true);
                }
                let n = if p.0 < r.x + side - 6.0 {
                    3
                } else if near {
                    self.clicks.2 % 3 + 1
                } else {
                    1 + twice as u8
                };
                self.clicks = (Instant::now(), p, n);
                let (a, z) = match n {
                    2 => l.doc.word_at(at),
                    3 => ((at.0, 0), if at.0 + 1 < l.doc.len() { (at.0 + 1, 0) } else { l.doc.end() }),
                    _ => (at, at),
                };
                if held(VK_SHIFT) {
                    let from = l.doc.main().from;
                    l.doc.pull(at);
                    self.pull = Some(Pull::Choose(1, from, from));
                } else {
                    if held(VK_MENU) {
                        l.doc.also(a, z);
                    } else {
                        l.doc.set(a, z);
                    }
                    self.pull = Some(Pull::Choose(n, a, z));
                }
                capture(Some(f.h()));
                self.dirty = true;
                f.fresh |= self.found.is_some();
                Ok(true)
            }
            Ev::Release(..) => {
                if self.pull.take().is_none() {
                    return Ok(false);
                }
                capture(None);
                f.timer(PULL, None);
                self.dirty = true;
                Ok(true)
            }
            Ev::Lost => {
                self.pull = None;
                f.timer(PULL, None);
                Ok(false)
            }
            Ev::Wheel(d, x, y) => {
                let p = f.s.point(x, y);
                if held(VK_CONTROL) {
                    self.zoom(e, f, d.signum());
                    return Ok(true);
                }
                if held(VK_SHIFT) {
                    self.side(d as f32);
                    return Ok(true);
                }
                if self.leaf().read && p.0 > self.room(f).0.right() {
                    let most = (self.read_high() - f.room().h + FOOT).max(0.0);
                    let l = self.leaf_mut();
                    l.read_y = (l.read_y - d as f32 * 0.7).clamp(0.0, most);
                    self.dirty = true;
                    return Ok(true);
                }
                let by = -d as f32 / 120.0 * self.cells.h * 3.0;
                if d.abs() >= 120 {
                    self.glide(f, by);
                } else {
                    self.scroll(f, by);
                }
                Ok(true)
            }
            Ev::Side(d) => {
                self.side(-d as f32);
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    fn side(&mut self, d: f32) {
        if !self.k.wrap {
            // Not further than the longest line that can be seen.
            let g = self.leaf().grid(0);
            let most = self.seen.iter().map(|s| g.col(self.leaf().doc.line(s.line), usize::MAX)).max().unwrap_or(0) as f32 * self.cells.w;
            let l = self.leaf_mut();
            l.x = (l.x - d * 0.7).clamp(0.0, (most - 200.0).max(0.0));
            self.dirty = true;
        }
    }
    /// The choice goes from where it began to here, by letters, words or lines.
    fn stretch(&mut self, at: At, by: u8, a: At, b: At) {
        let l = &mut self.pages[self.here];
        let (x, y) = match by {
            2 => l.doc.word_at(at),
            3 => ((at.0, 0), if at.0 + 1 < l.doc.len() { (at.0 + 1, 0) } else { l.doc.end() }),
            _ => (at, at),
        };
        let s = if x < a { Sel::new(b, x) } else { Sel::new(a, y.max(b)) };
        if let Some(m) = l.doc.sel.last_mut() {
            *m = s;
        }
        self.dirty = true;
    }
    /// The address under a point.
    fn link(&self, f: &Face, p: (f32, f32)) -> Option<String> {
        let at = self.at(f, p);
        let l = self.leaf().doc.line(at.0);
        let from = ["https://", "http://"].iter().filter_map(|k| l.match_indices(k).map(|m| m.0).take_while(|i| *i <= at.1).last()).max()?;
        let end = l[from..].find(|c: char| c.is_whitespace() || "\"'`<>|".contains(c)).map_or(l.len(), |n| from + n);
        let u = l[from..end].trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
        (from + u.len() > at.1).then(|| u.into())
    }
}

impl super::sheet::Acts for Act {}
impl Body for Text {
    type Act = Act;
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)> {
        let mut t = uia::Thing::new(f.room().scale(f.s.scale), Some(self.title()).filter(|t| !t.is_empty()).unwrap_or(tr("Text").into()), Role::Field);
        t.text = Some(self.leaf().doc.text("\n"));
        Some((uia::Group { things: vec![t], ..Default::default() }, Some(0)))
    }
    fn asked(&mut self, _: &mut Env, _: &mut Face, _: usize, _: &uia::Ask) -> bool {
        // The keys are there already.
        true
    }
    const WHICH: Which = Which::Text;
    const SIZE: (f32, f32) = (940.0, 680.0);
    const LEAST: (f32, f32) = (420.0, 260.0);
    const HAS_SIDE: bool = false;
    const BARE: bool = true;
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self> {
        win::with_alt(f.h());
        let k: Kept = store::load(&file());
        let (keeper, jobs) = channel::<Job>();
        util::thread("keep", move || {
            while let Ok(j) = jobs.recv() {
                match j {
                    Job::Write(p, s) => _ = store::write_atomic(&p, s.as_bytes()),
                    Job::Gone(p) => _ = std::fs::remove_file(p),
                    Job::Session(s) => _ = store::write_atomic(&file(), s.as_bytes()),
                    Job::Done(t) => _ = t.send(()),
                }
            }
        });
        let cells = Cells::new(&e.gfx.shared, &k.font, k.size, 400, 1.12, f.s.scale)?;
        f.pace.set(Some(cells.h / 40.0));
        let old = k.pages.clone();
        let mut me = Text {
            here: k.here,
            k,
            pages: vec![],
            cells,
            fonts: vec![],
            layer: e.gfx.layer()?,
            caret: Caret::new(&e.gfx, e.pal.accent)?,
            caret_at: None,
            dirty: true,
            seen: vec![],
            found: None,
            panel: None,
            pull: None,
            clicks: (Instant::now(), (-99.0, 0.0), 0),
            pointer: (0.0, 0.0),
            roll: 0.0,
            glided: Instant::now(),
            keeper,
            said: String::new(),
            wide: 0.0,
        };
        // A second window begins empty: the first one has everything.
        for o in old.into_iter().filter(|_| what != "new") {
            let kept = o.draft.then(|| std::fs::read_to_string(draft(o.id)).ok()).flatten();
            let on_disk = o.path.as_deref().filter(|p| Path::new(p).exists());
            let read = on_disk.filter(|_| kept.is_none()).and_then(|p| me.bytes(f, p, Some(o.code)));
            let had = kept.is_some();
            let Some(text) = kept.or(read.map(|r| r.0)) else { continue };
            let mut l = Leaf::new(o.id, &text);
            l.doc.set_saved(!had);
            l.kept = l.doc.turn;
            l.stamp = if had { o.stamp } else { on_disk.map_or(0, stamp) };
            (l.path, l.code, l.crlf, l.tongue) = (o.path, o.code, o.crlf, o.tongue);
            l.doc.set(o.at, o.at);
            l.top.0 = o.top.min(l.doc.len() - 1);
            me.pages.push(l);
        }
        if me.pages.is_empty() {
            me.pages.push(Leaf::new(me.id(), ""));
        }
        me.here = me.here.min(me.pages.len() - 1);
        me.open(e, f, what);
        me.check(f);
        Ok(me)
    }
    fn open(&mut self, _: &mut Env, f: &mut Face, what: &str) {
        if let Some((p, line)) = what.strip_prefix("at ").and_then(|s| s.split_once(' ')).and_then(|(n, p)| Some((p, n.parse::<usize>().ok()?))) {
            if self.load(f, p) {
                let at = (line.max(1) - 1, 0);
                self.leaf_mut().doc.set(at, at);
                self.show(f);
            }
        } else if !what.is_empty() && what != "new" {
            self.load(f, what);
        }
    }
    fn title(&self) -> String {
        if self.pages.len() == 1 {
            self.leaf().name()
        } else {
            String::new()
        }
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let a = t.area;
        let p = self.leaf();
        let mut items =
            vec![(g::OPEN, tr("Open"), true, false, Files), (g::SAVE, tr("Save"), p.doc.dirty() || p.path.is_none(), false, Save), (g::SEARCH, tr("Find"), true, self.found.is_some(), Find)];
        if p.is_md() {
            items.push(('\u{E736}', tr("Read"), true, p.read, Read));
        }
        items.push((g::SETTINGS, tr("Settings"), true, false, Tune));
        items.push((g::ADD, tr("New tab"), true, false, New));
        let end = t.tools(a.right() - 4.0, a.cy(), items) - 12.0;
        if self.pages.len() > 1 {
            let v = self.pages.iter().enumerate().map(|(i, x)| Tabbed { name: x.name(), on: i == self.here, dot: x.doc.dirty(), act: Tab(x.id), shut: Shut(x.id) }).collect();
            t.tabs(end, v);
        } else if p.doc.dirty() {
            let x = a.x + t.wide(&p.name(), 15.5, 650) + 10.0;
            let c = t.c.accent;
            t.fill(rect(x, a.cy() - 2.5, 6.0, 6.0), 3.0, c);
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let a = t.area;
        let p = self.leaf();
        // Below: where this is and how it is written.
        let y = a.bottom() - FOOT;
        let unit = if p.unit == "\t" { tr("Tabs").to_string() } else { tr("{} spaces").replace("{}", &p.unit.len().to_string()) };
        let mut x = a.right() - 8.0;
        for (s, act) in [(tongue_name(&p.tongue), Tongues), (if p.crlf { "CRLF" } else { "LF" }.into(), Ends), (p.code.name().into(), Codes), (unit, Units)] {
            let w = t.wide(&s, 12.0, 450) + 20.0;
            x -= w;
            if x < a.x + 190.0 {
                break;
            }
            let r = rect(x, y + 3.0, w, FOOT - 5.0);
            t.center(&s, r, 12.0, 450, c.dim);
            t.place(r, &s, 7.0, act);
        }
        // What stands there is painted with the text, as it changes with every key.
        t.place(rect(a.x + 6.0, y + 3.0, 176.0, FOOT - 5.0), tr("Go to line"), 7.0, Line);
        if p.other {
            let r = rect(a.x + 16.0, y - 54.0, (a.w - 32.0).min(560.0), 42.0);
            t.draw(r, move |p| {
                p.fill(r.offset(0.0, 2.0), 14.0, Color::BLACK.alpha(0.16));
                p.fill(r, 14.0, c.sheet(rgb(0x38383d), Color::WHITE));
                p.stroke(r.inset(0.5, 0.5), 14.0, 1.0, c.line);
            });
            t.text(tr("Another program has changed this file."), rect(r.x + 16.0, r.y, r.w - 260.0, r.h), 13.0, 500, c.text);
            let b = t.small_right(r.right() - 7.0, r.y + 6.0, None, tr("Keep mine"), Look::Plain, Mine);
            t.small_right(b.x - 8.0, r.y + 6.0, None, tr("Take the other"), Look::Strong, Again);
        }
        let Some(v) = &self.found else { return };
        let w = 400.0f32.min(a.w - 24.0);
        let r = rect(a.right() - w - 16.0, a.y + 10.0, w, if v.swap { 84.0 } else { 44.0 });
        t.draw(r, move |p| {
            p.fill(r.inset(-1.0, -1.0).offset(0.0, 2.0), 23.0, Color::BLACK.alpha(0.16));
            p.fill(r, 22.0, c.sheet(rgb(0x333338), rgb(0xffffff)));
            p.stroke(r.inset(0.5, 0.5), 21.5, 1.0, c.line);
        });
        t.icon(g::SEARCH, rect(r.x + 14.0, r.y, 16.0, 44.0), 13.0, c.dim);
        let left = w - 38.0 - 200.0;
        t.bare(rect(r.x + 38.0, r.y + 7.0, left, 30.0), FIND, tr("Find"), 13.0);
        let n = if t.typed(FIND).is_empty() {
            String::new()
        } else if v.all.is_empty() {
            tr("Nothing").into()
        } else {
            format!("{} / {}", v.now + 1, v.all.len())
        };
        t.right(&n, rect(r.right() - 206.0, r.y, 58.0, 44.0), 12.0, 400, c.dim);
        for (i, (s, on, name, act)) in [("Aa", v.exact, tr("Capitals as written"), Exact), ("“”", v.whole, tr("Whole words"), Whole)].into_iter().enumerate() {
            let b = rect(r.right() - 142.0 + i as f32 * 26.0, r.y + 10.0, 25.0, 24.0);
            if on {
                t.fill(b, 7.0, c.accent.alpha(0.25));
            }
            t.center(s, b, 12.0, 600, if on { c.accent } else { c.dim });
            t.place(b, name, 7.0, act);
        }
        for (i, (glyph, name, act)) in [(g::UP, tr("Previous"), Next(false)), (g::DOWN, tr("Next"), Next(true)), (g::CLOSE, tr("Close"), NoFind)].into_iter().enumerate() {
            let b = rect(r.right() - 88.0 + i as f32 * 27.0, r.y + 8.0, 27.0, 28.0);
            t.icon(glyph, b, 11.0, c.text);
            t.place(b, name, 13.0, act);
        }
        if v.swap {
            t.icon(g::REFRESH, rect(r.x + 14.0, r.y + 40.0, 16.0, 40.0), 12.0, c.dim);
            t.bare(rect(r.x + 38.0, r.y + 45.0, left - 30.0, 30.0), SWAP, tr("Replace with"), 13.0);
            let b = t.small_right(r.right() - 8.0, r.y + 45.0, None, tr("All"), Look::Plain, Every);
            t.small_right(b.x - 6.0, r.y + 45.0, None, tr("Replace"), Look::Plain, One);
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.panel.as_ref().map(|p| match p {
            Panel::Tune => 440.0,
            Panel::Line => 300.0,
            _ => 420.0,
        })
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let a = t.area;
        let (x, w) = (a.x + 24.0, a.w - 48.0);
        let Some(p) = &self.panel else { return };
        let head = |t: &mut Sheet, s: &str| t.text(s, rect(x, a.y + 20.0, w, 26.0), 17.0, 650, c.text);
        let mut y = a.y + 54.0;
        match p {
            Panel::Shut(id) => {
                let name = self.pages.iter().find(|p| p.id == *id).map(|p| p.name()).unwrap_or_default();
                head(t, &tr("Save “{}”?").replace("{}", &name));
                y += t.para(tr("Otherwise what you changed is lost."), (x, y), w, 13.0, 400, c.dim) + 20.0;
                let b = t.small_right(a.right() - 24.0, y, None, tr("Save"), Look::Strong, Save);
                t.small_right(b.x - 10.0, y, None, tr("Cancel"), Look::Plain, Done);
                t.small((x, y), None, tr("Do not save"), Look::Bad, Drop);
            }
            Panel::Lost => {
                head(t, tr("Some letters would be lost"));
                y += t.para(tr("ANSI cannot encode every character here; use UTF-8."), (x, y), w, 13.0, 400, c.dim) + 20.0;
                let b = t.small_right(a.right() - 24.0, y, None, tr("Save as UTF-8"), Look::Strong, Act::Code(Code::Utf8));
                t.small_right(b.x - 10.0, y, None, tr("Cancel"), Look::Plain, Done);
            }
            Panel::Line => {
                head(t, tr("Go to line"));
                t.field(rect(x, y, w, 34.0), LINE, &format!("1 – {}", self.leaf().doc.len()), None, 13.0);
                y += 6.0;
            }
            Panel::Tune => {
                head(t, tr("Text"));
                let mut row = |t: &mut Sheet, name: &str, wide: f32| {
                    let r = rect(x, y, w, 32.0);
                    t.text(name, rect(r.x, r.y, r.w - wide - 10.0, r.h), 13.0, 450, c.text);
                    y += 42.0;
                    rect(r.right() - wide, r.y, wide, 32.0)
                };
                let r = row(t, tr("Typeface"), 220.0);
                t.drop(r, &self.k.font, Fonts);
                let r = row(t, tr("Text size"), 120.0);
                t.fill(r, 16.0, c.well);
                t.center(&rancor_core::calc::local(&self.k.size.to_string()), r, 13.0, 600, c.text);
                for (glyph, x, act) in [('\u{E738}', r.x, Size(-1)), (g::ADD, r.right() - r.h, Size(1))] {
                    let b = rect(x, r.y, r.h, r.h);
                    t.icon(glyph, b, 11.0, c.dim);
                    t.place(b, tr("Text size"), 16.0, act);
                }
                for (n, on, act) in [(tr("Long lines go on below"), self.k.wrap, Wrap), (tr("Line numbers"), self.k.numbers, Numbers), (tr("Close brackets and indent code"), self.k.help, Help)] {
                    let r = row(t, n, 60.0);
                    t.toggle(r, n, on, act);
                }
                y += 6.0;
                t.small_right(a.right() - 24.0, y, None, tr("Done"), Look::Strong, Done);
            }
        }
        t.reach(y + 30.0 + 22.0);
    }
    fn shut_panel(&mut self, _: &mut Env, f: &mut Face) {
        self.panel = None;
        f.no_focus();
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        f.fresh = true;
        self.dirty = true;
        let i = self.here;
        match a {
            Tab(id) => {
                if let Some(i) = self.pages.iter().position(|p| p.id == id) {
                    self.go(f, i);
                }
            }
            Shut(id) => {
                let Some(i) = self.pages.iter().position(|p| p.id == id) else { return Ok(()) };
                if self.pages[i].doc.dirty() && !(self.pages[i].path.is_none() && self.pages[i].doc.is_empty()) {
                    self.go(f, i);
                    self.panel = Some(Panel::Shut(id));
                } else {
                    self.drop_page(e, f, i);
                }
            }
            Drop => {
                if let Some(Panel::Shut(id)) = self.panel.take() {
                    if let Some(i) = self.pages.iter().position(|p| p.id == id) {
                        self.drop_page(e, f, i);
                    }
                }
            }
            New => self.blank(f),
            Files => {
                let mut v =
                    vec![entry(g::OPEN, tr("Open a file…"), "Ctrl+O", Choose), entry(g::SAVE, tr("Save as…"), "Ctrl+Shift+S", SaveAs), entry(g::NEW_WINDOW, tr("New window"), "Ctrl+Shift+N", Window)];
                let r: Vec<_> = self.k.recent.iter().filter(|r| !self.pages.iter().any(|p| p.path.as_deref().is_some_and(|p| same(p, r)))).take(12).collect();
                if !r.is_empty() {
                    v.push(Entry::Head(tr("Opened before").into()));
                    v.extend(r.into_iter().map(|r| entry(g::FILE, last(r), "", Open(r.clone()))));
                }
                f.pop_under(e, &Files, v)?;
            }
            Choose => {
                let (h, link) = (f.h(), e.link.clone());
                util::thread("open", move || {
                    let p = crate::pick::file(crate::pick::Kind::Any);
                    tell::<Text>(&link, h, move |b, _, f| {
                        crate::win::focus(f.h());
                        if let Some(p) = p {
                            b.load(f, &p);
                        }
                    });
                });
            }
            Open(p) => _ = self.load(f, &p),
            Save => {
                let shut = matches!(self.panel.take(), Some(Panel::Shut(_)));
                if self.leaf().path.is_none() {
                    self.save_as(e, f, i, shut);
                } else if self.write(e, f, i, None) && shut {
                    self.drop_page(e, f, i);
                }
            }
            SaveAs => self.save_as(e, f, i, false),
            Find | Swap => {
                let s = self.leaf().doc.main();
                if !s.empty() && s.span().0 .0 == s.span().1 .0 {
                    let t = self.leaf().doc.slice(s.span().0, s.span().1);
                    f.set(FIND, &t);
                }
                let old = self.found.take();
                let (exact, whole) = old.as_ref().map_or((false, false), |v| (v.exact, v.whole));
                let swap = a == Swap || old.is_some_and(|v| v.swap);
                self.found = Some(Found { all: vec![], now: 0, turn: 0, swap, exact, whole });
                self.look(f, false);
                f.go_to(FIND);
            }
            Next(on) => {
                let Some(v) = self.found.as_mut() else { return self.act(e, f, Find) };
                if !v.all.is_empty() {
                    let n = v.all.len();
                    // From where the text is now, not from where it was found last.
                    let at = self.pages[i].doc.main().span();
                    let here = v.all.get(v.now) == Some(&at);
                    v.now = match (on, here) {
                        (true, true) => (v.now + 1) % n,
                        (true, false) => v.all.partition_point(|a| a.0 < at.0) % n,
                        (false, _) => (v.all.partition_point(|a| a.0 < at.0) + n - 1) % n,
                    };
                    self.show_found(f);
                }
            }
            NoFind => {
                self.found = None;
                f.no_focus();
            }
            Exact | Whole => {
                if let Some(v) = &mut self.found {
                    if a == Exact {
                        v.exact ^= true;
                    } else {
                        v.whole ^= true;
                    }
                }
                self.look(f, true);
            }
            One => {
                let with = f.text(SWAP).to_string();
                if let Some(v) = self.found.as_ref().and_then(|v| v.all.get(v.now).copied()) {
                    let p = &mut self.pages[i];
                    // The first press only shows it.
                    if p.doc.main().span() == v {
                        p.doc.swap(&[v], &with);
                        self.changed(f);
                    }
                    self.act(e, f, Next(true))?;
                }
            }
            Every => {
                let with = f.text(SWAP).to_string();
                if let Some(v) = self.found.as_ref().map(|v| v.all.clone()).filter(|v| !v.is_empty()) {
                    self.pages[i].doc.swap(&v, &with);
                    self.changed(f);
                    f.say(tr("{} replaced").replace("{}", &v.len().to_string()));
                }
            }
            Read => {
                let l = self.leaf_mut();
                l.read ^= true;
                l.read_y = 0.0;
            }
            Tune => {
                if self.fonts.is_empty() {
                    self.fonts = e.gfx.shared.even_families();
                }
                self.panel = Some(Panel::Tune);
            }
            Done => {
                self.shut_panel(e, f);
                self.keep();
            }
            Fonts => {
                let v = self.fonts.iter().map(|n| tick(*n == self.k.font, n, Font(n.clone()))).collect();
                f.pop_under(e, &Fonts, v)?;
            }
            Font(n) => {
                self.k.font = n;
                self.letters(e, f);
            }
            Size(by) => self.zoom(e, f, by),
            Wrap => {
                self.k.wrap ^= true;
                let l = self.leaf_mut();
                (l.top.1, l.shift, l.x) = (0, 0.0, 0.0);
            }
            Numbers => self.k.numbers ^= true,
            Help => self.k.help ^= true,
            Line => {
                f.set(LINE, "");
                self.panel = Some(Panel::Line);
                f.go_to(LINE);
            }
            Codes => {
                let own = self.leaf().code;
                let mut v = vec![Entry::Head(tr("Save as").into())];
                v.extend(Code::ALL.map(|c| tick(c == own, c.name(), Act::Code(c))));
                if self.leaf().path.is_some() && !self.leaf().doc.dirty() {
                    v.push(Entry::Line);
                    v.push(sub(g::REFRESH, tr("Read the file again as"), Code::ALL.map(|c| tick(false, c.name(), Look(c.name().into()))).into()));
                }
                f.pop_under(e, &Codes, v)?;
            }
            Act::Code(c) => {
                let l = self.leaf_mut();
                if l.code != c {
                    l.code = c;
                    l.doc.set_saved(false);
                }
                if matches!(self.panel.take(), Some(Panel::Lost)) {
                    return self.act(e, f, Save);
                }
            }
            Look(n) => {
                let c = Code::ALL.into_iter().find(|c| c.name() == n);
                self.reload(f, i, c);
            }
            Ends => {
                let own = self.leaf().crlf;
                f.pop_under(e, &Ends, vec![tick(own, "CRLF (Windows)", End(true)), tick(!own, "LF (Linux, macOS)", End(false))])?;
            }
            End(v) => {
                let l = self.leaf_mut();
                if l.crlf != v {
                    l.crlf = v;
                    l.doc.set_saved(false);
                }
            }
            Tongues => {
                let own = self.leaf().tongue.clone();
                let v = TONGUES.iter().map(|(t, _)| tick(*t == own || own.is_empty() && *t == "txt", &tongue_name(t), Tongue(t.to_string()))).collect();
                f.pop_under(e, &Tongues, v)?;
            }
            Tongue(t) => {
                let l = self.leaf_mut();
                (l.tongue, l.read) = (t, false);
                l.inside.clear();
            }
            Units => {
                let own = self.leaf().unit.clone();
                let v = ["  ", "    ", "        ", "\t"]
                    .map(|u| tick(u == own, &if u == "\t" { tr("Tabs").to_string() } else { tr("{} spaces").replace("{}", &u.len().to_string()) }, Unit(u.into())))
                    .into();
                f.pop_under(e, &Units, v)?;
            }
            Unit(u) => self.leaf_mut().unit = u,
            Cut => {
                self.copy(f, true);
                self.changed(f);
            }
            Copy => self.copy(f, false),
            Paste => {
                if let Some(s) = clipboard::text(f.h()) {
                    self.leaf_mut().doc.paste(&s);
                    self.changed(f);
                }
            }
            All => self.leaf_mut().doc.all(),
            Undo => {
                if self.leaf_mut().doc.undo() {
                    self.changed(f);
                }
            }
            Redo => {
                if self.leaf_mut().doc.redo() {
                    self.changed(f);
                }
            }
            Craft(c) => self.craft(f, c),
            Again => self.reload(f, i, None),
            Mine => self.leaf_mut().other = false,
            Window => e.wishes.push(Wish::Another(Which::Text, "new".into())),
            Show => {
                if let Some(p) = &self.leaf().path {
                    super::open_with(p);
                }
            }
        }
        self.status(f);
        Ok(())
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face, id: u16) {
        if id == FIND {
            self.look(f, true);
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16) {
        match id {
            FIND => _ = self.act(e, f, Next(!held(VK_SHIFT))),
            SWAP => _ = self.act(e, f, One),
            _ => {
                let mut n = f.text(LINE).split([':', ',', ' ']).filter_map(|n| n.parse::<usize>().ok());
                if let Some(y) = n.next() {
                    let y = y.clamp(1, self.leaf().doc.len()) - 1;
                    let x = n.next().map_or(0, |x| self.leaf().doc.line(y).char_indices().nth(x.max(1) - 1).map_or(usize::MAX, |c| c.0));
                    self.leaf_mut().doc.set((y, x), (y, x));
                    self.show(f);
                }
                self.panel = None;
                f.no_focus();
            }
        }
    }
    fn dropped(&mut self, _: &mut Env, f: &mut Face, files: Vec<String>) {
        for p in files.iter().filter(|p| !Path::new(p).is_dir()) {
            self.load(f, p);
        }
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        if let Ev::Active(on) = ev {
            self.dirty = true;
            if *on {
                self.check(f);
            } else {
                self.keep();
            }
            return Ok(false);
        }
        if f.busy() {
            return Ok(false);
        }
        match ev {
            Ev::Key(k) => {
                let k = VIRTUAL_KEY(*k);
                if f.focus.is_some() {
                    let ctrl = held(VK_CONTROL);
                    let own = match k {
                        VK_ESCAPE => Some(NoFind),
                        VK_F3 => Some(Next(!held(VK_SHIFT))),
                        VK_F if ctrl => Some(Find),
                        VK_H if ctrl => Some(Swap),
                        VK_S if ctrl => Some(Save),
                        VK_W if ctrl => Some(Shut(self.leaf().id)),
                        _ => None,
                    };
                    let Some(a) = own else { return Ok(false) };
                    self.act(e, f, a)?;
                    return Ok(true);
                }
                self.key_down(e, f, k)
            }
            Ev::Char(c) if f.focus.is_none() => {
                // Ctrl and Alt together are the other Alt, which writes letters.
                if *c >= ' ' && *c != '\u{7f}' && held(VK_CONTROL) == held(VK_MENU) {
                    let code = self.k.help && self.leaf().is_code();
                    self.leaf_mut().doc.letter(*c, code);
                    self.changed(f);
                }
                Ok(true)
            }
            _ => self.mouse(e, f, ev),
        }
    }
    fn tick(&mut self, _: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        match id {
            KEEP => {
                f.timer(KEEP, None);
                self.keep();
            }
            GLIDE => {
                let by = 1.0 - (-self.glided.elapsed().as_secs_f32() / 0.05).exp();
                self.glided = Instant::now();
                let step = if self.roll.abs() < 0.6 { self.roll } else { self.roll * by };
                self.roll -= step;
                self.scroll(f, step);
                if self.roll == 0.0 {
                    f.timer(GLIDE, None);
                }
            }
            PULL => {
                let r = self.room(f).0;
                let y = self.pointer.1;
                let by = if y < r.y { y - r.y } else { y - r.bottom() };
                self.scroll(f, (by * 1.2).clamp(-90.0, 90.0));
                if let Some(Pull::Choose(n, a, b)) = self.pull {
                    let at = self.at(f, self.pointer);
                    self.stretch(at, n, a, b);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn context(&mut self, _: &mut Env, f: &mut Face, on: Option<Act>) -> Vec<Entry<Act>> {
        let Some(Tab(id)) = on else { return vec![] };
        if let Some(i) = self.pages.iter().position(|p| p.id == id) {
            self.go(f, i);
        }
        let mut v = vec![entry(g::SAVE, tr("Save"), "Ctrl+S", Save), entry(g::SAVE, tr("Save as…"), "Ctrl+Shift+S", SaveAs)];
        if self.leaf().path.is_some() {
            v.push(entry(g::FOLDER, tr("Show in Files"), "", Show));
        }
        v.push(Entry::Line);
        v.push(entry(g::CLOSE, tr("Close"), "Ctrl+W", Shut(id)));
        v
    }
    fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()> {
        self.layer = e.gfx.layer()?;
        self.caret = Caret::new(&e.gfx, e.pal.accent)?;
        self.caret_at = None;
        let all = f.over.Children()?;
        all.RemoveAll()?;
        // What stands below is over the page, as it is painted more often.
        let under = f.under.Children()?;
        under.RemoveAll()?;
        under.InsertAtTop(&self.layer.visual)?;
        under.InsertAtTop(&self.caret.visual)?;
        self.dirty = true;
        Ok(())
    }
    fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()> {
        if self.wide != f.s.w {
            // The same lines stay in sight when they are broken in other places.
            self.wide = f.s.w;
            self.dirty = true;
            let g = self.grid(f);
            let n = self.parts(g, self.leaf().top.0);
            let l = self.leaf_mut();
            l.top.1 = l.top.1.min(n - 1);
        }
        if !self.dirty && !self.layer.stale() {
            return Ok(());
        }
        self.dirty = false;
        let start = Instant::now();
        let r = f.room();
        let k = f.s.scale;
        self.layer.visual.SetOffset(Vector3 { X: 0.0, Y: (r.y * k).round(), Z: 0.0 })?;
        let layer = std::mem::replace(&mut self.layer, e.gfx.layer()?);
        let mut at = None;
        let done = layer.paint(r.w, r.h, k, |p| at = self.draw(p, e, f, -r.y));
        self.layer = layer;
        done?;
        if std::env::var_os("RANCOR_TEST").is_some() {
            println!("painted in {:?}", start.elapsed());
        }
        let line = at.filter(|_| f.active && f.focus.is_none() && !f.busy()).map(|a| a.offset(0.0, r.y));
        self.caret.visual.SetIsVisible(line.is_some())?;
        if line != self.caret_at {
            self.caret_at = line;
            if let Some(c) = line {
                self.caret.place(c.scale(k))?;
                crate::win::caret(f.h(), (c.x * k) as i32, (c.y * k) as i32, (c.h * k) as i32);
            }
        }
        Ok(())
    }
    fn portrait(&mut self, e: &Env, f: &Face, p: &mut Painter) {
        if let Some(a) = self.draw(p, e, f, 0.0) {
            p.fill(a, 0.0, e.pal.accent);
        }
    }
    fn shut(&mut self, _: &mut Env, _: &mut Face) -> bool {
        self.keep();
        // Everything is on the disk before the window goes.
        let (tx, rx) = channel();
        let _ = self.keeper.send(Job::Done(tx));
        let _ = rx.recv_timeout(Duration::from_secs(10));
        true
    }
}
