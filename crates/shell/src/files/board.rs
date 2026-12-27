//! The board: an endless page for boxes, arrows, cards and pictures. What is on it is kept as files that Excalidraw opens too.
//! What there is to calculate is in `rancor_core::board`, how it is painted in `canvas`.
use super::canvas::{self, family, frame, shade, Canvas, View};
use super::kit::{self, capsule, entry, spot, style, tick, Did, Entry, Lights, Menu, Pane};
use super::win::{self, Button, Cursor, Ev, Stage};
use super::{Env, Wish};
use crate::craft;
use crate::ui::{g, Role};
use crate::uia::{self, Group};
use crate::win::{capture, held};
use rancor_compose::painter::Heard;
use rancor_compose::parts::{Caret, Frame, Frost};
use rancor_compose::{Align, Bitmap, Layer, Painter};
use rancor_core::board::{self as core, turned, Board, Dash, Fill, Font, Goal, Kind, Pen, State, Thing, NONE};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::edit::{Move, TextBox};
use rancor_core::i18n::tr;
use rancor_core::marks::At;
use rancor_core::mcp::{base64, unbase64};
use rancor_core::order::Order as _;
use rancor_core::snap::{span, squared};
use rancor_core::{listing, rect, store, Rect};
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::image::{self, Pixels};
use rancor_platform::paper::{self, Book};
use rancor_platform::{folder, util};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{SC_MAXIMIZE, SC_RESTORE};
use windows::UI::Composition::ContainerVisual;
use windows_numerics::{Vector2, Vector3};

pub const EXT: &str = "excalidraw";
const TOP: f32 = 48.0;
const ROW: f32 = 46.0;
/// How near the pointer has to be.
const REACH: f32 = 8.0;
const LEAST: f32 = 0.05;
const MOST: f32 = 20.0;
const INKS: [&str; 7] = ["#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00", "#9c36b5", "#868e96"];
const BACKS: [&str; 7] = [NONE, "#ffc9c9", "#b2f2bb", "#a5d8ff", "#ffec99", "#eebefa", "#e9ecef"];
const WIDTHS: [f32; 3] = [1.0, 2.0, 4.0];
const SIZES: [f32; 4] = [16.0, 20.0, 28.0, 36.0];
const CARD: f32 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Hand,
    Select,
    Card,
    Box,
    Diamond,
    Oval,
    Arrow,
    Line,
    Pen,
    Text,
    Eraser,
}
use Tool::*;
const TOOLS: [Tool; 11] = [Select, Hand, Card, Box, Diamond, Oval, Arrow, Line, Pen_, Text, Eraser];
#[allow(non_upper_case_globals)]
const Pen_: Tool = Tool::Pen;
impl Tool {
    fn says(self) -> &'static str {
        match self {
            Hand => tr("Pan canvas: H or hold Space"),
            Select => tr("Choose and move — V"),
            Card => tr("Card — N"),
            Box => tr("Rectangle — R"),
            Diamond => tr("Diamond — D"),
            Oval => tr("Oval — O"),
            Arrow => tr("Arrow: A (stays anchored to shapes)"),
            Line => tr("Line — L"),
            Tool::Pen => tr("Pen: P (hold still to snap shapes)"),
            Text => tr("Text — T"),
            Eraser => tr("Eraser — E"),
        }
    }
    fn draws(self) -> bool {
        !matches!(self, Hand | Select | Eraser)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Shut,
    Big,
    Boards,
    Share,
    Name,
    Tool(Tool),
    Picture,
    Undo,
    Redo,
    Nearer(bool),
    Zoom,
    Fit,
    Ink(usize),
    Back(usize),
    Fill(Fill),
    Wide(usize),
    Dash(Dash),
    Rough(bool),
    Round(bool),
    Size(usize),
    Font(Font),
    Align(i8),
    Tip(usize),
    Order(bool),
    Group(bool),
    Double,
    Delete,
    Lock,
    Unlock,
    Cut,
    Copy,
    Paste,
    All,
    New,
    Open(String),
    Find,
    CopyPicture,
    SavePicture,
    SavePdf,
    /// To the phone, as a picture.
    Phone,
    /// Where a link leads.
    Follow(String),
    Reveal,
    Bin,
}
impl Act {
    fn says(&self) -> &'static str {
        match self {
            Act::Tool(t) => t.says(),
            Act::Boards => tr("Your boards"),
            Act::Share => tr("Copy or save it as a picture"),
            Act::Name => tr("Give it another name"),
            Act::Picture => tr("Put a picture on the board"),
            Act::Undo => tr("Undo — Ctrl+Z"),
            Act::Redo => tr("Redo — Ctrl+Y"),
            Act::Nearer(true) => tr("Closer — Ctrl+Plus"),
            Act::Nearer(false) => tr("Further away — Ctrl+Minus"),
            Act::Zoom => tr("Real size — Ctrl+0"),
            Act::Ink(_) => tr("Colour of the lines"),
            Act::Back(_) => tr("Colour inside"),
            Act::Fill(Fill::Solid) => tr("Filled"),
            Act::Fill(_) => tr("Filled with lines"),
            Act::Wide(_) => tr("How thick the lines are"),
            Act::Dash(_) => tr("Whole or broken lines"),
            Act::Rough(true) => tr("As if drawn by hand"),
            Act::Rough(false) => tr("As if drawn with a ruler"),
            Act::Round(_) => tr("Round or sharp corners"),
            Act::Size(_) => tr("Size of the text"),
            Act::Font(_) => tr("Typeface"),
            Act::Align(_) => tr("Which side the text keeps to"),
            Act::Tip(_) => tr("Arrowhead style for this end"),
            Act::Order(true) => tr("Bring to front — Ctrl+]"),
            Act::Order(false) => tr("Send to back — Ctrl+["),
            Act::Group(true) => tr("Group — Ctrl+G"),
            Act::Group(false) => tr("Ungroup — Ctrl+Shift+G"),
            Act::Double => tr("Duplicate — Ctrl+D"),
            Act::Delete => tr("Delete"),
            Act::Follow(_) => tr("Open"),
            _ => "",
        }
    }
}

/// What stays from one time to the next.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Keep {
    pen: Pen,
    last: String,
    /// Where one was on each board, and how near.
    views: Vec<(String, f32, f32, f32)>,
    size: (f32, f32),
}
impl Keep {
    fn file() -> PathBuf {
        util::data_dir().join("board.json")
    }
}

enum Grab {
    Pan(At, At),
    /// Pressed on something, or beside everything, and not moved yet.
    Wait {
        on: Option<String>,
        from: At,
        add: bool,
    },
    Shift {
        was: State,
        ids: Vec<String>,
        from: At,
        d: At,
    },
    Stretch {
        was: State,
        ids: Vec<String>,
        r: Rect,
        side: (i8, i8),
    },
    Turn {
        was: State,
        id: String,
    },
    /// A point of a line.
    Point {
        was: State,
        id: String,
        n: usize,
    },
    /// Something new grows from there.
    New {
        was: State,
        t: std::boxed::Box<Thing>,
        from: At,
        hold: Option<String>,
    },
    Many {
        from: At,
        to: At,
        first: Vec<String>,
    },
    Erase,
    Words,
}
impl Grab {
    /// How everything was before; what is different now is painted apart from the rest.
    fn was(&self) -> Option<&State> {
        match self {
            Grab::Shift { was, .. } | Grab::Stretch { was, .. } | Grab::Turn { was, .. } | Grab::Point { was, .. } | Grab::New { was, .. } => Some(was),
            _ => None,
        }
    }
}
struct Typing {
    id: String,
    t: TextBox,
    was: State,
    /// Where the caret wants to be when it goes up and down.
    x: Option<f32>,
}
struct Glide {
    from: View,
    to: (At, f32),
    since: Instant,
}

pub struct Paper {
    s: Stage,
    b: Board,
    path: Option<String>,
    /// When the file was written, by whomever.
    stamp: Option<SystemTime>,
    name: String,
    /// The board as it was saved last.
    saved: u64,
    keep: Keep,
    view: View,
    glide: Option<Glide>,
    calm: bool,
    canvas: Canvas,
    dots: Layer,
    dotted: (f32, At, bool),
    /// What is being moved, painted once, and what changes meanwhile, painted again and again.
    carry: Layer,
    carried: Option<(At, View)>,
    live: Layer,
    guide: Layer,
    caret: Caret,
    frost: Frost,
    top: Pane<Act>,
    tools: Pane<Act>,
    looks: Pane<Act>,
    hover: Frame,
    lights: Lights,
    menu: Option<Menu<Act>>,
    gone: Vec<Menu<Act>>,
    page: ContainerVisual,
    tool: Tool,
    chosen: Vec<String>,
    grab: Option<Grab>,
    typing: Option<Typing>,
    naming: Option<TextBox>,
    press: Option<(Act, Rect)>,
    /// The button that moves the page or opens a menu, and where it went down.
    other: Option<(Button, At)>,
    pointer: At,
    /// An arrow would hold on to this.
    grip: Option<String>,
    over_lights: bool,
    active: bool,
    said: Option<&'static str>,
    /// Where the link under the pointer leads.
    aim: Option<String>,
    /// Where the pen has stopped.
    still: At,
    word: Option<&'static str>,
    /// What of that has been said aloud.
    told: Option<&'static str>,
    dirty: bool,
    bars: bool,
    marks: bool,
}

/// The pictures in the file of a board. Nothing: it is no board, or there is nothing on it. Takes a while.
pub fn pictures(text: &str) -> Option<Vec<(String, Pixels)>> {
    let b = Board::read(text)?;
    b.seen().next()?;
    Some(b.seen().filter_map(|t| t.file.clone()).filter_map(|f| Some((f.clone(), image::decode(&unbase64(b.bytes(&f)?.1), 1600).ok()?))).collect())
}
/// All of a board as one picture, on the paper of this theme.
pub fn picture(e: &Env, text: &str, pictures: Vec<(String, Pixels)>) -> Result<(u32, u32, Vec<u8>)> {
    let b = Board::read(text).unwrap_or_default();
    let mut arts = canvas::Arts::default();
    arts.dark = e.pal.dark;
    arts.pictures = pictures.into_iter().map(|(f, p)| (f, Some(Bitmap::new(p.w, p.h, p.bgra)))).collect();
    let v: State = b.seen().cloned().collect();
    let r = bounds(&v).unwrap_or(rect(0.0, 0.0, 100.0, 100.0)).inset(-24.0, -24.0);
    arts.picture(&e.gfx, &v, r, 2.0f32.min(3200.0 / r.w.max(r.h)), Some(shade(&b.paper(), e.pal.dark)))
}
fn bounds(v: &State) -> Option<Rect> {
    v.iter().map(|t| t.bounds()).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
    })
}

/// The board that belongs to something with this name.
pub fn named(name: &str) -> String {
    let name: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    home().join(format!("{}.{EXT}", name.trim().trim_end_matches('.'))).to_string_lossy().into_owned()
}
/// Where boards are kept.
fn home() -> PathBuf {
    if std::env::var_os("RANCOR_HOME").is_some() {
        return util::data_dir().join("Boards");
    }
    folder::known(folder::Known::Documents).map_or(util::data_dir(), PathBuf::from).join(tr("Boards"))
}
fn boards() -> Vec<(PathBuf, SystemTime)> {
    let mut v: Vec<(PathBuf, SystemTime)> = std::fs::read_dir(home())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
        .filter_map(|f| Some((f.path(), f.metadata().ok()?.modified().ok()?)))
        .collect();
    v.order_key(|f| std::cmp::Reverse(f.1));
    v
}
fn stem(p: &Path) -> String {
    p.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned())
}
fn written(p: &str) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

impl Paper {
    pub fn new(e: &mut Env, path: &str) -> Result<Paper> {
        let keep: Keep = store::load(&Keep::file());
        let size = if keep.size.0 > 400.0 { keep.size } else { (1180.0, 780.0) };
        let s = Stage::new(&e.gfx, tr("Board"), size, None)?;
        let layer = || e.gfx.layer();
        let mut b = Paper {
            view: View { at: (0.0, 0.0), z: 1.0, size: (s.w, s.hgt), k: s.scale },
            b: Board::default(),
            path: None,
            stamp: None,
            name: String::new(),
            saved: 0,
            keep,
            glide: None,
            calm: true,
            canvas: Canvas::new(&e.gfx)?,
            dots: layer()?,
            dotted: (0.0, (0.0, 0.0), false),
            carry: layer()?,
            carried: None,
            live: layer()?,
            guide: layer()?,
            caret: Caret::new(&e.gfx, e.pal.accent)?,
            frost: Frost::new(&e.gfx, 16.0 * s.scale, Color::BLACK, false)?,
            top: Pane::new(e)?,
            tools: Pane::new(e)?,
            looks: Pane::new(e)?,
            hover: Frame::new(&e.gfx, (1.0, 1.0), 0.0, Color::WHITE)?,
            lights: Lights::new(e)?,
            menu: None,
            gone: vec![],
            page: e.gfx.compositor.CreateContainerVisual()?,
            tool: Select,
            chosen: vec![],
            grab: None,
            typing: None,
            naming: None,
            press: None,
            other: None,
            pointer: (0.0, 0.0),
            grip: None,
            over_lights: false,
            active: true,
            said: None,
            aim: None,
            still: (0.0, 0.0),
            word: None,
            told: None,
            dirty: true,
            bars: true,
            marks: true,
            s,
        };
        b.s.icon();
        b.dress(e)?;
        super::drag::accept(b.h());
        let last = b.keep.last.clone();
        let first = match path {
            "" if Path::new(&last).is_file() => Some(last),
            "" => boards().first().map(|p| p.0.to_string_lossy().into_owned()),
            p => Some(p.to_string()),
        };
        match first {
            Some(p) => b.open(e, &p),
            None => b.fresh(),
        }
        b.s.show();
        Ok(b)
    }
    pub fn h(&self) -> isize {
        self.s.h
    }
    pub fn front(&self) {
        self.s.show();
    }
    fn dress(&mut self, e: &Env) -> Result<()> {
        let c = &e.pal;
        self.s.dark(c.dark);
        self.canvas.arts.dark = c.dark;
        self.canvas.spoil();
        let root = &self.s.root;
        root.Children()?.RemoveAll()?;
        self.page.Children()?.RemoveAll()?;
        kit::above(root, &rancor_compose::parts::behind(&e.gfx, shade(&self.b.paper(), c.dark), false)?)?;
        for v in [&self.dots.visual, &self.carry.visual, &self.live.visual, &self.guide.visual, &self.caret.visual] {
            kit::above(&self.page, v)?;
        }
        self.page.Children()?.InsertAbove(&self.canvas.root, &self.dots.visual)?;
        kit::above(root, &self.page)?;
        let t = c.sheet(rgb(0x1f1f22).alpha(0.62), rgb(0xfafafc).alpha(0.70));
        self.frost = Frost::new(&e.gfx, 16.0 * self.s.scale, t, e.clear)?;
        self.hover.color(&e.gfx, c.mark(0.09, 0.06))?;
        kit::above(root, &self.frost.visual)?;
        for v in [&self.top.layer.visual, &self.tools.layer.visual, &self.looks.layer.visual] {
            kit::above(root, v)?;
        }
        kit::above(root, &self.hover.visual)?;
        kit::above(root, &self.lights.layer.visual)?;
        self.dotted.0 = 0.0;
        (self.dirty, self.bars, self.marks) = (true, true, true);
        Ok(())
    }
    /// What is in it, for those who cannot see it.
    pub fn read(&self) -> super::Read {
        let k = self.s.scale;
        let mut v = vec![];
        if let Some(m) = &self.menu {
            let now = m.read(k, &mut v);
            return (v, now);
        }
        let hues = [tr("Black"), tr("Red"), tr("Green"), tr("Blue"), tr("Orange"), tr("Purple"), tr("Grey")];
        let more = |a: &Act| {
            Some(match a {
                Act::Ink(i) => hues[*i],
                Act::Back(0) => tr("None"),
                Act::Back(4) => tr("Yellow"),
                Act::Back(i) => hues[*i],
                Act::Wide(i) => super::ink::width(*i),
                Act::Size(i) => [tr("Small"), tr("Medium"), tr("Large"), tr("Huge")][*i],
                _ => return None,
            })
        };
        let name = |a: &Act| Some(more(a).map_or(a.says().to_string(), |m| format!("{}, {m}", a.says())));
        v.extend([self.top.read(k, name), self.tools.read(k, name), self.looks.read(k, name)]);
        // What is written on the board, wherever it is.
        let on = self.b.seen().filter(|t| !t.text.trim().is_empty()).take(2000).map(|t| {
            let r = self.view.seen(t.bounds());
            let shown = r.bottom() > TOP && r.y < self.s.hgt && r.right() > 0.0 && r.x < self.s.w;
            (Heard { r: r.scale(k), text: t.text.clone(), head: false }, shown)
        });
        v.push(Group { name: self.name.clone(), r: rect(0.0, TOP, self.s.w, self.s.hgt - TOP).scale(k), heard: on.collect(), ..Default::default() });
        if let Some(y) = &self.typing {
            let mut t = uia::Thing::new(rect(0.0, TOP, self.s.w, self.s.hgt - TOP).scale(k), tr("Text"), Role::Field);
            t.text = Some(y.t.text.clone());
            v.push(Group { things: vec![t], ..Default::default() });
            let n = v.len() - 1;
            return (v, Some((n, 0)));
        }
        v.push(kit::read_lights(&self.lights, k));
        (v, None)
    }
    pub fn stage(&self) -> &Stage {
        &self.s
    }
    /// Whether a menu is open, and whether somebody types.
    pub fn taken(&self) -> (bool, bool) {
        (self.menu.is_some(), self.typing.is_some() || self.naming.is_some())
    }
    pub fn restyle(&mut self, e: &Env) {
        if let Err(e) = self.dress(e) {
            eprintln!("{e}");
        }
    }

    // Files.

    /// Nothing is on it yet, and there is no file of it either.
    fn fresh(&mut self) {
        let dir = home();
        self.reset(Board::default());
        self.path = None;
        self.name = Path::new(&listing::free_name(tr("Board"), EXT, |n| dir.join(n).exists())).file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
        self.titled();
    }
    /// Show this one. If it is one of ours and not there yet, it begins empty.
    pub fn open(&mut self, e: &Env, path: &str) {
        let p = Path::new(path);
        let new = !p.exists();
        let ours = p.parent() == Some(&home()) && listing::extension(path) == EXT;
        if self.path.as_deref() == Some(path) && !new || self.path.is_none() && new && ours && self.name == stem(p) {
            return self.look_again(e);
        }
        if !self.load(e, path) {
            if new && ours {
                self.fresh();
                self.name = stem(p);
                self.titled();
            } else if self.name.is_empty() {
                self.fresh();
            } else {
                (self.word, self.bars) = (Some(tr("Not a valid board, or unreadable")), true);
            }
        }
    }
    fn titled(&self) {
        self.s.title(&format!("{} – {}", self.name, tr("Board")));
    }
    fn reset(&mut self, b: Board) {
        self.saved = b.turn;
        self.b = b;
        (self.chosen, self.grab, self.typing, self.naming, self.word) = (vec![], None, None, None, None);
        self.canvas.arts.pictures.clear();
        self.canvas.spoil();
        self.view.at = (-self.view.size.0 / 2.0, -self.view.size.1 / 2.0);
        (self.view.z, self.glide, self.calm) = (1.0, None, true);
        (self.dirty, self.bars, self.marks) = (true, true, true);
    }
    /// False: this is no board, or cannot be read.
    pub fn load(&mut self, e: &Env, path: &str) -> bool {
        self.keep_all();
        let Some(b) = std::fs::read_to_string(path).ok().and_then(|t| Board::read(&t)) else { return false };
        self.reset(b);
        (self.name, self.stamp) = (stem(Path::new(path)), written(path));
        self.path = Some(path.into());
        self.keep.last = path.into();
        match self.keep.views.iter().find(|v| v.0 == path) {
            Some((_, x, y, z)) => (self.view.at, self.view.z) = ((*x, *y), z.clamp(LEAST, MOST)),
            None => (self.view.at, self.view.z) = self.whole(1.0),
        }
        self.titled();
        self.read_pictures(e);
        true
    }
    /// Pictures of the file are read on a thread, and come when they are ready.
    fn read_pictures(&mut self, e: &Env) {
        let new: Vec<(String, String)> =
            self.b.seen().filter_map(|t| t.file.clone()).filter(|f| !self.canvas.arts.pictures.contains_key(f)).filter_map(|f| self.b.bytes(&f).map(|b| (f.clone(), b.1.to_string()))).collect();
        for (f, b) in new {
            if self.canvas.arts.pictures.insert(f.clone(), None).is_some() {
                continue;
            }
            let (h, link) = (self.h(), e.link.clone());
            util::thread("picture", move || {
                let Ok(p) = image::decode(&unbase64(&b), 2400) else { return };
                link.send(move |a| {
                    if let Some(p2) = a.paper.as_mut().filter(|p| p.h() == h) {
                        p2.canvas.arts.pictures.insert(f.clone(), Some(Bitmap::new(p.w, p.h, p.bgra)));
                        p2.canvas.pictured(&f);
                        p2.dirty = true;
                    }
                });
            });
        }
    }
    /// Write it down if anything has changed. Answers whether that went well.
    fn save(&mut self) -> bool {
        self.s.timer(2, None);
        if self.saved == self.b.turn || self.path.is_none() && self.b.seen().next().is_none() {
            return true;
        }
        let path = self.path.clone().unwrap_or_else(|| home().join(format!("{}.{EXT}", self.name)).to_string_lossy().into_owned());
        let ok = store::write_atomic(Path::new(&path), self.b.write().as_bytes()).is_ok();
        if ok {
            (self.saved, self.stamp) = (self.b.turn, written(&path));
            self.keep.last = path.clone();
            (self.path, self.bars) = (Some(path), true);
        }
        let word = (!ok).then(|| tr("It could not be saved"));
        if self.word != word {
            (self.word, self.bars) = (word, true);
        }
        ok
    }
    /// Before another one comes, or the window goes.
    fn keep_all(&mut self) -> bool {
        self.finish();
        let ok = self.save();
        if let Some(p) = &self.path {
            self.keep.views.retain(|v| v.0 != *p);
            self.keep.views.insert(0, (p.clone(), self.view.at.0, self.view.at.1, self.view.z));
            self.keep.views.truncate(60);
        }
        let _ = store::save(&Keep::file(), &self.keep);
        ok
    }
    /// Somebody else has written the file since.
    fn look_again(&mut self, e: &Env) {
        let Some(p) = self.path.clone() else { return };
        let now = written(&p);
        if now.is_some() && now != self.stamp && self.saved == self.b.turn {
            let v = self.view;
            if self.load(e, &p) {
                self.view = v;
            }
        }
    }
    fn rename(&mut self, to: &str) {
        let to: String = to.trim().chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
        let to = to.trim().trim_end_matches('.');
        if to.is_empty() || to == self.name {
            return;
        }
        if let Some(p) = &self.path {
            let new = Path::new(p).with_file_name(format!("{to}.{EXT}"));
            // Only the case of the letters may differ from a file that is there.
            if new.exists() && !to.eq_ignore_ascii_case(&self.name) || std::fs::rename(p, &new).is_err() {
                self.word = Some(tr("A board with that name already exists"));
                return;
            }
            let new = new.to_string_lossy().into_owned();
            self.keep.last = new.clone();
            self.path = Some(new);
        }
        self.name = to.into();
        self.titled();
    }

    // Where everything is.

    fn touched(&mut self) {
        (self.dirty, self.marks, self.bars) = (true, true, true);
        self.s.timer(2, Some(900));
    }
    /// Everything on the board, in the middle of the window, but not nearer than `most`.
    fn whole(&self, most: f32) -> (At, f32) {
        let ids: Vec<String> = self.b.seen().filter(|t| t.kind != Kind::Other).map(|t| t.id.clone()).collect();
        self.around(&ids, most)
    }
    fn around(&self, ids: &[String], most: f32) -> (At, f32) {
        let (w, h) = self.view.size;
        let Some(r) = self.b.around(ids) else { return ((-w / 2.0, -h / 2.0), 1.0) };
        // The bars at the top and below take some of it.
        let (pw, ph) = ((w - 80.0).max(100.0), (h - TOP - 120.0).max(100.0));
        let z = (pw / r.w.max(1.0)).min(ph / r.h.max(1.0)).clamp(LEAST, most);
        ((r.cx() - w / 2.0 / z, r.cy() - (TOP + 20.0 + ph / 2.0) / z), z)
    }
    fn go(&mut self, to: (At, f32)) {
        self.glide = Some(Glide { from: self.view, to, since: Instant::now() });
        self.s.timer(5, Some(8));
    }
    fn goal(&self) -> (At, f32) {
        self.glide.as_ref().map_or((self.view.at, self.view.z), |g| g.to)
    }
    /// Nearer or further, with this place of the window staying where it is.
    fn zoom(&mut self, z: f32, at: At, soft: bool) {
        let (was, old) = self.goal();
        let mut z = z.clamp(LEAST, MOST);
        if (z - 1.0).abs() < 0.03 {
            z = 1.0;
        }
        let to = (was.0 + at.0 / old - at.0 / z, was.1 + at.1 / old - at.1 / z);
        self.see(to, z, soft);
    }
    fn see(&mut self, at: At, z: f32, soft: bool) {
        if soft {
            return self.go((at, z));
        }
        if z != self.view.z {
            self.calm = false;
            self.s.timer(6, Some(140));
        }
        (self.view.at, self.view.z, self.glide) = (at, z, None);
        (self.dirty, self.marks) = (true, true);
        self.bars = true;
    }
    fn glides(&mut self) {
        let Some(g) = &self.glide else { return self.s.timer(5, None) };
        let t = (g.since.elapsed().as_secs_f32() / 0.2).min(1.0);
        let k = 1.0 - (1.0 - t).powi(3);
        let (a, (to, z)) = (g.from, g.to);
        let zoomed = (z / a.z - 1.0).abs() > 0.001;
        let now = if zoomed {
            // One place stays where it is on the screen, as if one bent down to it.
            let q = a.z * (z / a.z).powf(k);
            let pin = |a0: f32, a1: f32| (a0 * a.z - a1 * z) / (a.z - z);
            let one = |a0: f32, a1: f32| {
                let p = pin(a0, a1);
                p - (p - a0) * a.z / q
            };
            ((one(a.at.0, to.0), one(a.at.1, to.1)), q)
        } else {
            ((a.at.0 + (to.0 - a.at.0) * k, a.at.1 + (to.1 - a.at.1) * k), z)
        };
        (self.view.at, self.view.z) = if t >= 1.0 { (to, z) } else { now };
        if t >= 1.0 {
            self.glide = None;
            self.s.timer(5, None);
            self.calm = true;
        } else if zoomed {
            self.calm = false;
        }
        (self.dirty, self.marks) = (true, true);
        self.bars |= zoomed;
    }
    fn reach(&self) -> f32 {
        REACH / self.view.z
    }

    // Writing.

    /// Break the lines anew, and let the shape around them grow if it has to.
    fn fit(&mut self, e: &Env, id: &str) {
        let Some(t) = self.b.find(id).cloned() else { return };
        let sh = &e.gfx.shared;
        let w = match &t.within {
            Some(w) => Some(self.b.room(w)),
            None => t.narrow.then_some(t.r.w),
        };
        let size = canvas::measure(sh, &t.full, t.font, t.size, t.lead, w);
        let text = match w {
            Some(_) => canvas::lay(sh, &t.full, t.font, t.size, t.lead, w, t.align).map_or(t.full.clone(), |l| l.broken()),
            None => t.full.clone(),
        };
        if let Some(w) = &t.within {
            let more = size.1 - self.b.height(w);
            if more > 0.5 {
                let k = self.b.height(w).max(1.0);
                let high = self.b.find(w).map_or(0.0, |s| s.r.h);
                // In an oval only a part of the height is for the text.
                let more = if self.b.find(w).is_some_and(|s| s.kind == Kind::Box) { more } else { more * (high / k).clamp(1.0, 2.5) };
                self.b.change(std::slice::from_ref(w), |s| s.r.h += more);
            }
        }
        self.b.set_text(id, &t.full, &text, size);
    }
    fn fit_labels(&mut self, e: &Env, ids: &[String]) {
        let v: Vec<String> = self.b.seen().filter(|t| t.kind == Kind::Text && (ids.contains(&t.id) || t.within.as_ref().is_some_and(|w| ids.contains(w)))).map(|t| t.id.clone()).collect();
        v.iter().for_each(|t| self.fit(e, t));
    }
    fn type_in(&mut self, id: String, was: State, all: bool) {
        let Some(t) = self.b.find(&id) else { return };
        let mut b = TextBox::new(&t.full);
        if all {
            b.select_all();
        }
        self.chosen = vec![t.within.clone().unwrap_or(id.clone())];
        self.typing = Some(Typing { id, t: b, was, x: None });
        self.touched();
    }
    /// Write in this, whatever it is.
    fn write_in(&mut self, e: &Env, id: &str) {
        let Some(t) = self.b.find(id).cloned() else { return };
        let was = self.b.things.clone();
        self.b.note();
        match t.kind {
            Kind::Text => self.type_in(t.id.clone(), was, false),
            k if k.holds() => {
                let label = match self.b.label(id) {
                    Some(l) => l.id.clone(),
                    None => {
                        let ink = if t.ink == NONE { INKS[0].to_string() } else { t.ink.clone() };
                        let p = Pen { ink, ..self.keep.pen.clone() };
                        let mut l = Thing::new(Kind::Text, rect(t.r.cx(), t.r.cy(), 1.0, 1.0), &p, &mut self.b.random);
                        (l.within, l.align, l.angle) = (Some(t.id.clone()), 0, t.angle);
                        let l = self.b.add(l);
                        self.fit(e, &l);
                        l
                    }
                };
                self.type_in(label, was, false);
            }
            _ => self.b.settle(),
        }
    }
    fn write_at(&mut self, e: &Env, at: At) {
        let was = self.b.things.clone();
        self.b.note();
        let p = self.keep.pen.clone();
        let t = Thing::new(Kind::Text, rect(at.0, at.1 - p.size * 0.62, 1.0, p.size * 1.25), &p, &mut self.b.random);
        let id = self.b.add(t);
        self.fit(e, &id);
        self.type_in(id, was, false);
    }
    fn typed(&mut self, e: &Env, f: impl FnOnce(&mut TextBox)) {
        let Some(t) = &mut self.typing else { return };
        let old = t.t.text.clone();
        f(&mut t.t);
        t.x = None;
        let (id, new) = (t.id.clone(), t.t.text.clone());
        if old != new {
            self.b.change(std::slice::from_ref(&id), |t| t.full = new.clone());
            self.fit(e, &id);
            self.s.timer(2, Some(900));
        }
        (self.dirty, self.marks) = (true, true);
    }
    /// Nothing is half done any more.
    fn finish(&mut self) {
        if let Some(t) = self.naming.take() {
            self.rename(&t.text);
            self.bars = true;
        }
        if let Some(g) = self.grab.take() {
            if g.was().is_some() || matches!(g, Grab::Erase) {
                self.b.settle();
            }
            self.grip = None;
        }
        let Some(t) = self.typing.take() else { return };
        let old = t.was.iter().find(|w| w.id == t.id);
        if t.t.text.trim().is_empty() {
            let card = self.b.find(&t.id).and_then(|l| l.within.clone());
            self.b.remove(std::slice::from_ref(&t.id));
            if card.is_none() {
                self.chosen.clear();
            }
        } else if old.is_some_and(|o| o.full == t.t.text) {
            self.b.things = t.was;
        }
        self.b.settle();
        self.touched();
    }
    /// The writing as it is on the screen: its lines, and where on the board they begin.
    fn written(&self, e: &Env) -> Option<(rancor_compose::Laid<'static>, At, Rc<Thing>)> {
        let t = self.b.find(&self.typing.as_ref()?.id)?.clone();
        let w = match &t.within {
            Some(w) => Some(self.b.room(w)),
            None => t.narrow.then_some(t.r.w),
        };
        let l = canvas::lay(&e.gfx.shared, &t.full, t.font, t.size, t.lead, w, t.align)?;
        let x = w.map_or(t.r.x, |w| if t.within.is_some() { t.r.cx() - w / 2.0 } else { t.r.x });
        Some((l, (x, t.r.y), t))
    }
    fn place_caret(&mut self, e: &Env, at: At, select: bool, word: bool) {
        let Some((l, o, t)) = self.written(e) else { return };
        let p = turned(at, t.center(), -t.angle);
        let to = l.near(p.0 - o.0, p.1 - o.1);
        if let Some(y) = &mut self.typing {
            y.t.place(to, select);
            if word {
                y.t.go(Move::WordRight, false);
                y.t.go(Move::WordLeft, true);
            }
            y.x = None;
        }
        self.marks = true;
    }

    // What is chosen.

    fn choose(&mut self, v: Vec<String>) {
        if self.chosen != v {
            self.chosen = v;
            (self.marks, self.bars) = (true, true);
        }
    }
    /// The chosen ones that count: what is written in something goes with that.
    fn mine(&self) -> Vec<Rc<Thing>> {
        self.b.seen().filter(|t| self.chosen.contains(&t.id)).cloned().collect()
    }
    fn restyle_with(&mut self, e: &Env, f: impl Fn(&mut Pen)) {
        f(&mut self.keep.pen);
        let ids = self.b.with_labels(&self.chosen);
        if ids.is_empty() {
            self.bars = true;
            return;
        }
        let quiet = self.typing.is_some();
        if !quiet {
            self.b.note();
        }
        let shapes: Vec<(String, bool)> = self.b.seen().filter(|t| ids.contains(&t.id)).map(|t| (t.id.clone(), t.ink == NONE)).collect();
        self.b.change(&ids, |t| {
            let mut p = t.pen();
            f(&mut p);
            // A card has no line around it, and does not get one because its text turns red.
            if shapes.iter().any(|s| s.0 == t.id && s.1) {
                p.ink = NONE.into();
            }
            let round = t.round;
            t.wear(&p);
            if t.kind == Kind::Text {
                t.round = round;
            }
        });
        let all = self.chosen.clone();
        self.fit_labels(e, &all);
        if !quiet {
            self.b.settle();
        }
        self.touched();
    }
    /// What the panel shows: how the first of the chosen ones looks, or how the next one will.
    fn look(&self) -> Pen {
        let Some(t) = self.mine().into_iter().next() else { return self.keep.pen.clone() };
        let mut p = t.pen();
        if let Some(l) = self.b.label(&t.id) {
            (p.size, p.font) = (l.size, l.font);
            if p.ink == NONE {
                p.ink = l.ink.clone();
            }
        }
        p
    }

    // Doing things.

    fn act(&mut self, e: &mut Env, a: Act) -> Result<()> {
        let mid = (self.view.size.0 / 2.0, self.view.size.1 / 2.0);
        if !matches!(a, Act::Ink(_) | Act::Size(_) | Act::Font(_) | Act::Nearer(_) | Act::Zoom | Act::Align(_)) {
            self.finish();
        }
        match a {
            Act::Shut => {
                if self.keep_all() {
                    e.wishes.push(Wish::Unboard);
                }
            }
            Act::Big => self.s.command(if self.s.big() { SC_RESTORE } else { SC_MAXIMIZE }),
            Act::Boards => {
                let mut v = vec![entry(g::ADD, tr("New board"), "Ctrl+N", Act::New), entry(g::OPEN, tr("Open…"), "Ctrl+O", Act::Find)];
                let all = boards();
                if !all.is_empty() {
                    v.push(Entry::Line);
                    v.extend(all.iter().take(14).map(|(p, _)| {
                        let p = p.to_string_lossy();
                        tick(self.path.as_deref() == Some(&p), &stem(Path::new(&*p)), Act::Open(p.into_owned()))
                    }));
                }
                if self.path.is_some() {
                    v.extend([
                        Entry::Line,
                        entry(g::EDIT, tr("Rename"), "F2", Act::Name),
                        entry(g::FOLDER, tr("Show in Files"), "", Act::Reveal),
                        entry(g::DELETE, tr("Move to the bin"), "", Act::Bin),
                    ]);
                }
                let at = self.top.spots.iter().find(|s| s.act == Act::Boards).map_or((86.0, 40.0), |s| (s.r.x, s.r.bottom() + 6.0));
                return self.pop(e, at, false, v);
            }
            Act::Share => {
                let mut v = vec![
                    entry(g::COPY, tr("Copy as a picture"), "Ctrl+Shift+C", Act::CopyPicture),
                    entry(g::SAVE, tr("Save as a picture"), "Ctrl+Shift+S", Act::SavePicture),
                    entry(g::FILE, tr("Save as a PDF"), "", Act::SavePdf),
                ];
                if crate::win::there() {
                    v.push(entry(g::PHONE, tr("To the phone"), "", Act::Phone));
                }
                let at = self.top.spots.iter().find(|s| s.act == Act::Share).map_or((self.s.w - 12.0, 40.0), |s| (s.r.right(), s.r.bottom() + 6.0));
                return self.pop(e, at, true, v);
            }
            Act::Name => {
                let mut t = TextBox::new(&self.name);
                t.select_all();
                (self.naming, self.word, self.bars) = (Some(t), None, true);
            }
            Act::Tool(t) => {
                self.tool = t;
                if t.draws() || t == Eraser {
                    self.choose(vec![]);
                }
                (self.bars, self.marks) = (true, true);
            }
            Act::Picture => {
                let (h, link) = (self.h(), e.link.clone());
                util::thread("pick", move || {
                    let Some(f) = crate::pick::file(crate::pick::Kind::Picture) else { return };
                    link.send(move |a| {
                        if let Some(p) = a.paper.as_mut().filter(|p| p.h() == h) {
                            p.put_files(&a.env, &[f], None);
                        }
                    });
                });
            }
            Act::Undo | Act::Redo => {
                if if a == Act::Undo { self.b.undo() } else { self.b.redo() } {
                    self.chosen.retain(|c| self.b.find(c).is_some());
                    self.read_pictures(e);
                    self.touched();
                }
            }
            Act::Nearer(on) => {
                let z = self.goal().1;
                self.zoom(if on { z * 1.25 } else { z / 1.25 }, mid, true);
            }
            Act::Zoom => self.zoom(1.0, mid, true),
            Act::Fit => {
                let to = if self.chosen.is_empty() { self.whole(1.5) } else { self.around(&self.chosen, 1.5) };
                self.go(to);
            }
            Act::Ink(i) => self.restyle_with(e, |p| p.ink = INKS[i].into()),
            Act::Back(i) => self.restyle_with(e, |p| p.back = BACKS[i].into()),
            Act::Fill(f) => self.restyle_with(e, |p| p.fill = f),
            Act::Wide(i) => self.restyle_with(e, |p| p.wide = WIDTHS[i]),
            Act::Dash(d) => self.restyle_with(e, |p| p.dash = d),
            Act::Rough(on) => self.restyle_with(e, |p| p.rough = on as u8 as f32),
            Act::Round(on) => self.restyle_with(e, |p| p.round = on),
            Act::Size(i) => self.restyle_with(e, |p| p.size = SIZES[i]),
            Act::Font(f) => self.restyle_with(e, |p| p.font = f),
            Act::Align(n) => {
                let ids = self.b.with_labels(&self.chosen);
                self.b.note();
                self.b.change(&ids, |t| t.align = if t.kind == Kind::Text { n } else { t.align });
                self.b.settle();
                self.touched();
            }
            Act::Tip(end) => {
                self.b.note();
                let ids = self.chosen.clone();
                let ways = [None, Some("arrow"), Some("triangle"), Some("dot"), Some("bar")];
                self.b.change(&ids, |t| {
                    if matches!(t.kind, Kind::Arrow | Kind::Line) {
                        let i = ways.iter().position(|w| *w == t.tips[end].as_deref()).unwrap_or(0);
                        t.tips[end] = ways[(i + 1) % ways.len()].map(String::from);
                    }
                });
                self.touched();
            }
            Act::Order(up) => {
                self.b.note();
                self.b.raise(&self.chosen, up);
                self.touched();
            }
            Act::Group(on) => {
                if on && self.chosen.len() < 2 || !on && !self.b.grouped(&self.chosen) {
                    return Ok(());
                }
                self.b.note();
                self.b.group(&self.chosen, on);
                self.touched();
            }
            Act::Double => {
                if !self.chosen.is_empty() {
                    self.b.note();
                    self.chosen = self.b.double(&self.chosen, (20.0, 20.0));
                    self.touched();
                }
            }
            Act::Delete => {
                if !self.chosen.is_empty() {
                    self.b.note();
                    let v = std::mem::take(&mut self.chosen);
                    self.b.remove(&v);
                    self.touched();
                }
            }
            Act::Lock => {
                self.b.note();
                let ids = self.b.with_labels(&self.chosen);
                self.b.change(&ids, |t| t.locked = true);
                self.chosen.clear();
                self.touched();
            }
            Act::Unlock => {
                self.b.note();
                let ids: Vec<String> = self.b.seen().filter(|t| t.locked).map(|t| t.id.clone()).collect();
                self.b.change(&ids, |t| t.locked = false);
                self.chosen = ids;
                self.touched();
            }
            Act::Copy | Act::Cut => {
                if !self.chosen.is_empty() && clipboard::write(self.h(), &Clip::Text(self.b.copy(&self.chosen))) && a == Act::Cut {
                    return self.act(e, Act::Delete);
                }
            }
            Act::Paste => self.paste(e),
            Act::All => {
                let v = self.b.all();
                self.tool = Select;
                self.choose(v);
            }
            Act::New => {
                if self.keep_all() {
                    self.fresh();
                }
            }
            Act::Open(p) => self.open(e, &p),
            Act::Follow(l) => match core::goal(&l) {
                Some(Goal::Web(l)) => util::thread("open", move || _ = util::open(&l)),
                // What would run is only shown where it lies.
                Some(Goal::Place(p)) if !Path::new(&p).is_dir() && rancor_core::hands::shows(&listing::extension(&p)) && Path::new(&p).is_file() => {
                    if listing::extension(&p) == EXT {
                        self.open(e, &p);
                    } else {
                        util::thread("open", move || super::open_file(&p));
                    }
                }
                Some(Goal::Place(p)) if Path::new(&p).exists() => e.wishes.push(Wish::Window(p)),
                g => {
                    let word = if g.is_some() { tr("It is not there any more") } else { tr("Only web links and local files open from here") };
                    self.tell(word);
                }
            },
            Act::Find => {
                let (h, link) = (self.h(), e.link.clone());
                util::thread("pick", move || {
                    let Some(f) = crate::pick::file(crate::pick::Kind::Board) else { return };
                    link.send(move |a| {
                        if let Some(p) = a.paper.as_mut().filter(|p| p.h() == h) {
                            let _ = p.act(&mut a.env, Act::Open(f));
                        }
                    });
                });
            }
            Act::CopyPicture | Act::SavePicture | Act::SavePdf | Act::Phone => self.as_picture(e, a)?,
            Act::Reveal => {
                if let Some(p) = &self.path {
                    let p = p.clone();
                    e.wishes.push(Wish::Window(p));
                }
            }
            Act::Bin => {
                if let Some(p) = self.path.take() {
                    self.keep.views.retain(|v| v.0 != p);
                    let next = boards().into_iter().map(|b| b.0.to_string_lossy().into_owned()).find(|b| *b != p);
                    folder::work(self.h(), folder::Job::Bin(vec![p]), |_| {});
                    self.saved = self.b.turn;
                    self.fresh();
                    if let Some(n) = next {
                        self.load(e, &n);
                    }
                }
            }
        }
        Ok(())
    }
    fn tell(&mut self, word: &'static str) {
        (self.word, self.bars) = (Some(word), true);
        self.s.timer(7, Some(2600));
    }
    /// What is chosen, or everything, as a picture on its own paper.
    fn as_picture(&mut self, e: &Env, to: Act) -> Result<()> {
        let ids = self.b.with_labels(&self.chosen);
        let v: State = self.b.seen().filter(|t| ids.is_empty() || ids.contains(&t.id)).cloned().collect();
        let Some(b) = bounds(&v) else { return Ok(()) };
        let b = b.inset(-24.0, -24.0);
        let k = 2.0f32.min(7800.0 / b.w.max(b.h));
        let dark = std::mem::replace(&mut self.canvas.arts.dark, false);
        let p = self.canvas.arts.picture(&e.gfx, &v, b, k, Some(shade(&self.b.paper(), false)));
        self.canvas.arts.dark = dark;
        let (w, h, bgra) = p?;
        let p = Pixels { w, h, bgra };
        let dir = if to == Act::Phone { std::env::temp_dir().join("rancor-board") } else { self.path.as_ref().and_then(|p| Path::new(p).parent().map(Path::to_path_buf)).unwrap_or_else(home) };
        let _ = std::fs::create_dir_all(&dir);
        let free = |ext: &str| dir.join(listing::free_name(&self.name, ext, |n| dir.join(n).exists()));
        let (ok, word) = match to {
            Act::CopyPicture => (clipboard::write(self.h(), &Clip::Image(p)), tr("Copied")),
            Act::SavePdf => {
                let (h, link, to) = (self.h(), e.link.clone(), free("pdf"));
                util::thread("pdf", move || {
                    let png = std::env::temp_dir().join(format!("rancor-board-{}.png", std::process::id()));
                    let book = Book { files: vec![(png.to_string_lossy().into_owned(), String::new())], ..Default::default() };
                    let ok = image::save_png(&png, &p).is_ok() && paper::write(&book, &to, &|_| true).is_ok();
                    let _ = std::fs::remove_file(&png);
                    link.send(move |a| {
                        if let Some(p) = a.paper.as_mut().filter(|p| p.h() == h) {
                            p.tell(if ok { tr("Saved beside the board") } else { tr("That did not work") });
                        }
                    });
                });
                return Ok(());
            }
            Act::Phone => {
                // The phone fetches it in its own time, so it stays there until the next one of this name.
                let to = dir.join(format!("{}.png", self.name));
                let ok = image::save_png(&to, &p).is_ok() && craft::hand(&craft::Craft::Phone, &[to.to_string_lossy().into_owned()]);
                (ok, tr("Your phone can fetch it now"))
            }
            _ => (image::save_png(&free("png"), &p).is_ok(), tr("Saved beside the board")),
        };
        self.tell(if ok { word } else { tr("That did not work") });
        Ok(())
    }
    /// The middle of what is seen, or where the pointer is.
    fn here(&self) -> At {
        let (x, y) = self.pointer;
        let (w, h) = self.view.size;
        let on = x > 20.0 && y > TOP && x < w - 20.0 && y < h - ROW - 20.0;
        self.view.world(if on { (x, y) } else { (w / 2.0, h / 2.0) })
    }
    fn paste(&mut self, e: &Env) {
        let at = self.here();
        match clipboard::read(self.h()) {
            Some(Clip::Text(s)) => {
                self.b.note();
                let one = s.trim();
                if matches!(core::goal(one), Some(Goal::Web(_))) && !one.contains(char::is_whitespace) {
                    let id = self.card(e, &core::called(one), one, 3, at);
                    self.chosen = vec![id];
                } else if let Some(v) = self.b.paste(&s, at) {
                    self.chosen = v;
                    self.read_pictures(e);
                } else {
                    let p = self.keep.pen.clone();
                    let mut t = Thing::new(Kind::Text, rect(at.0, at.1, 1.0, 1.0), &p, &mut self.b.random);
                    let s: String = s.replace("\r\n", "\n").trim_end().chars().take(20_000).collect();
                    // Long lines of a text from elsewhere would run over half the board.
                    let (w, _) = canvas::measure(&e.gfx.shared, &s, t.font, t.size, t.lead, None);
                    t.full = s;
                    if w > 640.0 {
                        (t.narrow, t.r.w) = (true, 640.0);
                    }
                    let id = self.b.add(t);
                    self.fit(e, &id);
                    self.chosen = vec![id];
                }
                self.tool = Select;
                self.touched();
            }
            Some(Clip::Files(f)) => self.put_files(e, &f, Some(at)),
            Some(Clip::Png(b)) => {
                if let Ok(p) = image::decode(&b, 0) {
                    self.put_picture(e, "image/png", &b, (p.w, p.h), at);
                }
            }
            Some(Clip::Image(p)) => {
                if let Ok(b) = image::jpeg(&p) {
                    self.put_picture(e, "image/jpeg", &b, (p.w, p.h), at);
                }
            }
            None => {}
        }
    }
    fn put_picture(&mut self, e: &Env, kind: &str, bytes: &[u8], (w, h): (u32, u32), at: At) {
        // As large as it is, but never larger than what one sees of the board.
        let (w, h) = (w as f32 / self.view.k, h as f32 / self.view.k);
        let a = self.view.area();
        let k = (a.w * 0.6 / w).min(a.h * 0.6 / h).min(1.0);
        self.b.note();
        let id = self.b.picture(kind, &base64(bytes), rect(at.0 - w * k / 2.0, at.1 - h * k / 2.0, w * k, h * k));
        self.chosen = vec![id];
        self.tool = Select;
        self.read_pictures(e);
        self.touched();
    }
    /// A card that opens something.
    fn card(&mut self, e: &Env, name: &str, link: &str, back: usize, at: At) -> String {
        let look = Pen { ink: NONE.into(), back: BACKS[back].into(), fill: Fill::Solid, rough: 0.0, wide: 1.0, round: true, ..self.keep.pen.clone() };
        let (w, h) = (220.0, 96.0);
        let mut t = Thing::new(Kind::Box, rect(at.0 - w / 2.0, at.1 - h / 2.0, w, h), &look, &mut self.b.random);
        t.link = Some(link.to_string()).filter(|l| !l.is_empty());
        let id = self.b.add(t);
        let p = Pen { ink: INKS[0].into(), size: SIZES[0], ..self.keep.pen.clone() };
        let mut l = Thing::new(Kind::Text, rect(at.0, at.1, 1.0, 1.0), &p, &mut self.b.random);
        (l.within, l.align, l.full) = (Some(id.clone()), 0, name.into());
        let l = self.b.add(l);
        self.fit(e, &l);
        id
    }
    fn put_files(&mut self, e: &Env, files: &[String], at: Option<At>) {
        let mut at = at.unwrap_or_else(|| self.here());
        let mut cards = vec![];
        for f in files.iter().take(40) {
            let ext = listing::extension(f);
            if ext == EXT && files.len() == 1 {
                return self.open(e, f);
            }
            let Ok(size) = image::size(f) else {
                if cards.is_empty() {
                    self.b.note();
                }
                let link = core::link_to(f);
                // What lies on another computer gets a card with its name, but nothing to press.
                let link = if core::goal(&link).is_some() { link.as_str() } else { "" };
                let name = f.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(f);
                cards.push(self.card(e, name, link, if Path::new(f).is_dir() { 4 } else { 6 }, at));
                at.1 += 112.0;
                continue;
            };
            let kind = match ext.as_str() {
                "png" => "image/png",
                "gif" => "image/gif",
                "webp" => "image/webp",
                _ => "image/jpeg",
            };
            let own = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp");
            let small = std::fs::metadata(f).is_ok_and(|m| m.len() < 3_000_000);
            // Photos are made smaller, or the file of the board would be larger than all it shows.
            let made = if own && small { std::fs::read(f).ok().map(|b| (kind, b, size)) } else { image::load(f, 2400).ok().and_then(|p| Some(("image/jpeg", image::jpeg(&p).ok()?, (p.w, p.h)))) };
            if let Some((kind, b, size)) = made {
                self.put_picture(e, kind, &b, size, at);
                at = (at.0 + 30.0 / self.view.z, at.1 + 30.0 / self.view.z);
            }
        }
        if !cards.is_empty() {
            self.chosen = cards;
            self.tool = Select;
            self.touched();
        }
    }
    /// The small sign on what has a link, on the screen.
    fn badge(&self, t: &Thing) -> Option<At> {
        t.link.as_ref()?;
        let q = self.view.seen(t.r);
        let on = q.w > 56.0 && q.h > 34.0 && q.x < self.view.size.0 && q.right() > 0.0 && q.y < self.view.size.1 && q.bottom() > 0.0;
        on.then(|| turned((q.right() - 15.0, q.y + 15.0), (q.cx(), q.cy()), t.angle))
    }
    fn badge_at(&self, (x, y): At) -> Option<(String, Rect)> {
        if self.typing.is_some() || !matches!(self.tool, Select | Hand) || !self.on_paper() {
            return None;
        }
        let v: Vec<_> = self.b.seen().filter(|t| t.link.is_some()).collect();
        v.iter().rev().find_map(|t| {
            let c = self.badge(t).filter(|c| (c.0 - x).hypot(c.1 - y) < 13.0)?;
            // Something else may lie on top of it.
            let top = self.b.hit(self.view.world((x, y)), 0.0).is_none_or(|h| h == t.id);
            top.then(|| (t.link.clone().unwrap(), rect(c.0 - 13.0, c.1 - 13.0, 26.0, 26.0)))
        })
    }
    /// One more of the same beside it, with an arrow from here to there.
    fn grow(&mut self, e: &Env, k: VIRTUAL_KEY) {
        let [id] = &self.chosen[..] else { return };
        let Some(t) = self.b.find(id).filter(|t| t.kind.holds()).cloned() else { return };
        let (dx, dy) = match k {
            VK_LEFT => (-t.r.w - 90.0, 0.0),
            VK_UP => (0.0, -t.r.h - 90.0),
            VK_DOWN => (0.0, t.r.h + 90.0),
            _ => (t.r.w + 90.0, 0.0),
        };
        self.b.note();
        let mut r = t.r.offset(dx, dy);
        // Beside those that are there already.
        for _ in 0..40 {
            if !self.b.seen().any(|o| o.kind.holds() && o.r.meets(&r)) {
                break;
            }
            r = if dx != 0.0 { r.offset(0.0, t.r.h + 30.0) } else { r.offset(t.r.w + 30.0, 0.0) };
        }
        let n = Thing::new(t.kind, r, &t.pen(), &mut self.b.random);
        let n = self.b.add(n);
        let ink = if t.ink == NONE { INKS[0].into() } else { t.ink.clone() };
        let mut a = Thing::new(Kind::Arrow, Rect::default(), &Pen { ink, back: NONE.into(), ..t.pen() }, &mut self.b.random);
        a.points = vec![t.center(), (r.cx(), r.cy())];
        let a = self.b.add(a);
        self.b.attach(&a, 0, Some(t.id.clone()));
        self.b.attach(&a, 1, Some(n.clone()));
        self.choose(vec![n.clone()]);
        self.touched();
        let (_, z) = self.goal();
        let q = self.view.seen(r);
        if q.x < 20.0 || q.y < TOP + 10.0 || q.right() > self.view.size.0 - 20.0 || q.bottom() > self.view.size.1 - 90.0 {
            let (w, h) = self.view.size;
            self.go(((r.cx() - w / 2.0 / z, r.cy() - h / 2.0 / z), z));
        }
        let _ = e;
    }

    // Menus.

    fn pop(&mut self, e: &Env, at: At, right: bool, v: Vec<Entry<Act>>) -> Result<()> {
        self.close_menu(e)?;
        let m = Menu::open(e, &self.s, at, right, v)?;
        kit::above(&self.s.root, &m.glass.root)?;
        self.menu = Some(m);
        self.hover.hide(Duration::ZERO)?;
        self.bars = true;
        Ok(())
    }
    fn close_menu(&mut self, e: &Env) -> Result<()> {
        if let Some(m) = self.menu.take() {
            m.leave(e.motion.content_out())?;
            self.gone.push(m);
            self.s.timer(4, Some(260));
            self.bars = true;
        }
        Ok(())
    }
    fn context(&mut self, e: &Env, at: At) -> Result<()> {
        self.finish();
        let on = self.b.hit(self.view.world(at), self.reach());
        if let Some(h) = &on {
            if !self.chosen.contains(h) {
                let v = self.b.whole(std::slice::from_ref(h));
                self.choose(v);
            }
        } else {
            self.choose(vec![]);
        }
        let v = if on.is_some() {
            let mut v = vec![
                entry(g::CUT, tr("Cut"), "Ctrl+X", Act::Cut),
                entry(g::COPY, tr("Copy"), "Ctrl+C", Act::Copy),
                entry(g::ADD, tr("Duplicate"), "Ctrl+D", Act::Double),
                entry(g::PICTURE, tr("Copy as a picture"), "Ctrl+Shift+C", Act::CopyPicture),
                Entry::Line,
                entry('\u{E74A}', tr("Bring to front"), "Ctrl+]", Act::Order(true)),
                entry('\u{E74B}', tr("Send to back"), "Ctrl+[", Act::Order(false)),
            ];
            if self.b.grouped(&self.chosen) {
                v.push(entry(g::ALL, tr("Ungroup"), "Ctrl+Shift+G", Act::Group(false)));
            } else if self.chosen.len() > 1 {
                v.push(entry(g::ALL, tr("Group"), "Ctrl+G", Act::Group(true)));
            }
            if let Some(l) = on.as_ref().and_then(|h| self.b.find(h)).and_then(|t| t.link.clone()) {
                v.splice(0..0, [entry('\u{E8A7}', tr("Open"), "", Act::Follow(l)), Entry::Line]);
            }
            v.extend([entry(g::LOCK, tr("Lock in place"), "", Act::Lock), Entry::Line, entry(g::DELETE, tr("Delete"), "Del", Act::Delete)]);
            v
        } else {
            let mut v = vec![entry(g::PASTE, tr("Paste"), "Ctrl+V", Act::Paste), entry(g::ALL, tr("Select all"), "Ctrl+A", Act::All), entry(g::ZOOM, tr("Show everything"), "Shift+1", Act::Fit)];
            if self.b.seen().any(|t| t.locked) {
                v.push(entry(g::LOCK, tr("Unlock everything"), "", Act::Unlock));
            }
            v
        };
        self.pop(e, at, false, v)
    }

    // What happens.

    pub fn event(&mut self, e: &mut Env, ev: Ev) -> Result<()> {
        match ev {
            Ev::Size => {
                if self.s.measure() {
                    self.close_menu(e)?;
                    (self.view.size, self.view.k) = ((self.s.w, self.s.hgt), self.s.scale);
                    if !self.s.big() {
                        self.keep.size = (self.s.w, self.s.hgt);
                    }
                    self.dotted.0 = 0.0;
                    (self.dirty, self.bars, self.marks) = (true, true, true);
                }
            }
            Ev::Active(on) => {
                (self.active, self.bars) = (on, true);
                if on {
                    self.look_again(e);
                } else {
                    self.close_menu(e)?;
                    self.save();
                }
            }
            Ev::Close => self.act(e, Act::Shut)?,
            Ev::Timer(2) => {
                // Not in the middle of a movement.
                if self.grab.is_none() {
                    self.save();
                } else {
                    self.s.timer(2, Some(900));
                }
            }
            Ev::Timer(4) => {
                self.s.timer(4, None);
                for m in self.gone.drain(..) {
                    self.s.root.Children()?.Remove(&m.glass.root)?;
                }
            }
            Ev::Timer(5) => self.glides(),
            Ev::Timer(6) => {
                self.s.timer(6, None);
                (self.calm, self.dirty) = (true, true);
            }
            Ev::Timer(7) => {
                self.s.timer(7, None);
                (self.word, self.bars) = (None, true);
            }
            Ev::Timer(8) => {
                self.s.timer(8, None);
                self.neat(e);
            }
            Ev::Leave => {
                self.hover.hide(Duration::from_millis(80))?;
                self.pointer = (-1.0, -1.0);
                if let Some(m) = &mut self.menu {
                    m.hover(e, &self.s, None)?;
                }
                if self.said.take().is_some() || self.aim.take().is_some() || std::mem::take(&mut self.over_lights) {
                    self.bars = true;
                }
            }
            Ev::Move(x, y) => {
                self.pointer = self.s.point(x, y);
                self.moved(e)?;
            }
            Ev::Press(b, x, y, twice) => {
                self.pointer = self.s.point(x, y);
                self.pressed(e, b, twice)?;
            }
            Ev::Release(b, x, y) => {
                self.pointer = self.s.point(x, y);
                self.released(e, b)?;
            }
            Ev::Lost => {
                if self.grab.is_some() {
                    self.let_go(e);
                }
                (self.press, self.other) = (None, None);
            }
            Ev::Wheel(d, x, y) => {
                self.pointer = self.s.point(x, y);
                // The wheel of a mouse goes in steps; fingers on a pad do not, and want to be followed at once.
                let steps = d % 120 == 0;
                if held(VK_CONTROL) {
                    let z = self.goal().1 * 1.0015f32.powi(d);
                    self.zoom(z, self.pointer, steps);
                } else if held(VK_SHIFT) {
                    self.roll((d as f32, 0.0), steps);
                } else {
                    self.roll((0.0, d as f32), steps);
                }
            }
            Ev::Pinch(by, x, y) => {
                self.pointer = self.s.point(x, y);
                self.zoom(self.goal().1 * by, self.pointer, false);
            }
            Ev::Side(d) => self.roll((-d as f32, 0.0), d % 120 == 0),
            Ev::Drag(at) => super::drag::answer(at.is_some(), false),
            Ev::Drop(v, _, x, y) => {
                let at = self.view.world(self.s.point(x, y));
                self.finish();
                self.put_files(e, &v, Some(at));
            }
            Ev::Char(c) => {
                if held(VK_CONTROL) && !held(VK_MENU) || c < ' ' || c == '\u{7f}' {
                    return Ok(());
                }
                if let Some(t) = &mut self.naming {
                    t.insert(c.encode_utf8(&mut [0; 4]));
                    self.bars = true;
                } else if self.typing.is_some() {
                    self.typed(e, |t| t.write(c.encode_utf8(&mut [0; 4])));
                }
            }
            Ev::Key(k) => self.key(e, VIRTUAL_KEY(k))?,
            _ => {}
        }
        Ok(())
    }
    fn roll(&mut self, (x, y): At, soft: bool) {
        let ((ax, ay), z) = self.goal();
        self.see((ax - x * 0.8 / z, ay - y * 0.8 / z), z, soft);
    }
    fn spots(&self) -> impl Iterator<Item = &kit::Spot<Act>> {
        self.top.spots.iter().chain(&self.tools.spots).chain(&self.looks.spots)
    }
    /// Is the pointer over the paper, and nothing of ours in between?
    fn on_paper(&self) -> bool {
        let (x, y) = self.pointer;
        y > TOP && !self.over(&self.tools, x, y) && !self.over(&self.looks, x, y)
    }
    fn over(&self, p: &Pane<Act>, x: f32, y: f32) -> bool {
        if p.spots.is_empty() {
            return false;
        }
        let r = p.spots.iter().map(|s| s.r).reduce(|a, b| {
            let (l, t) = (a.x.min(b.x), a.y.min(b.y));
            rect(l, t, a.right().max(b.right()) - l, a.bottom().max(b.bottom()) - t)
        });
        r.is_some_and(|r| r.inset(-10.0, -10.0).contains(x, y))
    }
    /// The one that can be pulled at, if there is just one, and what is around all of them.
    fn frame(&self) -> Option<(Rect, f32, Option<Rc<Thing>>)> {
        if self.typing.is_some() {
            return None;
        }
        let v = self.mine();
        if let [t] = &v[..] {
            return Some((t.r, t.angle, Some(t.clone())));
        }
        self.b.around(&self.chosen).map(|r| (r, 0.0, None))
    }
    /// A line of a few points is changed by those.
    fn by_points(&self) -> Option<Rc<Thing>> {
        match self.frame() {
            Some((_, _, Some(t))) if matches!(t.kind, Kind::Arrow | Kind::Line) && t.points.len() < 40 && t.angle == 0.0 => Some(t),
            _ => None,
        }
    }
    /// Where the handles of the frame are on the screen, and what side each of them pulls. (0, 0) turns it.
    fn handles(&self) -> Vec<(At, (i8, i8))> {
        let Some((r, angle, one)) = self.frame() else { return vec![] };
        if self.by_points().is_some() {
            return vec![];
        }
        let q = self.view.seen(r).inset(-6.0, -6.0);
        let c = (q.cx(), q.cy());
        let sides = one.as_ref().is_some_and(|t| t.kind != Kind::Image && t.kind != Kind::Pen) && q.w > 44.0 && q.h > 44.0;
        let mut v = vec![];
        for sy in [-1i8, 0, 1] {
            for sx in [-1i8, 0, 1] {
                let corner = sx != 0 && sy != 0;
                let text = one.as_ref().is_some_and(|t| t.kind == Kind::Text) && sy != 0;
                if (sx, sy) == (0, 0) || !corner && (!sides || text) {
                    continue;
                }
                v.push((turned((c.0 + sx as f32 * q.w / 2.0, c.1 + sy as f32 * q.h / 2.0), c, angle), (sx, sy)));
            }
        }
        if one.is_some() {
            v.push((turned((c.0, q.y - 22.0), c, angle), (0, 0)));
        }
        v
    }
    fn handle_at(&self, (x, y): At) -> Option<(i8, i8)> {
        self.handles().into_iter().find(|(p, _)| (p.0 - x).hypot(p.1 - y) < 10.0).map(|h| h.1)
    }
    /// The point of a line that is there, or the middle between two, where a new one can be pulled out.
    fn point_at(&self, (x, y): At) -> Option<(usize, bool)> {
        let t = self.by_points()?;
        let v: Vec<At> = t.points.iter().map(|p| self.view.screen(*p)).collect();
        let near = |p: At| (p.0 - x).hypot(p.1 - y) < 10.0;
        if let Some(i) = v.iter().position(|p| near(*p)) {
            return Some((i, false));
        }
        (0..v.len().saturating_sub(1)).find(|i| near(middle(v[*i], v[*i + 1])) && (v[*i].0 - v[*i + 1].0).hypot(v[*i].1 - v[*i + 1].1) > 50.0).map(|i| (i, true))
    }

    fn moved(&mut self, e: &Env) -> Result<()> {
        let (x, y) = self.pointer;
        if let Some(m) = &mut self.menu {
            return m.hover(e, &self.s, Some((x, y)));
        }
        if self.grab.is_some() {
            self.pull(e);
            return Ok(());
        }
        if let Some((_, from)) = self.other {
            if (x - from.0).hypot(y - from.1) > 5.0 {
                self.grab = Some(Grab::Pan(from, self.view.at));
                self.pull(e);
            }
            return Ok(());
        }
        let over = self.lights.all().inset(-6.0, -6.0).contains(x, y);
        if over != self.over_lights {
            (self.over_lights, self.bars) = (over, true);
        }
        let k = self.s.scale;
        let on = self.spots().find(|s| s.r.contains(x, y));
        let light = on.filter(|s| s.glow >= 0.0).map(|s| (s.r, s.glow));
        let said = on.map(|s| s.act.says()).filter(|s| !s.is_empty());
        match light {
            Some((r, q)) => self.hover.go(r.scale(k), q * k, None, Duration::from_millis(60))?,
            None => self.hover.hide(Duration::from_millis(80))?,
        }
        if said != self.said {
            (self.said, self.bars) = (said, true);
        }
        let aim = self.badge_at((x, y)).map(|b| match core::goal(&b.0) {
            Some(Goal::Web(l) | Goal::Place(l)) => l,
            None => b.0,
        });
        if aim != self.aim {
            (self.aim, self.bars) = (aim, true);
        }
        win::cursor(if self.aim.is_some() { Cursor::Hand } else { self.cursor() });
        // What an arrow would hold on to lights up before it is drawn.
        let grip = (self.tool == Arrow && self.on_paper()).then(|| self.b.grip(self.view.world((x, y)), self.reach(), "")).flatten();
        if grip != self.grip {
            (self.grip, self.marks) = (grip, true);
        }
        Ok(())
    }
    fn cursor(&self) -> Cursor {
        if !self.on_paper() {
            return Cursor::Arrow;
        }
        if self.tool == Hand || held(VK_SPACE) && self.typing.is_none() {
            return Cursor::Hand;
        }
        match self.tool {
            Text => return Cursor::Text,
            Select => {}
            _ => return Cursor::Cross,
        }
        let angle = self.frame().map_or(0.0, |f| f.1);
        match self.handle_at(self.pointer) {
            Some((0, 0)) => return Cursor::Hand,
            Some((sx, sy)) => {
                // The arrow points the way the side goes, also when it is turned.
                let a = (sy as f32).atan2(sx as f32) + angle;
                return [Cursor::Wide, Cursor::Falling, Cursor::High, Cursor::Rising][(a / std::f32::consts::FRAC_PI_4).round().rem_euclid(4.0) as usize];
            }
            None => {}
        }
        if self.point_at(self.pointer).is_some() {
            return Cursor::Hand;
        }
        let p = self.view.world(self.pointer);
        match self.b.hit(p, self.reach()) {
            Some(h) if self.typing.as_ref().is_some_and(|t| t.id == h || self.chosen.contains(&h)) => Cursor::Text,
            Some(_) => Cursor::Move,
            None if self.inside_frame(p) => Cursor::Move,
            None => Cursor::Arrow,
        }
    }
    /// Between things that are chosen together one can take hold of all of them.
    fn inside_frame(&self, p: At) -> bool {
        self.chosen.len() > 1 && self.b.around(&self.chosen).is_some_and(|r| r.contains(p.0, p.1))
    }
    fn pressed(&mut self, e: &mut Env, b: Button, twice: bool) -> Result<()> {
        let (x, y) = self.pointer;
        if let Some(m) = &self.menu {
            if m.covers(x, y) {
                return Ok(());
            }
            self.close_menu(e)?;
            if b != Button::Right {
                return Ok(());
            }
        }
        let light = self.lights.r.iter().position(|r| r.contains(x, y)).filter(|_| b == Button::Left);
        if let Some(i) = light {
            self.press = Some(([Act::Shut, Act::Shut, Act::Big][i].clone(), self.lights.r[i]));
            if i == 1 {
                self.press = None;
                self.s.command(windows::Win32::UI::WindowsAndMessaging::SC_MINIMIZE);
            }
            return Ok(());
        }
        if b != Button::Left {
            if self.on_paper() {
                capture(Some(self.h()));
                self.other = Some((b, (x, y)));
            }
            return Ok(());
        }
        capture(Some(self.h()));
        let on = self.spots().find(|s| s.r.contains(x, y)).map(|s| (s.act.clone(), s.r));
        if on.is_some() {
            self.press = on;
            return Ok(());
        }
        if self.naming.is_some() {
            self.finish();
        }
        if !self.on_paper() {
            return Ok(());
        }
        let p = self.view.world((x, y));
        if let Some((l, r)) = self.badge_at((x, y)).filter(|_| !twice) {
            self.press = Some((Act::Follow(l), r));
            return Ok(());
        }
        if self.tool == Hand || held(VK_SPACE) && self.typing.is_none() {
            self.grab = Some(Grab::Pan((x, y), self.view.at));
            return Ok(());
        }
        // Into the text that is being written.
        if let Some(t) = &self.typing {
            let on = self.b.hit(p, self.reach());
            let own = self.b.find(&t.id).and_then(|l| l.within.clone()).unwrap_or(t.id.clone());
            if on.as_ref() == Some(&own) {
                self.place_caret(e, p, held(VK_SHIFT), twice);
                self.grab = Some(Grab::Words);
                return Ok(());
            }
            self.finish();
            if self.tool == Text {
                (self.tool, self.bars) = (Select, true);
                self.choose(vec![]);
                return Ok(());
            }
        }
        let shift = held(VK_SHIFT);
        let was = self.b.things.clone();
        match self.tool {
            Select => {
                if let Some(h) = self.handle_at((x, y)) {
                    let (r, _, one) = self.frame().unwrap();
                    self.b.note();
                    self.grab = Some(match one {
                        Some(t) if h == (0, 0) => Grab::Turn { was, id: t.id.clone() },
                        _ => Grab::Stretch { was, ids: self.b.with_labels(&self.chosen).into_iter().filter(|i| self.b.find(i).is_some_and(|t| t.within.is_none())).collect(), r, side: h },
                    });
                    return Ok(());
                }
                if let (Some((i, new)), Some(t)) = (self.point_at((x, y)), self.by_points()) {
                    self.b.note();
                    let id = t.id.clone();
                    let n = i + new as usize;
                    if new {
                        self.b.change(std::slice::from_ref(&id), |t| {
                            let m = middle(t.points[i], t.points[i + 1]);
                            t.points.insert(n, m);
                        });
                    }
                    self.grab = Some(Grab::Point { was, id, n });
                    return Ok(());
                }
                let on = self.b.hit(p, self.reach());
                if twice {
                    match on {
                        Some(h) => self.write_in(e, &h),
                        None => self.write_at(e, p),
                    }
                    return Ok(());
                }
                let add = shift || held(VK_CONTROL);
                if on.is_none() && !add && !self.inside_frame(p) {
                    self.choose(vec![]);
                }
                if on.is_none() && !self.inside_frame(p) {
                    self.grab = Some(Grab::Many { from: p, to: p, first: self.chosen.clone() });
                    return Ok(());
                }
                if let Some(h) = &on {
                    if !self.chosen.contains(h) {
                        let mut v = self.b.whole(std::slice::from_ref(h));
                        if add {
                            v.extend(self.chosen.clone());
                        }
                        self.choose(v);
                        self.grab = Some(Grab::Wait { on: None, from: p, add: false });
                        return Ok(());
                    }
                }
                self.grab = Some(Grab::Wait { on, from: p, add });
            }
            Text => match self.b.hit(p, 0.0).filter(|h| self.b.find(h).is_some_and(|t| t.kind == Kind::Text || t.kind.holds())) {
                Some(h) => self.write_in(e, &h),
                None => self.write_at(e, p),
            },
            Card => {
                self.b.note();
                let i = BACKS.iter().position(|b| *b == self.keep.pen.back).filter(|i| *i > 0).unwrap_or(4);
                let look = Pen { ink: NONE.into(), back: BACKS[i].into(), fill: Fill::Solid, rough: 0.0, wide: 1.0, round: true, ..self.keep.pen.clone() };
                let t = Thing::new(Kind::Box, rect(p.0 - CARD / 2.0, p.1 - CARD / 2.0, CARD, CARD * 0.72), &look, &mut self.b.random);
                let id = self.b.add(t);
                self.b.settle();
                self.tool = Select;
                // Placed and written on is one step.
                self.write_in(e, &id);
                self.b.join();
                if let Some(t) = &mut self.typing {
                    t.was = was;
                }
            }
            Eraser => {
                self.b.note();
                self.grab = Some(Grab::Erase);
                self.erase(p);
            }
            _ => {
                let kind = match self.tool {
                    Box => Kind::Box,
                    Diamond => Kind::Diamond,
                    Oval => Kind::Oval,
                    Arrow => Kind::Arrow,
                    Line => Kind::Line,
                    _ => Kind::Pen,
                };
                self.b.note();
                let mut t = Thing::new(kind, rect(p.0, p.1, 0.0, 0.0), &self.keep.pen, &mut self.b.random);
                t.points = if kind == Kind::Pen { vec![p] } else { vec![p, p] };
                let hold = (kind == Kind::Arrow).then(|| self.b.grip(p, self.reach(), "")).flatten();
                self.grab = Some(Grab::New { was, t: std::boxed::Box::new(t), from: p, hold });
            }
        }
        (self.dirty, self.marks) = (true, true);
        Ok(())
    }
    fn erase(&mut self, p: At) {
        if let Some(h) = self.b.hit(p, self.reach()) {
            let v = self.b.whole(&[h]);
            self.b.remove(&v);
            self.dirty = true;
        }
    }
    /// The pointer moves, and takes something along.
    fn pull(&mut self, e: &Env) {
        let (x, y) = self.pointer;
        let p = self.view.world((x, y));
        let reach = self.reach();
        let (shift, alt) = (held(VK_SHIFT), held(VK_MENU));
        let Some(mut g) = self.grab.take() else { return };
        self.dirty = true;
        self.marks = true;
        match &mut g {
            Grab::Pan(from, at) => {
                self.glide = None;
                self.view.at = (at.0 - (x - from.0) / self.view.z, at.1 - (y - from.1) / self.view.z);
            }
            Grab::Wait { from, .. } => {
                if (p.0 - from.0).hypot(p.1 - from.1) * self.view.z < 4.0 {
                    self.grab = Some(g);
                    return;
                }
                self.b.note();
                let was = self.b.things.clone();
                if alt {
                    // The copy goes along, and the first one stays.
                    self.chosen = self.b.double(&self.chosen, (0.0, 0.0));
                }
                let was = if alt { self.b.things.clone() } else { was };
                self.bars = true;
                g = Grab::Shift { was, ids: self.b.with_labels(&self.chosen), from: *from, d: (0.0, 0.0) };
                self.grab = Some(g);
                return self.pull(e);
            }
            Grab::Shift { was, ids, from, d } => {
                *d = (p.0 - from.0, p.1 - from.1);
                if shift {
                    // Only straight on.
                    *d = if d.0.abs() > d.1.abs() { (d.0, 0.0) } else { (0.0, d.1) };
                }
                if ids.len() < 200 {
                    self.b.things = was.clone();
                    self.b.shift(ids, *d);
                }
            }
            Grab::Stretch { was, ids, r, side } => {
                self.b.things = was.clone();
                let one = if ids.len() == 1 { self.b.find(&ids[0]).cloned() } else { None };
                let angle = one.as_ref().map_or(0.0, |t| t.angle);
                let c = (r.cx(), r.cy());
                let q = turned(p, c, -angle);
                let (mut l, mut t, mut rt, mut b) = (r.x, r.y, r.right(), r.bottom());
                let least = 8.0;
                match side.0 {
                    -1 => l = q.0.min(rt - least),
                    1 => rt = q.0.max(l + least),
                    _ => {}
                }
                match side.1 {
                    -1 => t = q.1.min(b - least),
                    1 => b = q.1.max(t + least),
                    _ => {}
                }
                let kind = one.as_ref().map(|t| t.kind);
                let even = match kind {
                    Some(Kind::Image | Kind::Text) | None => !shift || kind != Some(Kind::Image),
                    _ => shift,
                };
                if even && side.0 != 0 && side.1 != 0 {
                    let k = ((rt - l) / r.w.max(1.0)).max((b - t) / r.h.max(1.0));
                    let (w, h) = (r.w * k, r.h * k);
                    (l, rt) = if side.0 < 0 { (rt - w, rt) } else { (l, l + w) };
                    (t, b) = if side.1 < 0 { (b - h, b) } else { (t, t + h) };
                }
                let mut to = rect(l, t, rt - l, b - t);
                if angle != 0.0 {
                    // The middle has moved, and it is turned about that.
                    let m = turned((to.cx(), to.cy()), c, angle);
                    to = rect(m.0 - to.w / 2.0, m.1 - to.h / 2.0, to.w, to.h);
                }
                if kind == Some(Kind::Text) && side.1 == 0 {
                    // From now on the lines are broken to fit.
                    self.b.change(ids, |t| (t.narrow, t.r) = (true, to));
                } else {
                    self.b.stretch(ids, *r, to);
                }
                let v = ids.clone();
                self.fit_labels(e, &v);
            }
            Grab::Turn { was, id } => {
                self.b.things = was.clone();
                if let Some(t) = self.b.find(id) {
                    let c = t.center();
                    let mut a = (p.1 - c.1).atan2(p.0 - c.0) + std::f32::consts::FRAC_PI_2;
                    let step = std::f32::consts::PI / 12.0;
                    let near = (a / step).round() * step;
                    // It likes to stand straight.
                    if shift || (a / (step * 3.0)).round() * step * 3.0 - a < 0.05 && a - (a / (step * 3.0)).round() * step * 3.0 < 0.05 {
                        a = near;
                    }
                    let a = a.rem_euclid(std::f32::consts::TAU);
                    let ids = self.b.with_labels(std::slice::from_ref(id));
                    self.b.change(&ids, |t| t.angle = if (a - std::f32::consts::TAU).abs() < 0.001 { 0.0 } else { a });
                    let id = id.clone();
                    self.b.stretch(std::slice::from_ref(&id), rect(0.0, 0.0, 1.0, 1.0), rect(0.0, 0.0, 1.0, 1.0));
                }
            }
            Grab::Point { was, id, n } => {
                let (id, n) = (id.clone(), *n);
                let new = self.b.find(&id).map_or(0, |t| t.points.len()) != was.iter().find(|t| t.id == id).map_or(0, |t| t.points.len());
                if !new {
                    self.b.things = was.clone();
                }
                self.b.change(std::slice::from_ref(&id), |t| {
                    let other = if n == 0 { 1 } else { n - 1 };
                    t.points[n] = if shift { straight(t.points[other], p) } else { p };
                });
                let Some(t) = self.b.find(&id).cloned() else { return };
                let end = if n == 0 {
                    Some(0)
                } else if n + 1 == t.points.len() {
                    Some(1)
                } else {
                    None
                };
                if let Some(end) = end.filter(|_| t.kind == Kind::Arrow) {
                    let to = self.b.grip(p, reach, t.ends[1 - end].as_deref().unwrap_or(""));
                    self.b.attach(&id, end, to.clone());
                    self.grip = to;
                }
            }
            Grab::New { was, t, from, hold } => {
                match t.kind {
                    Kind::Pen => {
                        if (self.still.0 - x).hypot(self.still.1 - y) > 4.0 {
                            self.still = (x, y);
                            self.s.timer(8, Some(480));
                        }
                        let far = t.points.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) * self.view.z > 1.5);
                        if far {
                            t.points.push(p);
                        }
                    }
                    Kind::Arrow | Kind::Line => t.points = vec![*from, if shift { straight(*from, p) } else { p }],
                    _ => {
                        let to = if shift { squared(*from, p) } else { p };
                        t.r = if alt { span((2.0 * from.0 - to.0, 2.0 * from.1 - to.1), to) } else { span(*from, to) };
                    }
                }
                self.b.things = was.clone();
                let id = t.id.clone();
                self.b.add((**t).clone());
                self.b.change(std::slice::from_ref(&id), |_| {});
                if t.kind == Kind::Arrow {
                    let to = self.b.grip(p, reach, hold.as_deref().unwrap_or(""));
                    self.b.attach(&id, 0, hold.clone());
                    self.b.attach(&id, 1, to.clone());
                    self.grip = to;
                }
            }
            Grab::Many { from, to, first } => {
                *to = p;
                let mut v = self.b.within(span(*from, p));
                v.extend(first.iter().filter(|f| !v.contains(f)).cloned().collect::<Vec<_>>());
                // The whole panel need not be painted for each of them.
                if self.chosen != v {
                    self.bars |= self.chosen.is_empty() != v.is_empty();
                    self.chosen = v;
                }
            }
            Grab::Erase => self.erase(p),
            Grab::Words => self.place_caret(e, p, true, false),
        }
        self.grab = Some(g);
    }
    /// The pen stands still while it is down: what was drawn becomes what was meant. One step back it is as it was drawn.
    fn neat(&mut self, e: &Env) {
        let Some(Grab::New { t, .. }) = &self.grab else { return };
        if t.kind != Kind::Pen {
            return;
        }
        let Some((kind, p)) = core::meant(&t.points) else { return };
        let (old, look) = (t.id.clone(), t.pen());
        self.let_go(e);
        self.b.note();
        let r = span(p[0], p[1]);
        let mut n = Thing::new(kind, r, &Pen { round: false, ..look }, &mut self.b.random);
        if kind == Kind::Line {
            n.points = p;
        }
        self.b.remove(std::slice::from_ref(&old));
        let id = self.b.add(n);
        self.b.change(&[id], |_| {});
        self.b.settle();
        self.touched();
    }
    /// The button is up, or somebody else has taken the pointer.
    fn let_go(&mut self, e: &Env) {
        let Some(g) = self.grab.take() else { return };
        self.grip = None;
        match g {
            Grab::Wait { on: Some(h), add, .. } => {
                let v = self.b.whole(&[h]);
                if add {
                    let v = self.chosen.iter().filter(|c| !v.contains(c)).cloned().collect();
                    self.choose(v);
                } else {
                    self.choose(v);
                }
            }
            Grab::Shift { was, ids, d, .. } => {
                if ids.len() >= 200 {
                    self.b.things = was;
                    self.b.shift(&ids, d);
                }
                self.b.settle();
                self.touched();
            }
            Grab::Stretch { .. } | Grab::Turn { .. } | Grab::Point { .. } => {
                self.b.settle();
                self.touched();
            }
            Grab::New { was, t, from, hold } => {
                let kind = t.kind;
                let now = self.b.find(&t.id).cloned();
                let small = now.as_ref().is_none_or(|t| t.r.w.hypot(t.r.h) * self.view.z < 5.0);
                let mut id = t.id.clone();
                if small && kind != Kind::Pen {
                    self.b.things = was;
                    if matches!(kind, Kind::Arrow | Kind::Line) {
                        self.b.settle();
                        self.touched();
                        return;
                    }
                    // Only pressed: one of the usual size.
                    let mut t = *t;
                    t.r = rect(from.0 - 70.0, from.1 - 45.0, 140.0, 90.0);
                    id = self.b.add(t);
                    self.b.change(std::slice::from_ref(&id), |_| {});
                } else if now.is_none() {
                    self.b.add(*t);
                    self.b.change(std::slice::from_ref(&id), |_| {});
                }
                let _ = hold;
                if kind != Kind::Pen {
                    self.tool = Select;
                    self.choose(vec![id]);
                }
                self.touched();
            }
            Grab::Erase => {
                self.b.settle();
                self.touched();
            }
            _ => {}
        }
        let _ = e;
        (self.dirty, self.marks, self.bars) = (true, true, true);
    }
    fn released(&mut self, e: &mut Env, b: Button) -> Result<()> {
        let (x, y) = self.pointer;
        if b == Button::Left || self.other.is_some() {
            capture(None);
        }
        if let Some(m) = &mut self.menu {
            m.fresh = false;
            if let Some(a) = m.pick(x, y) {
                self.close_menu(e)?;
                return self.act(e, a);
            }
            return Ok(());
        }
        if let Some((o, from)) = self.other.take() {
            let still = (x - from.0).hypot(y - from.1) <= 5.0 && self.grab.is_none();
            self.grab = None;
            if still && o == Button::Right {
                return self.context(e, (x, y));
            }
            return Ok(());
        }
        if b != Button::Left {
            return Ok(());
        }
        if self.grab.is_some() {
            self.let_go(e);
            return self.moved(e);
        }
        match self.press.take() {
            Some((a, r)) if r.contains(x, y) => self.act(e, a),
            _ => Ok(()),
        }
    }

    // The keyboard.

    fn key(&mut self, e: &mut Env, k: VIRTUAL_KEY) -> Result<()> {
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        if let Some(m) = &mut self.menu {
            match m.key(e, &self.s, k)? {
                Did::Act(a) => {
                    self.close_menu(e)?;
                    return self.act(e, a);
                }
                Did::Close => self.close_menu(e)?,
                Did::Nothing => {}
            }
            return Ok(());
        }
        if self.naming.is_some() {
            match k {
                VK_ESCAPE => self.naming = None,
                VK_RETURN | VK_TAB => self.finish(),
                _ => _ = self.naming.as_mut().and_then(|t| kit::edit_key(t, k.0, self.s.h)),
            }
            self.bars = true;
            return Ok(());
        }
        if self.typing.is_some() && self.type_key(e, k, ctrl, shift) {
            return Ok(());
        }
        // Whatever is being pulled goes back to where it was.
        if k == VK_ESCAPE && self.grab.is_some() {
            if let Some(w) = self.grab.take().as_ref().and_then(|g| g.was()) {
                self.b.things = w.clone();
                self.b.settle();
            }
            self.touched();
            return Ok(());
        }
        let step = if shift { 20.0 } else { 2.0 };
        let way = match k {
            VK_LEFT => Some((-step, 0.0)),
            VK_RIGHT => Some((step, 0.0)),
            VK_UP => Some((0.0, -step)),
            VK_DOWN => Some((0.0, step)),
            _ => None,
        };
        let a = match k {
            VK_Z if ctrl => {
                if shift {
                    Act::Redo
                } else {
                    Act::Undo
                }
            }
            VK_Y if ctrl => Act::Redo,
            VK_A if ctrl => Act::All,
            VK_C if ctrl && shift => Act::CopyPicture,
            VK_S if ctrl && shift => Act::SavePicture,
            VK_S if ctrl => {
                self.save();
                return Ok(());
            }
            VK_C if ctrl => Act::Copy,
            VK_X if ctrl => Act::Cut,
            VK_V if ctrl => Act::Paste,
            VK_D if ctrl => Act::Double,
            VK_G if ctrl => Act::Group(!shift),
            VK_N if ctrl => Act::New,
            VK_O if ctrl => Act::Find,
            VK_W if ctrl => Act::Shut,
            VK_OEM_6 if ctrl => Act::Order(true),
            VK_OEM_4 if ctrl => Act::Order(false),
            VK_OEM_PLUS | VK_ADD if ctrl => Act::Nearer(true),
            VK_OEM_MINUS | VK_SUBTRACT if ctrl => Act::Nearer(false),
            VK_0 | VK_NUMPAD0 if ctrl => Act::Zoom,
            _ if ctrl && way.is_some() => {
                self.grow(e, k);
                return Ok(());
            }
            _ if ctrl => return Ok(()),
            VK_1 if shift => Act::Fit,
            VK_DELETE | VK_BACK => Act::Delete,
            VK_F2 => Act::Name,
            VK_RETURN => {
                if let [id] = &self.chosen[..] {
                    let id = id.clone();
                    self.write_in(e, &id);
                }
                return Ok(());
            }
            VK_ESCAPE => {
                self.choose(vec![]);
                Act::Tool(Select)
            }
            _ if way.is_some() => {
                let d = way.unwrap();
                if self.chosen.is_empty() {
                    self.roll((-d.0 * 30.0, -d.1 * 30.0), true);
                } else {
                    self.b.note();
                    let v = self.chosen.clone();
                    self.b.shift(&v, d);
                    self.touched();
                }
                return Ok(());
            }
            VK_I | VK_9 => Act::Picture,
            _ => Act::Tool(match k {
                VK_V | VK_1 => Select,
                VK_H => Hand,
                VK_N => Card,
                VK_R | VK_2 => Box,
                VK_D | VK_3 => Diamond,
                VK_O | VK_4 => Oval,
                VK_A | VK_5 => Arrow,
                VK_L | VK_6 => Line,
                VK_P | VK_7 => Tool::Pen,
                VK_T | VK_8 => Text,
                VK_E | VK_0 => Eraser,
                _ => return Ok(()),
            }),
        };
        self.act(e, a)
    }
    /// True: the key was for the text.
    fn type_key(&mut self, e: &mut Env, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        match k {
            VK_ESCAPE => self.finish(),
            VK_RETURN if ctrl => self.finish(),
            VK_RETURN => self.typed(e, |t| t.write("\n")),
            VK_TAB => self.finish(),
            VK_BACK => self.typed(e, |t| t.delete(if ctrl { Move::WordLeft } else { Move::Left })),
            VK_DELETE => self.typed(e, |t| t.delete(if ctrl { Move::WordRight } else { Move::Right })),
            VK_LEFT => self.typed(e, |t| t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift)),
            VK_RIGHT => self.typed(e, |t| t.go(if ctrl { Move::WordRight } else { Move::Right }, shift)),
            VK_UP | VK_DOWN | VK_HOME | VK_END => {
                let Some((l, _, _)) = self.written(e) else { return true };
                let Some(y) = &mut self.typing else { return true };
                let c = l.caret(y.t.caret);
                let x = y.x.unwrap_or(c.x);
                let to = match k {
                    VK_HOME if ctrl => 0,
                    VK_END if ctrl => y.t.len(),
                    VK_HOME => l.near(-10.0, c.cy()),
                    VK_END => l.near(1e5, c.cy()),
                    _ => match c.cy() + if k == VK_UP { -c.h } else { c.h } {
                        v if v < 0.0 => 0,
                        v if v > l.height() => y.t.len(),
                        v => l.near(x, v),
                    },
                };
                y.t.place(to, shift);
                y.x = matches!(k, VK_UP | VK_DOWN).then_some(x);
                self.marks = true;
            }
            VK_A if ctrl => self.typed(e, TextBox::select_all),
            VK_C | VK_X if ctrl => {
                let s = self.typing.as_ref().map_or(String::new(), |t| t.t.selected());
                if !s.is_empty() && !shift {
                    clipboard::write(self.h(), &Clip::Text(s.replace('\n', "\r\n")));
                    if k == VK_X {
                        self.typed(e, |t| t.write(""));
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(Clip::Text(s)) = clipboard::read(self.h()) {
                    self.typed(e, |t| t.write(&s.replace("\r\n", "\n")));
                }
            }
            VK_Z | VK_Y if ctrl => {
                self.finish();
                return false;
            }
            // Everything else with Ctrl is meant for the window; letters come on their own.
            _ => return !ctrl,
        }
        true
    }

    // How it looks.

    pub fn paint(&mut self, e: &mut Env) -> Result<()> {
        if self.told != self.word {
            self.told = self.word;
            uia::say(self.h(), self.word.unwrap_or_default());
        }
        if std::mem::take(&mut self.bars) {
            self.paint_bars(e)?;
        }
        if std::mem::take(&mut self.dirty) {
            if self.paint_things(e)? {
                self.dirty = true;
                win::soon(e.link.host);
            }
            self.marks = true;
        }
        if std::mem::take(&mut self.marks) {
            self.paint_guide(e)?;
        }
        Ok(())
    }
    fn paint_things(&mut self, e: &Env) -> Result<bool> {
        let (v, k) = (self.view, self.view.k);
        self.paint_dots(e)?;
        // What is being changed is apart from what is not, and on top of it.
        let was = self.grab.as_ref().and_then(|g| g.was()).or(self.typing.as_ref().map(|t| &t.was));
        let carried: Option<(&[String], At, &State)> = match &self.grab {
            Some(Grab::Shift { ids, d, was, .. }) => Some((ids, *d, was)),
            _ => None,
        };
        let (mut still, mut live): (State, State) = match was {
            Some(w) => {
                let old: std::collections::HashSet<*const Thing> = w.iter().map(Rc::as_ptr).collect();
                self.b.seen().cloned().partition(|t| old.contains(&Rc::as_ptr(t)))
            }
            None => (self.b.seen().cloned().collect(), vec![]),
        };
        let mut moving: State = vec![];
        if let Some((ids, _, was)) = carried {
            let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
            still.retain(|t| !ids.contains(t.id.as_str()));
            live.retain(|t| !ids.contains(t.id.as_str()));
            moving = was.iter().filter(|t| ids.contains(t.id.as_str())).cloned().collect();
        }
        let gfx = &e.gfx;
        // The size that makes whole pixels of it.
        let fits = |w: f32, h: f32| (((w * k).round() - 0.4) / (k * v.z), ((h * k).round() - 0.4) / (k * v.z));
        match carried {
            Some((_, d, _)) => {
                const MORE: f32 = 260.0;
                let stays = self.carried.is_some_and(|(at, w)| {
                    w.z == v.z && w.size == v.size && {
                        let off = ((d.0 - at.0) - (v.at.0 - w.at.0), (d.1 - at.1) - (v.at.1 - w.at.1));
                        off.0.abs().max(off.1.abs()) * v.z < MORE
                    }
                });
                if !stays {
                    self.carried = Some((d, v));
                    let (w, h) = fits(v.size.0 + 2.0 * MORE, v.size.1 + 2.0 * MORE);
                    let o = (v.at.0 - MORE / v.z - d.0, v.at.1 - MORE / v.z - d.1);
                    let arts = &mut self.canvas.arts;
                    self.carry.paint(w, h, k * v.z, |p| p.inner(rect(-o.0, -o.1, w, h), |p| arts.show(gfx, p, &moving)))?;
                }
                let (at, w) = self.carried.unwrap();
                let off = ((d.0 - at.0) - (v.at.0 - w.at.0), (d.1 - at.1) - (v.at.1 - w.at.1));
                self.carry.visual.SetOffset(Vector3 { X: ((off.0 * v.z - MORE) * k).round(), Y: ((off.1 * v.z - MORE) * k).round(), Z: 0.0 })?;
                self.carry.visual.SetOpacity(1.0)?;
            }
            None => {
                if self.carried.take().is_some() {
                    self.carry.visual.SetOpacity(0.0)?;
                }
            }
        }
        if live.is_empty() {
            self.live.visual.SetOpacity(0.0)?;
        } else {
            let (w, h) = fits(v.size.0, v.size.1);
            let arts = &mut self.canvas.arts;
            self.live.paint(w, h, k * v.z, |p| p.inner(rect(-v.at.0, -v.at.1, w, h), |p| arts.show(gfx, p, &live)))?;
            self.live.visual.SetOpacity(1.0)?;
        }
        self.canvas.update(gfx, &v, still, self.calm)
    }
    /// Faint points on the paper, so that one sees it move.
    fn paint_dots(&mut self, e: &Env) -> Result<()> {
        let (v, k) = (self.view, self.view.k);
        let mut step = 24.0;
        while step * v.z < 17.0 {
            step *= 2.0;
        }
        while step * v.z > 36.0 {
            step /= 2.0;
        }
        let gap = step * v.z;
        if self.dotted != (gap, v.size, e.pal.dark) {
            self.dotted = (gap, v.size, e.pal.dark);
            let c = e.pal.mark(0.11, 0.13);
            let (nx, ny) = ((v.size.0 / gap).ceil() as i32 + 1, (v.size.1 / gap).ceil() as i32 + 1);
            self.dots.paint(v.size.0 + gap, v.size.1 + gap, k, |p| {
                for y in 0..ny {
                    for x in 0..nx {
                        p.circle((x as f32 + 0.5) * gap, (y as f32 + 0.5) * gap, 0.9, c);
                    }
                }
            })?;
        }
        let off = |a: f32| -(a * v.z).rem_euclid(gap) - gap / 2.0;
        // The points themselves are half a step in, so that the first one is whole.
        let (x, y) = (off(v.at.0), off(v.at.1));
        let fix = |o: f32| if o < -gap { o + gap } else { o };
        self.dots.visual.SetOffset(Vector3 { X: (fix(x) * k).round(), Y: (fix(y) * k).round(), Z: 0.0 })
    }
    /// What is only there to work with: frames, handles, the selection of text.
    fn paint_guide(&mut self, e: &Env) -> Result<()> {
        let (v, c) = (self.view, e.pal);
        let typing = self.written(e);
        let grip = self.grip.as_ref().and_then(|g| self.b.find(g)).cloned();
        let busy = matches!(self.grab, Some(Grab::New { .. } | Grab::Shift { .. } | Grab::Many { .. } | Grab::Erase));
        let points = self.by_points();
        let handles = if busy { vec![] } else { self.handles() };
        let mine = if self.typing.is_some() { vec![] } else { self.mine() };
        let lead = 1.5;
        let many = if let Some(Grab::Many { from, to, .. }) = &self.grab { Some(span(v.screen(*from), v.screen(*to))) } else { None };
        // While it is moved, the frame goes along without being painted for each step of each thing.
        let shifted = matches!(self.grab, Some(Grab::Shift { .. }));
        let far = if let Some(Grab::Shift { ids, d, .. }) = &self.grab {
            if ids.len() >= 200 {
                *d
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };
        let whole = self.b.around(&self.chosen).filter(|_| self.typing.is_none()).map(|r| r.offset(far.0, far.1));
        let badges: Vec<At> = if shifted { vec![] } else { self.b.seen().filter_map(|t| self.badge(t)).collect() };
        self.guide.paint(v.size.0, v.size.1, v.k, |p| {
            let line = |p: &Painter, q: &[At], w: f32, c: Color| {
                for i in 0..q.len() {
                    p.line(q[i], q[(i + 1) % q.len()], w, c);
                }
            };
            let around = |t: &Thing| {
                let q = v.seen(t.r).inset(-6.0, -6.0);
                frame(q, t.angle)
            };
            for b in &badges {
                p.circle(b.0, b.1, 10.0, c.sheet(Color::BLACK.alpha(0.35), Color::WHITE.alpha(0.75)));
                p.icon('\u{E8A7}', rect(b.0 - 10.0, b.1 - 10.0, 20.0, 20.0), 10.5, c.text);
            }
            if let Some(g) = &grip {
                line(p, &around(g), 3.0, c.accent.alpha(0.55));
            }
            if points.is_none() {
                if mine.len() > 1 && mine.len() < 60 && !shifted {
                    for t in &mine {
                        line(p, &around(t), 1.0, c.accent.alpha(0.45));
                    }
                }
                match &mine[..] {
                    [] => {}
                    [t] => line(p, &around(t), lead, c.accent),
                    _ => {
                        if let Some(r) = whole {
                            line(p, &frame(v.seen(r).inset(-6.0, -6.0), 0.0), lead, c.accent);
                        }
                    }
                }
            }
            for (at, side) in &handles {
                if *side == (0, 0) {
                    let t = mine.first().map_or(0.0, |t| t.angle);
                    let near = turned((at.0, at.1 + 16.0), *at, t);
                    p.line(*at, near, 1.2, c.accent.alpha(0.6));
                }
                p.circle(at.0, at.1, 5.5, c.accent);
                p.circle(at.0, at.1, 4.0, Color::WHITE);
            }
            if let Some(t) = points.as_ref().filter(|_| !matches!(self.grab, Some(Grab::Shift { .. } | Grab::New { .. } | Grab::Many { .. }))) {
                let q: Vec<At> = t.points.iter().map(|p| v.screen(*p)).collect();
                for w in q.windows(2).filter(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1) > 50.0) {
                    let m = middle(w[0], w[1]);
                    p.circle(m.0, m.1, 3.5, c.accent.alpha(0.55));
                }
                for (i, a) in q.iter().enumerate() {
                    let held = i == 0 && t.ends[0].is_some() || i + 1 == q.len() && t.ends[1].is_some();
                    p.circle(a.0, a.1, 5.5, c.accent);
                    p.circle(a.0, a.1, 4.0, if held { c.accent } else { Color::WHITE });
                }
            }
            if let Some(r) = many {
                p.fill(r, 2.0, c.accent.alpha(0.10));
                p.stroke(r, 2.0, 1.0, c.accent.alpha(0.8));
            }
            if let (Some((l, o, t)), Some(y)) = (&typing, &self.typing) {
                let (a, b) = y.t.selection();
                if a != b {
                    let m = v.screen(t.center());
                    p.turned(t.angle, m, |p| {
                        for r in l.marks(a, b) {
                            p.fill(v.seen(r.offset(o.0, o.1)), 2.0, c.accent.alpha(0.3));
                        }
                    });
                }
            }
        })?;
        match (&typing, &self.typing) {
            (Some((l, o, t)), Some(y)) => {
                let q = l.caret(y.t.caret);
                let at = v.screen(turned((q.x + o.0, q.y + o.1 + q.h * 0.08), t.center(), t.angle));
                let r = rect(at.0, at.1, 2.0, q.h * 0.84 * v.z);
                self.caret.visual.SetOpacity(1.0)?;
                self.caret.visual.SetRotationAngle(t.angle)?;
                self.caret.place(r.scale(v.k))?;
                crate::win::caret(self.h(), (at.0 * v.k) as i32, (at.1 * v.k) as i32, (r.h * v.k) as i32);
                // Whoever writes beyond the edge of the window wants to see it.
                if self.grab.is_none() && self.glide.is_none() {
                    let (w, h) = v.size;
                    let dx = if at.0 > w - 20.0 { at.0 - w * 0.7 } else { (at.0 - 10.0).min(0.0) };
                    let dy = if at.1 + r.h > h - ROW - 24.0 { at.1 - h * 0.6 } else { (at.1 - TOP - 10.0).min(0.0) };
                    if dx != 0.0 || dy != 0.0 {
                        self.go(((v.at.0 + dx / v.z, v.at.1 + dy / v.z), v.z));
                    }
                }
            }
            _ => {
                let _ = self.caret.visual.StopAnimation(&"Opacity".into());
                self.caret.visual.SetOpacity(0.0)?;
            }
        }
        Ok(())
    }
    fn paint_bars(&mut self, e: &Env) -> Result<()> {
        let c = e.pal;
        let (w, h, k) = (self.s.w, self.s.hgt, self.s.scale);
        self.hover.visual.SetSize(Vector2 { X: w * k, Y: h * k })?;
        self.frost.place(rect(0.0, 0.0, w, TOP).scale(k))?;
        self.lights.paint(&self.s, &c, 18.0, 18.0, self.over_lights, self.active)?;
        let saved = self.saved == self.b.turn || self.b.seen().next().is_none();
        let aim = self.aim.clone();
        let under = aim.as_deref().or(self.said).or(self.word).unwrap_or(if self.path.is_none() {
            tr("Saves once you add something")
        } else if saved {
            tr("Saved")
        } else {
            ""
        });
        let (name, naming, active) = (self.name.clone(), &self.naming, self.active);
        self.top.paint(&self.s, rect(0.0, 0.0, w, TOP), |p, s| {
            let left = rect(86.0, 9.0, 44.0, 30.0);
            capsule(p, &c, left);
            p.icon(g::STASH, rect(left.x + 4.0, left.y, 24.0, 30.0), 14.0, c.text);
            p.icon(g::DOWN, rect(left.x + 24.0, left.y, 14.0, 30.0), 7.5, c.dim);
            spot(s, left.inset(1.5, 1.5), 13.5, Act::Boards);
            let right = rect(w - 48.0, 9.0, 36.0, 30.0);
            capsule(p, &c, right);
            p.icon(g::OPEN, right, 14.0, c.text);
            spot(s, right.inset(1.5, 1.5), 13.5, Act::Share);
            let side = 146.0;
            let r = rect(side, 0.0, w - 2.0 * side, TOP);
            if let Some(t) = naming {
                let f = r.center(r.w.min(320.0), 28.0);
                p.fill(f, 8.0, c.text.alpha(0.07));
                p.stroke(f, 8.0, 1.5, c.accent);
                let q = kit::edit(p, &c, t, f.inset(10.0, 2.0), 13.0);
                p.fill(q, 0.5, c.accent);
                spot(s, f, kit::DARK, Act::Name);
            } else {
                let two = !under.is_empty();
                let nw = p.measure(&name, 13.0, 650).min(r.w) + 20.0;
                let line = if two { rect(r.x, 7.0, r.w, 19.0) } else { r };
                p.text(&name, line, style(13.0, 650, if active { c.text } else { c.dim }, Align::Center));
                p.text(under, rect(r.x, 25.0, r.w, 15.0), style(11.0, 400, c.dim, Align::Center));
                spot(s, line.center(nw, if two { 20.0 } else { 26.0 }), 7.0, Act::Name);
            }
            p.fill(rect(0.0, TOP - 1.0, w, 1.0), 0.0, c.line);
        })?;
        self.paint_tools(e)?;
        self.paint_looks(e)?;
        let mut hold = win::Hold {
            bar: vec![rect(0.0, 0.0, w, TOP).scale(k)],
            spots: self.top.spots.iter().map(|s| s.r.scale(k)).collect(),
            big: self.lights.r[2].scale(k),
            fingers: Some(win::May::Two),
            pace: Some(0.8),
        };
        hold.spots.push(self.lights.all().inset(-4.0, -4.0).scale(k));
        if let Some(m) = &self.menu {
            hold.bar.clear();
            hold.spots.push(m.r.scale(k));
            hold.big = Rect::default();
        }
        win::hold(self.h(), hold);
        Ok(())
    }
    fn paint_tools(&mut self, e: &Env) -> Result<()> {
        let c = e.pal;
        let gap = 17.0;
        let zoom = 34.0 * 2.0 + 48.0;
        let (n, small) = (TOOLS.len() as f32 + 1.0, self.s.w < 690.0);
        let full = n * 34.0 + gap + 68.0 + 14.0 + if small { 0.0 } else { gap + zoom };
        let b = rect(((self.s.w - full) / 2.0).round(), self.s.hgt - ROW - 12.0, full, ROW);
        let (tool, can, z) = (self.tool, self.b.can(), self.goal().1);
        self.tools.paint(&self.s, b, |p, v| {
            panel(p, &c, b, ROW / 2.0);
            let line = |p: &Painter, x: f32| p.fill(rect(x + gap / 2.0 - 0.5, b.y + 13.0, 1.0, ROW - 26.0), 0.0, c.line);
            let mut x = b.x + 7.0;
            for t in TOOLS {
                let r = rect(x, b.y + 6.0, 34.0, 34.0);
                let on = t == tool;
                if on {
                    p.fill(r, 17.0, c.accent);
                }
                tool_icon(p, t, r, if on { c.on() } else { c.text });
                spot(v, r, if on { -1.0 } else { 17.0 }, Act::Tool(t));
                x += 34.0;
                if t == Text {
                    let r = rect(x, b.y + 6.0, 34.0, 34.0);
                    p.icon(g::PICTURE, r, 15.0, c.text);
                    spot(v, r, 17.0, Act::Picture);
                    x += 34.0;
                }
            }
            line(p, x);
            x += gap;
            for (icon, on, a) in [(g::UNDO, can.0, Act::Undo), (g::REDO, can.1, Act::Redo)] {
                kit::glyph(p, &c, v, rect(x, b.y + 6.0, 34.0, 34.0), icon, on, a);
                x += 34.0;
            }
            if !small {
                line(p, x);
                x += gap;
                kit::glyph(p, &c, v, rect(x, b.y + 6.0, 34.0, 34.0), '\u{E738}', z > LEAST, Act::Nearer(false));
                let r = rect(x + 34.0, b.y + 8.0, 48.0, 30.0);
                p.text(&format!("{} %", (z * 100.0).round()), r, style(12.0, 500, c.text, Align::Center));
                spot(v, r, 15.0, Act::Zoom);
                kit::glyph(p, &c, v, rect(x + 82.0, b.y + 6.0, 34.0, 34.0), g::ADD, z < MOST, Act::Nearer(true));
            }
        })
    }
    /// How things look: colours, lines, letters. Only there when it would mean something.
    fn paint_looks(&mut self, e: &Env) -> Result<()> {
        let c = e.pal;
        let mine = self.mine();
        let dragged = matches!(self.grab, Some(Grab::New { .. } | Grab::Shift { .. } | Grab::Stretch { .. } | Grab::Turn { .. } | Grab::Pan(..)));
        let on = !mine.is_empty() || self.tool.draws();
        self.looks.layer.visual.SetOpacity((on && !dragged) as u8 as f32)?;
        if !on || dragged {
            self.looks.spots.clear();
            return Ok(());
        }
        let any = |f: &dyn Fn(Kind) -> bool, t: &[Tool]| if mine.is_empty() { t.contains(&self.tool) } else { mine.iter().any(|m| f(m.kind)) };
        let label = mine.iter().any(|m| self.b.label(&m.id).is_some());
        let card = mine.iter().all(|m| m.ink == NONE) && !mine.is_empty() || self.tool == Card && mine.is_empty();
        let lines = any(&|k| k.path() || k.holds(), &[Box, Diamond, Oval, Arrow, Line, Tool::Pen]) && !card;
        let inks = lines || label || any(&|k| k == Kind::Text, &[Text, Card]);
        let fills = any(&|k| k.holds(), &[Box, Diamond, Oval, Card]);
        let round = any(&|k| matches!(k, Kind::Box | Kind::Diamond | Kind::Line | Kind::Arrow), &[Box, Diamond, Line, Arrow]) && !card;
        let texts = label || any(&|k| k == Kind::Text, &[Text, Card]);
        let arrow = !mine.is_empty() && mine.iter().all(|m| matches!(m.kind, Kind::Arrow | Kind::Line));
        let look = self.look();
        let align = mine.iter().find_map(|m| if m.kind == Kind::Text { Some(m.align) } else { self.b.label(&m.id).map(|l| l.align) });
        let mut rows: Vec<Row> = vec![];
        if inks {
            rows.push(Row::Head(if texts && !lines { tr("Colour") } else { tr("Line") }));
            rows.push(Row::Dots(INKS, look.ink.clone(), Act::Ink as fn(usize) -> Act));
        }
        if fills {
            rows.push(Row::Head(tr("Inside")));
            rows.push(Row::Dots(BACKS, look.back.clone(), Act::Back as fn(usize) -> Act));
            if look.back != NONE && !card {
                rows.push(Row::Marks([Fill::Solid, Fill::Lines, Fill::Cross].map(|f| (Act::Fill(f), look.fill == f)).into()));
            }
        }
        if lines {
            rows.push(Row::Head(tr("Strokes")));
            let mut v: Vec<(Act, bool)> = WIDTHS.iter().enumerate().map(|(i, w)| (Act::Wide(i), (look.wide - w).abs() < 0.3)).collect();
            if any(&|k| k != Kind::Pen, &[Box, Diamond, Oval, Arrow, Line]) {
                v.extend([Dash::Whole, Dash::Dashed, Dash::Dotted].map(|d| (Act::Dash(d), look.dash == d)));
                rows.push(Row::Marks(v));
                let mut v: Vec<(Act, bool)> = [true, false].map(|r| (Act::Rough(r), (look.rough >= 0.5) == r)).into();
                if round {
                    v.extend([true, false].map(|r| (Act::Round(r), look.round == r)));
                }
                if arrow {
                    v.extend([0, 1].map(|i| (Act::Tip(i), false)));
                }
                rows.push(Row::Marks(v));
            } else {
                rows.push(Row::Marks(v));
            }
        }
        if texts {
            rows.push(Row::Head(tr("Text")));
            rows.push(Row::Marks(SIZES.iter().enumerate().map(|(i, s)| (Act::Size(i), (look.size - s).abs() < 1.0)).collect()));
            let mut v: Vec<(Act, bool)> = [Font::Hand, Font::Plain, Font::Code].map(|f| (Act::Font(f), look.font == f)).into();
            if let Some(a) = align {
                v.extend([-1, 0, 1].map(|n| (Act::Align(n), a == n)));
            }
            rows.push(Row::Marks(v));
        }
        if !mine.is_empty() && self.typing.is_none() {
            if !rows.is_empty() {
                rows.push(Row::Line);
            }
            let mut v = vec![(Act::Order(true), false), (Act::Order(false), false), (Act::Double, false)];
            if self.b.grouped(&self.chosen) {
                v.push((Act::Group(false), false));
            } else if self.chosen.len() > 1 {
                v.push((Act::Group(true), false));
            }
            v.push((Act::Delete, false));
            rows.push(Row::Marks(v));
        }
        let high: f32 = 14.0 + rows.iter().map(Row::high).sum::<f32>();
        let r = rect(12.0, (TOP + (self.s.hgt - TOP - ROW - 12.0 - high) / 2.0).max(TOP + 8.0).round(), 182.0, high);
        let (dark, tips) = (c.dark, mine.first().map(|m| m.tips.clone()).unwrap_or_default());
        self.looks.paint(&self.s, r, |p, v| {
            panel(p, &c, r, 16.0);
            let mut y = r.y + 7.0;
            for row in &rows {
                let a = rect(r.x + 8.0, y, r.w - 16.0, row.high());
                y += row.high();
                match row {
                    Row::Head(t) => p.text(t, rect(a.x + 4.0, a.y + 2.0, a.w - 8.0, a.h - 2.0), style(11.0, 600, c.dim, Align::Left)),
                    Row::Line => p.fill(rect(a.x + 2.0, a.cy() - 0.5, a.w - 4.0, 1.0), 0.0, c.line),
                    Row::Dots(all, now, act) => {
                        for (i, hex) in all.iter().enumerate() {
                            let q = rect(a.x + i as f32 * 23.7, a.y, 23.7, a.h);
                            let (x, y) = (q.cx(), q.cy());
                            if hex.eq_ignore_ascii_case(now) {
                                p.ring(x, y, 10.0, 2.0, 0.0, c.accent, c.accent);
                            }
                            if *hex == NONE {
                                p.oval(rect(x - 7.0, y - 7.0, 14.0, 14.0), 1.2, c.dim);
                                p.line((x - 4.5, y + 4.5), (x + 4.5, y - 4.5), 1.4, rgb(0xff453a));
                            } else {
                                p.circle(x, y, 7.0, if dark && all[0] == NONE { shade(hex, true).mix(shade(hex, false), 0.35) } else { shade(hex, dark) });
                                p.oval(rect(x - 7.0, y - 7.0, 14.0, 14.0), 1.0, c.text.alpha(0.18));
                            }
                            spot(v, q, if hex.eq_ignore_ascii_case(now) { kit::CHOSEN } else { kit::CHOICE }, act(i));
                        }
                    }
                    Row::Marks(all) => {
                        for (i, (act, on)) in all.iter().enumerate() {
                            let q = rect(a.x + i as f32 * 27.6, a.y + 1.0, 27.0, 27.0);
                            if *on {
                                p.fill(q, 7.0, c.accent.alpha(0.9));
                            }
                            mark(p, act, q, if *on { c.on() } else { c.text }, &tips);
                            spot(v, q, if *on { -1.0 } else { 7.0 }, act.clone());
                        }
                    }
                }
            }
        })
    }
}
impl Drop for Paper {
    fn drop(&mut self) {
        super::drag::refuse(self.s.h);
    }
}
enum Row {
    Head(&'static str),
    Dots([&'static str; 7], String, fn(usize) -> Act),
    Marks(Vec<(Act, bool)>),
    Line,
}
impl Row {
    fn high(&self) -> f32 {
        match self {
            Row::Head(_) => 20.0,
            Row::Dots(..) => 26.0,
            Row::Marks(_) => 30.0,
            Row::Line => 11.0,
        }
    }
}
fn middle(a: At, b: At) -> At {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}
/// Level, upright or halfway between.
fn straight(from: At, to: At) -> At {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let step = std::f32::consts::PI / 12.0;
    let (s, c) = ((dy.atan2(dx) / step).round() * step).sin_cos();
    let len = dx.hypot(dy);
    (from.0 + c * len, from.1 + s * len)
}
fn panel(p: &Painter, c: &Palette, r: Rect, q: f32) {
    p.fill(r, q, c.sheet(rgb(0x29292d).alpha(0.97), Color::WHITE.alpha(0.97)));
    p.stroke_gradient(r.inset(0.5, 0.5), q, 1.0, &c.hair(), false);
}
fn tool_icon(p: &Painter, t: Tool, r: Rect, c: Color) {
    use super::ink;
    let (x, y) = (r.cx(), r.cy());
    let w = 1.7;
    match t {
        Select => ink::icon(p, ink::Tool::Select, r, c),
        Hand => p.icon('\u{E7C2}', r, 15.0, c),
        Card => {
            // A sheet with a corner that is turned up.
            p.line((x - 6.5, y - 6.5), (x + 6.5, y - 6.5), w, c);
            p.line((x - 6.5, y - 6.5), (x - 6.5, y + 6.5), w, c);
            p.line((x + 6.5, y - 6.5), (x + 6.5, y + 1.5), w, c);
            p.line((x - 6.5, y + 6.5), (x + 1.5, y + 6.5), w, c);
            p.line((x + 1.5, y + 6.5), (x + 6.5, y + 1.5), w, c);
            p.line((x + 1.5, y + 6.5), (x + 1.5, y + 1.5), w, c);
            p.line((x + 1.5, y + 1.5), (x + 6.5, y + 1.5), w, c);
        }
        Box => ink::icon(p, ink::Tool::Box, r, c),
        Diamond => {
            let v = [(x, y - 8.0), (x + 8.0, y), (x, y + 8.0), (x - 8.0, y)];
            (0..4).for_each(|i| p.line(v[i], v[(i + 1) % 4], w, c));
        }
        Oval => ink::icon(p, ink::Tool::Oval, r, c),
        Arrow => ink::icon(p, ink::Tool::Arrow, r, c),
        Line => ink::icon(p, ink::Tool::Line, r, c),
        Tool::Pen => ink::icon(p, ink::Tool::Pen, r, c),
        Text => p.icon(g::TEXT, r, 15.0, c),
        Eraser => p.icon('\u{E75C}', r, 15.0, c),
    }
}
/// What stands for a choice of the panel.
fn mark(p: &Painter, a: &Act, r: Rect, c: Color, tips: &[Option<String>; 2]) {
    let (x, y) = (r.cx(), r.cy());
    let small = r.center(15.0, 15.0);
    match a {
        Act::Fill(f) => {
            p.stroke(small, 3.0, 1.3, c);
            match f {
                Fill::Solid => p.fill(small.inset(2.5, 2.5), 1.5, c),
                _ => {
                    for d in [-4.0f32, 0.0, 4.0] {
                        let k = 6.0 - d.abs() / 2.0 - if d == 0.0 { 0.5 } else { 1.5 };
                        p.line((x + d / 2.0 - k, y + d / 2.0 + k), (x + d / 2.0 + k, y + d / 2.0 - k), 1.1, c);
                        if *f == Fill::Cross {
                            p.line((x + d / 2.0 - k, y - d / 2.0 - k), (x + d / 2.0 + k, y - d / 2.0 + k), 1.1, c);
                        }
                    }
                }
            }
        }
        Act::Wide(i) => p.line((x - 7.0, y), (x + 7.0, y), [1.2, 2.4, 4.4][*i], c),
        Act::Dash(d) => match d {
            Dash::Whole => p.line((x - 7.5, y), (x + 7.5, y), 1.8, c),
            Dash::Dashed => [-7.5, -1.8, 3.9].iter().for_each(|o| p.line((x + o, y), (x + o + 3.4, y), 1.8, c)),
            Dash::Dotted => (0..5).for_each(|i| p.circle(x - 7.0 + i as f32 * 3.5, y, 1.1, c)),
        },
        Act::Rough(true) => p.pen(&[(x - 8.0, y + 1.0), (x - 5.0, y - 3.5), (x - 1.5, y + 3.0), (x + 2.0, y - 3.5), (x + 5.0, y + 2.5), (x + 8.0, y - 1.0)], 1.6, c),
        Act::Rough(false) => p.line((x - 7.5, y + 4.0), (x + 7.5, y - 4.0), 1.6, c),
        Act::Round(on) => {
            let q = if *on { 6.0 } else { 0.0 };
            let v: Vec<At> = if *on { vec![(x - 6.0, y + 6.0), (x - 6.0, y - 6.0 + q), (x - 5.6, y - 4.0), (x - 4.0, y - 5.6), (x - 6.0 + q, y - 6.0), (x + 6.0, y - 6.0)] } else { vec![] };
            if *on {
                p.pen(&v, 1.6, c);
            } else {
                p.line((x - 6.0, y + 6.0), (x - 6.0, y - 6.0), 1.6, c);
                p.line((x - 6.0, y - 6.0), (x + 6.0, y - 6.0), 1.6, c);
            }
        }
        Act::Size(i) => p.text(["S", "M", "L", "XL"][*i], r, style([11.0, 12.5, 14.0, 13.0][*i], 600, c, Align::Center)),
        Act::Font(f) => {
            let t = if *f == Font::Code { "</>" } else { "Aa" };
            if let Some(l) = p.shared().page(t, family(*f), if *f == Font::Code { 11.0 } else { 14.0 }, 20.0, None, Align::Left) {
                p.laid(&l, x - l.size().0 / 2.0, y - 10.0, c);
            }
        }
        Act::Align(n) => {
            for (i, w) in [14.0, 8.0, 11.0].into_iter().enumerate() {
                let q = y - 5.0 + i as f32 * 5.0;
                let l = match n {
                    -1 => x - 7.0,
                    0 => x - w / 2.0,
                    _ => x + 7.0 - w,
                };
                p.line((l, q), (l + w, q), 1.5, c);
            }
        }
        Act::Tip(i) => {
            let d = if *i == 0 { -1.0 } else { 1.0 };
            let end = x + 7.0 * d;
            p.line((x - 7.0 * d, y), (end, y), 1.5, c);
            match tips[*i].as_deref() {
                None => {}
                Some("dot" | "circle") => p.circle(end - 2.5 * d, y, 3.2, c),
                Some("bar") => p.line((end, y - 4.5), (end, y + 4.5), 1.5, c),
                Some(t) => {
                    p.line((end - 5.0 * d, y - 4.5), (end, y), 1.5, c);
                    p.line((end - 5.0 * d, y + 4.5), (end, y), 1.5, c);
                    if t.starts_with("triangle") {
                        p.line((end - 5.0 * d, y - 4.5), (end - 5.0 * d, y + 4.5), 1.5, c);
                    }
                }
            }
        }
        _ => {
            let i = match a {
                Act::Order(true) => '\u{E74A}',
                Act::Order(false) => '\u{E74B}',
                Act::Double => g::COPY,
                Act::Group(true) => '\u{F168}',
                Act::Group(false) => '\u{E8E6}',
                _ => g::DELETE,
            };
            p.icon(i, r, 13.5, c);
        }
    }
}
