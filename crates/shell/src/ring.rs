//! The ring: a few things to do around the pointer. Win+Q asks for tools, Alt with something on the pointer for what can
//! be done with it, the Windows key and the right button for places a window can go to. `rancor_core::ring` has the numbers.
use crate::app::{App, Tick};
use crate::craft::{self, Ask, Craft, Node};
use crate::files::kit::{edit, edit_key, style};
use crate::jobs::Msg;
use crate::notes::Jot;
use crate::state::*;
use crate::ui::g;
use crate::win::{self, Button, Ev};
use rancor_compose::{Actor, Align, Painter, Stage, TextStyle};
use rancor_core::color::{Color, Palette};
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::listing::{extension, Kind};
use rancor_core::ring::{self, place, Put, Tool};
use rancor_core::stash::StashKind;
use rancor_core::tiling::{self, To, Zone};
use rancor_core::{rect, Rect};
use rancor_motion::Spring;
use rancor_platform::folder::{known, Done, Job, Known, Why};
use rancor_platform::{arrange, keys, util, wins};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// From the middle: the edge, where the signs are, and the hole with the words.
const EDGE: f32 = 150.0;
const MID: f32 = 104.0;
const HOLE: f32 = 47.0;
/// How large the drop of colour under a sign is.
const DROP: f32 = 38.0;
/// Room for the shadow around it.
const PAD: f32 = 36.0;
const HALF: f32 = EDGE + PAD;
/// Further out than this it is not meant any more.
const REACH: f32 = EDGE + 38.0;
/// The one for windows has two rows of places.
const NEAR: f32 = 78.0;
const FAR: f32 = 126.0;
const BORDER: f32 = 103.0;
const SMALL: f32 = 24.0;
/// So long somebody else may take to notice that our window is below what they are dragging.
const CATCH: u64 = 260;
/// The place to type a name in.
const FORM: (f32, f32) = (392.0, 96.0);

/// What happens to the files.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Craft(Craft),
    Zip,
    Unzip,
    Paths,
    Move(String),
    Copy(String),
    /// Ask where to; `true`: they move there.
    Choose(bool),
    Rename,
    Shelf,
    Phone,
    Look,
    Draw,
    /// What is written in a picture.
    Words,
    AddOn(rancor_core::addon::Name),
}
#[derive(Clone)]
enum Go {
    Act(Act),
    Ring(Vec<Slice>),
    Do(Do),
}
#[derive(Clone)]
struct Slice {
    glyph: char,
    label: String,
    /// Whether it is on, where that means something.
    on: Option<bool>,
    go: Go,
}
fn slice(glyph: char, label: &str, go: Go) -> Slice {
    Slice { glyph, label: label.into(), on: None, go }
}
fn act(glyph: char, label: &str, a: Act) -> Slice {
    slice(glyph, label, Go::Act(a))
}
fn job(glyph: char, label: &str, d: Do) -> Slice {
    slice(glyph, label, Go::Do(d))
}
/// The sign and the name of a tool.
pub fn face(t: Tool) -> (char, &'static str) {
    match t {
        Tool::AddOn(n) => crate::addons::ring_face(n),
        Tool::Shot => (g::CAMERA, tr("Screenshot")),
        Tool::Draw => (g::EDIT, tr("Draw")),
        Tool::Board => (g::BOARD, tr("Board")),
        Tool::Notes => (g::STASH, tr("Note")),
        Tool::Clips => (g::PASTE, tr("Clipboard")),
        Tool::Quiet => (g::MOON, tr("Quiet")),
        Tool::Awake => (g::CUP, tr("Stay awake")),
        Tool::Dim => (g::DIM, tr("Dim the rest")),
        Tool::Film => (g::VIDEO, tr("Record")),
        Tool::Words => (g::TEXT, tr("Copy text")),
        Tool::Colour => (g::PICKER, tr("Colour")),
        Tool::Shelf => (g::SHELF, tr("Shelf")),
        Tool::Mirror => (g::LENS, tr("Mirror")),
        Tool::Files => (g::FOLDER, tr("Files")),
        Tool::Activity => (g::CPU, tr("Activity")),
        Tool::Clean => (g::KEYBOARD, tr("Clean keys")),
        Tool::Emoji => (g::SMILE, tr("Emoji")),
        Tool::Search => (g::SEARCH, tr("Search")),
        Tool::Settings => (g::SETTINGS, tr("Settings")),
        Tool::Lock => (g::LOCK, tr("Lock")),
        Tool::Profiles => (g::PERSON, tr("Profiles")),
        Tool::Timer => (g::TIMER, tr("Timer")),
    }
}
struct Room {
    /// Empty for the first one.
    name: String,
    slices: Vec<Slice>,
    letters: Vec<char>,
}
impl Room {
    fn new(name: &str, all: Vec<Slice>) -> Room {
        let (mut v, rest) = ring::split(&all);
        if !rest.is_empty() {
            v.push(slice(g::MORE, tr("More"), Go::Ring(rest)));
        }
        let names: Vec<&str> = v.iter().map(|s| s.label.as_str()).collect();
        Room { name: name.into(), letters: ring::letters(&names), slices: v }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// It waits for a click, a flick or a key.
    Click,
    /// Nothing is to be seen yet: is there something on the pointer?
    Catch,
    /// Files or a text are on the pointer, over it.
    Drag,
    /// A window is held; its place is chosen by letting go.
    Window(isize),
    /// A name is being typed.
    Form,
    /// It is on its way out.
    Gone,
}
/// What is being asked for.
#[derive(Clone, Debug, PartialEq)]
enum Asking {
    Rename,
    For(Ask),
    /// The password of a document, to go on with this.
    Key(Craft),
    /// Whether the model for cutting out may be fetched.
    Model,
}
impl Asking {
    /// Nobody may read over the shoulder.
    fn secret(&self) -> bool {
        matches!(self, Asking::Key(_) | Asking::For(Ask::Lock))
    }
    /// What it is about, what Enter does, and what may be typed.
    fn words(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Asking::Rename => (tr("Rename"), tr("Enter to rename, Esc to leave it"), ""),
            Asking::For(Ask::Size) => (tr("How large may it be?"), tr("Enter to make it"), tr("25 MB, 500 KB…")),
            Asking::For(Ask::Pages) => (tr("Which pages?"), tr("Enter to take them out"), tr("1-3, 5, 8-")),
            Asking::For(Ask::Lock) => (tr("The new password"), tr("Leave it empty to unlock"), tr("Nobody can open it without")),
            Asking::Key(_) => (tr("It is locked"), tr("Enter to go on"), tr("Its password")),
            Asking::Model => (tr("Cutting out needs a free model"), "", ""),
        }
    }
}
struct Form {
    ask: Asking,
    text: TextBox,
    pulled: bool,
    /// That was not it.
    wrong: bool,
}
pub struct Ring {
    win: isize,
    stage: Stage,
    scale: f32,
    monitor: isize,
    /// The screen, in pixels of the desktop.
    screen: Rect,
    /// The middle, in pixels of the window.
    mid: (f32, f32),
    plate: Actor,
    spot: Actor,
    face: Actor,
    /// The signs that were there before these.
    old: Option<Actor>,
    card: Option<Actor>,
    mode: Mode,
    rooms: Vec<Room>,
    lit: Option<usize>,
    /// Which place, for a window.
    put: Option<Put>,
    files: Vec<String>,
    text: Option<String>,
    /// The pointer was here when it opened; until it moves, nothing is meant.
    still: Option<(f32, f32)>,
    /// Somebody uses the keys, so the letters are shown.
    keyed: bool,
    /// The keyboard was taken from this window, or the hook gives us the keys.
    before: Option<isize>,
    form: Option<Form>,
    /// What is caught is for the shelf.
    shelf: bool,
}

/// What can be made of files, as slices.
fn slices(v: Vec<Node>) -> Vec<Slice> {
    v.into_iter()
        .map(|n| match n {
            Node::One(i, l, c) => slice(i, &l, Go::Do(Do::Craft(c))),
            Node::Many(i, l, k) => slice(i, &l, Go::Ring(slices(k))),
        })
        .collect()
}
/// In the middle of it, on as many lines as it needs.
fn middle(p: &Painter, t: &str, r: Rect, size: f32, c: Color) {
    let h = p.height(t, size, 650, r.w);
    p.text(t, rect(r.x, r.cy() - h / 2.0, r.w, h + 2.0), TextStyle { wrap: true, ..style(size, 650, c, Align::Center) });
}
/// The name of a file, without where it is.
pub fn name(p: &str) -> &str {
    p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p)
}
/// What to call several of them.
pub fn called(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [one] => name(one).into(),
        _ => rancor_core::i18n::plural(v.len() as u64, "file", "files", ["plik", "pliki", "plików"]),
    }
}
fn put_name(p: Put) -> &'static str {
    match p {
        Put::Max => tr("Fill the screen"),
        Put::TopRight => tr("Top right"),
        Put::Right => tr("Right half"),
        Put::BottomRight => tr("Bottom right"),
        Put::Down => tr("Put away"),
        Put::BottomLeft => tr("Bottom left"),
        Put::Left => tr("Left half"),
        Put::TopLeft => tr("Top left"),
        Put::NextScreen => tr("Next screen"),
        Put::Float => tr("Float in a corner"),
        Put::RightThird => tr("Right third"),
        Put::Close => tr("Close"),
        Put::NextDesk => tr("Next desktop"),
        Put::Middle => tr("Centre"),
        Put::LeftThird => tr("Left third"),
        Put::PrevDesk => tr("Previous desktop"),
    }
}
fn zone(p: Put) -> Option<Zone> {
    let quarter = |z: Zone, y: u8| Zone { y, h: 6, ..z };
    Some(match p {
        Put::Max => tiling::ALL,
        Put::Left => tiling::LEFT,
        Put::Right => tiling::RIGHT,
        Put::TopLeft => quarter(tiling::LEFT, 0),
        Put::TopRight => quarter(tiling::RIGHT, 0),
        Put::BottomLeft => quarter(tiling::LEFT, 6),
        Put::BottomRight => quarter(tiling::RIGHT, 6),
        Put::LeftThird => tiling::THIRDS[0],
        Put::RightThird => tiling::THIRDS[2],
        _ => return None,
    })
}
fn put_glyph(p: Put) -> char {
    match p {
        Put::NextScreen => g::SCREEN,
        Put::Float => g::FLOAT,
        Put::Close => g::CLOSE,
        Put::NextDesk => g::RIGHT,
        Put::PrevDesk => g::LEFT,
        Put::Middle => g::MIDDLE,
        Put::Down => g::MINIMIZE,
        _ => ' ',
    }
}
/// A small screen with the part in it that the window gets.
fn tiny(p: &Painter, x: f32, y: f32, z: Zone, ink: Color) {
    let r = rect(x - 10.5, y - 7.5, 21.0, 15.0);
    p.stroke(r, 3.0, 1.2, ink.alpha(0.55));
    let q = r.inset(2.4, 2.4);
    let at = rect(q.x + q.w * z.x as f32 / 12.0, q.y + q.h * z.y as f32 / 12.0, q.w * z.w as f32 / 12.0, q.h * z.h as f32 / 12.0);
    p.fill(at, 1.4, ink);
}
fn plate(p: &Painter, c: &Palette) {
    // Softer the further out, and a little lower than what throws it.
    for i in 0..18 {
        p.circle(HALF, HALF + 5.0, EDGE + 28.0 - i as f32 * 1.7, Color::BLACK.alpha(if c.dark { 0.020 } else { 0.011 }));
    }
    let all = rect(HALF - EDGE, HALF - EDGE, 2.0 * EDGE, 2.0 * EDGE);
    let base = crate::snap::plate(c);
    p.fill_gradient(
        all,
        EDGE,
        &[(0.0, if c.dark { base.mix(Color::WHITE, 0.075).alpha(base.a) } else { base }), (1.0, if c.dark { base } else { base.mix(Color::BLACK, 0.035).alpha(base.a) })],
        false,
    );
    p.stroke_gradient(all.inset(0.5, 0.5), EDGE, 1.0, &[(0.0, c.text.alpha(0.24)), (1.0, c.text.alpha(0.07))], false);
}
/// The hole with a thin edge, and what it says.
fn heart(p: &Painter, c: &Palette, r: f32) {
    p.circle(HALF, HALF, r, c.text.alpha(if c.dark { 0.055 } else { 0.04 }));
    p.oval(rect(HALF - r, HALF - r, 2.0 * r, 2.0 * r), 1.0, c.text.alpha(0.08));
}

impl Ring {
    /// Everything it needs, and nothing of it to be seen. `at`: a point of the desktop.
    fn new(a: &App, at: (i32, i32), mode: Mode) -> Result<Ring> {
        let on = util::monitor_at(at.0, at.1);
        let s = a.screens.iter().find(|s| s.m.id == on).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let win = if matches!(mode, Mode::Window(_)) { win::pane(m.x, m.y, m.w, m.h)? } else { win::board(m.x, m.y, m.w, m.h)? };
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let (plate, spot, face) = (stage.actor((8.0, 8.0))?, stage.actor((8.0, 8.0))?, stage.actor((8.0, 8.0))?);
            Ok(Ring {
                win,
                stage,
                scale: k,
                monitor: m.id,
                screen: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32),
                mid: ((at.0 - m.x) as f32, (at.1 - m.y) as f32),
                plate,
                spot,
                face,
                old: None,
                card: None,
                mode,
                rooms: vec![],
                lit: None,
                put: None,
                files: vec![],
                text: None,
                still: None,
                keyed: false,
                before: None,
                form: None,
                shelf: false,
            })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    /// The whole picture, `by` times as large as it is.
    fn all(&self, by: f32) -> Rect {
        let r = HALF * self.scale * by;
        rect(self.mid.0 - r, self.mid.1 - r, 2.0 * r, 2.0 * r)
    }
    fn windowed(&self) -> bool {
        matches!(self.mode, Mode::Window(_))
    }
    /// It opens around this point of its window.
    fn show(&mut self, a: &App, at: (f32, f32)) -> Result<()> {
        let (c, k, now) = (&a.st.pal, self.scale, Instant::now());
        self.mid = ring::middle(at, rect(0.0, 0.0, self.screen.w, self.screen.h), (EDGE + 8.0) * k);
        self.still = Some(at);
        self.stage.paint(&mut self.plate, (2.0 * HALF, 2.0 * HALF), k, |p| plate(p, c))?;
        let r = if self.windowed() { SMALL } else { DROP };
        self.stage.paint(&mut self.spot, (2.0 * r, 2.0 * r), k, |p| {
            let b = p.area();
            p.fill_gradient(b, r, &[(0.0, c.accent.mix(Color::WHITE, 0.14)), (1.0, c.accent)], false);
            p.stroke_gradient(b.inset(0.5, 0.5), r, 1.0, &[(0.0, Color::WHITE.alpha(0.32)), (1.0, Color::WHITE.alpha(0.04))], false);
        })?;
        self.letter(a)?;
        let spring = a.motion.follow().map(|_| Spring::new(26.0, 0.78));
        for (x, small) in [(&mut self.plate, 0.62), (&mut self.face, 0.5)] {
            let half = HALF * k;
            let at = |by: f32| rect(self.mid.0 - half * by, self.mid.1 - half * by, 2.0 * half * by, 2.0 * half * by);
            x.go(now, at(if spring.is_some() { small } else { 1.0 }), None)?;
            x.go(now, at(1.0), spring)?;
            x.fade(now, 1.0, a.motion.follow().map(|_| Spring::new(38.0, 1.0)))?;
        }
        self.stage.commit();
        Ok(())
    }
    /// The signs, their names, and the words in the middle.
    fn letter(&mut self, a: &App) -> Result<()> {
        let (c, k) = (&a.st.pal, self.scale);
        let (lit, put, keyed, drag) = (self.lit, self.put, self.keyed, self.mode == Mode::Drag);
        let room = self.rooms.last();
        let what = if self.text.is_some() { tr("Text").to_string() } else { called(&self.files) };
        let picture = self.files.first().is_some_and(|p| Kind::of(p, false) == Kind::Image);
        let back = self.rooms.len() > 1;
        let windowed = self.windowed();
        self.stage.paint(&mut self.face, (2.0 * HALF, 2.0 * HALF), k, |p| {
            if windowed {
                for (row, r) in [(ring::NEAR, NEAR), (ring::FAR, FAR)] {
                    for (i, w) in row.into_iter().enumerate() {
                        let (x, y) = place(i, 8, r);
                        let (x, y) = (HALF + x, HALF + y);
                        let ink = if put == Some(w) { Color::WHITE } else { c.text.alpha(if r == FAR { 0.78 } else { 0.92 }) };
                        match zone(w) {
                            Some(z) => tiny(p, x, y, z, ink),
                            None => p.icon(put_glyph(w), rect(x - 12.0, y - 12.0, 24.0, 24.0), 14.0, ink),
                        }
                    }
                }
                heart(p, c, 46.0);
                let r = rect(HALF - 41.0, HALF - 24.0, 82.0, 48.0);
                return match put {
                    Some(w) => middle(p, put_name(w), r, 12.5, c.text),
                    None => p.icon(g::WINDOW, r, 20.0, c.dim),
                };
            }
            let Some(room) = room else { return };
            let n = room.slices.len();
            for (i, s) in room.slices.iter().enumerate() {
                let (x, y) = place(i, n, MID);
                let (x, y) = (HALF + x, HALF + y);
                let on = lit == Some(i);
                let ink = match s.on {
                    _ if on => Color::WHITE,
                    Some(true) => c.accent,
                    _ => c.text,
                };
                p.icon(s.glyph, rect(x - 16.0, y - 23.0, 32.0, 28.0), 20.0, ink);
                p.text(&s.label, rect(x - 40.0, y + 7.0, 80.0, 15.0), style(10.5, 550, if on { Color::WHITE } else { ink.alpha(0.78) }, Align::Center));
                if matches!(s.go, Go::Ring(_)) {
                    // There is more behind it.
                    let t = ring::angle(i, n);
                    let at = |r: f32, by: f32| (HALF + r * (t + by).sin(), HALF - r * (t + by).cos());
                    p.pen(&[at(EDGE - 9.5, -0.026), at(EDGE - 6.0, 0.0), at(EDGE - 9.5, 0.026)], 1.4, c.text.alpha(0.42));
                }
                if keyed {
                    let (x, y) = place(i, n, EDGE - 15.0);
                    let side = if i * 2 == n || i == 0 { 26.0 } else { 0.0 };
                    let q = rect(HALF + x - 8.0 + side, HALF + y - 8.0, 16.0, 16.0);
                    p.fill(q, 4.5, c.text.alpha(0.14));
                    p.text(&room.letters[i].to_string(), q, style(10.0, 650, c.text, Align::Center));
                }
            }
            heart(p, c, HOLE);
            let r = rect(HALF - 41.0, HALF - 30.0, 82.0, 60.0);
            match lit.and_then(|i| room.slices.get(i)) {
                Some(s) => match s.on {
                    Some(on) => {
                        middle(p, &s.label, rect(r.x, r.y + 8.0, r.w, 32.0), 12.5, c.text);
                        p.text(if on { tr("On") } else { tr("Off") }, rect(r.x, r.y + 40.0, r.w, 14.0), style(10.5, 550, if on { c.accent } else { c.dim }, Align::Center));
                    }
                    None => middle(p, &s.label, r, 12.5, c.text),
                },
                None if back && !drag => {
                    p.icon(g::BACK, rect(r.x, r.y + 8.0, r.w, 20.0), 14.0, c.dim);
                    p.text(&room.name, rect(r.x, r.y + 30.0, r.w, 18.0), style(11.0, 600, c.dim, Align::Center));
                }
                None if !what.is_empty() => {
                    p.icon(if picture { g::PICTURE } else { g::FILE }, rect(r.x, r.y + 6.0, r.w, 22.0), 17.0, c.text);
                    p.text(&what, rect(r.x, r.y + 31.0, r.w, 16.0), style(10.5, 550, c.dim, Align::Center));
                }
                None => p.icon(g::CLOSE, r, 13.0, c.dim),
            }
        })
    }
    /// The drop of colour goes there, or away.
    fn light(&mut self, a: &App, at: Option<(f32, f32)>) -> Result<()> {
        let now = Instant::now();
        let k = self.scale;
        let quick = a.motion.follow();
        let r = if self.windowed() { SMALL } else { DROP };
        match at {
            Some((x, y)) => {
                let to = |by: f32| rect(self.mid.0 + (x - r * by) * k, self.mid.1 + (y - r * by) * k, 2.0 * r * by * k, 2.0 * r * by * k);
                if !self.spot.seen() {
                    self.spot.go(now, to(if quick.is_some() { 0.6 } else { 1.0 }), None)?;
                }
                self.spot.go(now, to(1.0), quick.map(|_| Spring::new(30.0, 0.74)))?;
                self.spot.fade(now, 1.0, quick.map(|_| Spring::new(44.0, 1.0)))
            }
            None => self.spot.fade(now, 0.0, quick.map(|_| Spring::new(34.0, 1.0))),
        }
    }
    fn choose(&mut self, a: &App, lit: Option<usize>) {
        if lit == self.lit {
            return;
        }
        self.lit = lit;
        let n = self.rooms.last().map_or(1, |r| r.slices.len());
        let _ = self.light(a, lit.map(|i| place(i, n, MID)));
        let _ = self.letter(a);
        self.stage.commit();
    }
    /// Which slice the pointer means at this point of the window.
    fn over(&mut self, x: f32, y: f32) -> Option<usize> {
        let k = self.scale;
        if let Some((sx, sy)) = self.still {
            if (x - sx).hypot(y - sy) < 6.0 * k {
                return None;
            }
            self.still = None;
        }
        let (dx, dy) = ((x - self.mid.0) / k, (y - self.mid.1) / k);
        let n = self.rooms.last()?.slices.len();
        ring::slice(dx, dy, n, HOLE).filter(|_| !ring::outer(dx, dy, REACH))
    }
    fn far(&self, x: f32, y: f32) -> bool {
        ring::outer((x - self.mid.0) / self.scale, (y - self.mid.1) / self.scale, REACH)
    }
    /// Another ring takes the place of this one: `deeper` or back.
    fn turn(&mut self, a: &App, deeper: bool) -> Result<()> {
        let now = Instant::now();
        let calm = a.motion.follow().map(|_| Spring::new(30.0, 1.0));
        let mut face = self.stage.actor((8.0, 8.0))?;
        std::mem::swap(&mut face, &mut self.face);
        face.go(now, self.all(if deeper { 1.22 } else { 0.7 }), calm)?;
        face.fade(now, 0.0, calm)?;
        self.old = Some(face);
        self.lit = None;
        self.light(a, None)?;
        self.letter(a)?;
        let small = if calm.is_none() {
            1.0
        } else if deeper {
            0.66
        } else {
            1.2
        };
        self.face.go(now, self.all(small), None)?;
        self.face.go(now, self.all(1.0), a.motion.follow().map(|_| Spring::new(26.0, 0.8)))?;
        self.face.fade(now, 1.0, calm)?;
        self.stage.commit();
        Ok(())
    }
    /// Where the card with the name is.
    fn card_at(&self) -> Rect {
        let k = self.scale;
        let (w, h) = (FORM.0 * k, FORM.1 * k);
        let fit = |v: f32, most: f32, n: f32| (v - n / 2.0).clamp(12.0 * k, (most - n - 12.0 * k).max(12.0 * k));
        rect(fit(self.mid.0, self.screen.w, w).round(), fit(self.mid.1, self.screen.h, h).round(), w.ceil(), h.ceil())
    }
    fn write(&mut self, a: &App) -> Result<()> {
        let (c, k) = (&a.st.pal, self.scale);
        let (Some(f), Some(card)) = (&self.form, &mut self.card) else { return Ok(()) };
        self.stage.paint(card, FORM, k, |p| {
            let q = p.area();
            p.fill(q, 22.0, crate::snap::plate(c));
            p.stroke_gradient(q.inset(0.5, 0.5), 22.0, 1.0, &[(0.0, c.text.alpha(0.24)), (1.0, c.text.alpha(0.08))], false);
            let (title, does, sample) = f.ask.words();
            p.text(title, rect(20.0, 13.0, 220.0, 18.0), style(12.0, 600, if f.wrong { rancor_core::color::rgb(0xff453a) } else { c.dim }, Align::Left));
            if f.ask == Asking::Model {
                let t = tr("30 MB, fetched once from GitHub and Hugging Face. Pictures stay on this computer. Enter to fetch it, Esc to leave it.");
                p.text(t, rect(20.0, 36.0, q.w - 40.0, 48.0), TextStyle { wrap: true, ..style(12.5, 400, c.text, Align::Left) });
                return;
            }
            p.text(does, rect(150.0, 13.0, q.w - 170.0, 18.0), style(11.0, 400, c.faint, Align::Right));
            let r = rect(14.0, 40.0, q.w - 28.0, 40.0);
            p.fill(r, 13.0, c.text.alpha(0.07));
            p.stroke(r.inset(0.5, 0.5), 13.0, 1.0, c.accent.alpha(0.85));
            if f.text.text.is_empty() {
                p.text(sample, r.inset(13.0, 0.0), style(15.0, 400, c.faint, Align::Left));
            }
            let caret = if f.ask.secret() {
                let dots = TextBox { text: "•".repeat(f.text.text.chars().count()), ..f.text.clone() };
                edit(p, c, &dots, r.inset(13.0, 0.0), 15.0)
            } else {
                edit(p, c, &f.text, r.inset(13.0, 0.0), 15.0)
            };
            p.fill(caret, 0.7, c.accent);
        })?;
        self.stage.commit();
        Ok(())
    }
    pub fn beats(&self) -> bool {
        self.windowed()
    }
}
fn drop_it(r: Ring) {
    let w = r.win;
    win::visible(w, false);
    crate::drop::refuse(w);
    drop(r);
    win::destroy(w);
}

impl App {
    // Opening it.

    /// Win+Q, or a click on its name: open, or close what is open.
    pub fn toggle_ring(&mut self) {
        if self.ring.as_ref().is_some_and(|r| r.mode != Mode::Gone) {
            return self.end_ring();
        }
        // What was copied a moment ago is what somebody wants to do something with.
        let fresh = self.st.stash.items.first().filter(|i| util::now() - i.at < 20 && !i.pinned && self.st.cfg.ring.files);
        if let Some(StashKind::Files(v)) = fresh.map(|i| &i.kind) {
            let v = v.clone();
            return self.ring_for(v);
        }
        self.open_ring(Room::new("", self.tools()), vec![]);
    }
    /// What can be done with these files, without a drag.
    pub fn ring_for(&mut self, files: Vec<String>) {
        let room = self.room_for(&files, None);
        self.open_ring(room, files);
    }
    fn open_ring(&mut self, room: Room, files: Vec<String>) {
        if self.run.hands_off || self.snap.is_some() || self.mission.is_some() || self.sketch_on() {
            return;
        }
        self.drop_ring();
        self.close(false);
        self.hide_tip();
        let at = util::cursor();
        let Ok(mut r) = Ring::new(self, at, Mode::Click) else { return };
        r.rooms = vec![room];
        r.files = files;
        let here = r.mid;
        if r.show(self, here).is_err() {
            return drop_it(r);
        }
        win::visible(r.win, true);
        win::raise(r.win);
        self.ring = Some(r);
        self.ring_keys();
        crate::uia::announce(self, tr("Ring"));
    }
    /// The keys come to it while it is open.
    fn ring_keys(&mut self) {
        let Some(r) = &mut self.ring else { return };
        if r.before.is_none() {
            if self.run.trial && !self.run.keys {
                // Nobody listens to the keys there, so the window has to have them.
                r.before = Some(wins::foreground());
                win::focus(r.win);
            } else {
                r.before = Some(0);
                keys::take(60_000);
            }
        }
    }
    /// Alt was tapped while a button is held: is there something on the pointer that can be dropped?
    pub fn ring_catch(&mut self) {
        if self.st.cfg.ring.files {
            self.ring_catch_for(false);
        }
    }
    /// `shelf`: if there is, the small shelf comes out, not the ring.
    pub fn ring_catch_for(&mut self, shelf: bool) {
        if self.run.hands_off || self.ring.is_some() || self.snap.is_some() || self.mission.is_some() || self.sketch_on() {
            return;
        }
        let Ok(mut r) = Ring::new(self, util::cursor(), Mode::Catch) else { return };
        r.shelf = shelf;
        crate::drop::accept_all(r.win);
        r.stage.commit();
        win::visible(r.win, true);
        win::raise(r.win);
        self.ring = Some(r);
        self.after(Tick::Ring, CATCH);
    }
    /// The Windows key and the right button on a window.
    pub fn ring_pick(&mut self) {
        if !self.st.cfg.ring.windows || self.run.hands_off || self.snap.is_some() || self.mission.is_some() {
            return;
        }
        self.drop_ring();
        let at = util::cursor();
        let h = wins::at(at.0, at.1);
        self.windows();
        if !self.st.owner.contains_key(&h) || wins::fullscreen(h).is_some() {
            return;
        }
        let Ok(mut r) = Ring::new(self, at, Mode::Window(h)) else { return };
        let here = r.mid;
        if r.show(self, here).is_err() {
            return drop_it(r);
        }
        // It is where the pointer is, even beside the edge: what counts is which way it goes.
        r.still = None;
        win::visible(r.win, true);
        win::raise(r.win);
        self.close(false);
        self.ring = Some(r);
        keys::take(20_000);
    }
    /// Let go: the window goes where the pointer went.
    pub fn ring_picked(&mut self) {
        self.ring_step();
        let Some(r) = self.ring.as_ref().filter(|r| r.windowed()) else { return };
        let Mode::Window(h) = r.mode else { return };
        let (put, monitor) = (r.put, r.monitor);
        self.end_ring();
        if let Some(p) = put {
            self.put_window(h, p, monitor);
        }
    }
    fn put_window(&mut self, h: isize, p: Put, monitor: isize) {
        let to = match p {
            Put::Max => To::Max,
            Put::Down => To::Away,
            Put::Close => return wins::close(h),
            Put::Float => return self.float(Some(h)),
            Put::NextDesk | Put::PrevDesk => {
                let _ = self.desks_to().send(rancor_platform::desks::Cmd::Beside(h, p == Put::PrevDesk));
                return;
            }
            Put::NextScreen => return util::thread("arrange", move || arrange::over(h)),
            Put::Middle => return util::thread("arrange", move || wins::arrange(h, wins::Spot::Middle)),
            _ => match zone(p) {
                Some(z) => To::Zone(z),
                None => return,
            },
        };
        wins::activate(h);
        util::thread("arrange", move || {
            arrange::send(h, to, monitor);
        });
    }
    /// One picture later, while a window is held.
    pub fn ring_step(&mut self) {
        let Some(mut r) = self.ring.take() else { return };
        if let Mode::Window(h) = r.mode {
            let (x, y) = util::cursor();
            let k = r.scale;
            let (dx, dy) = ((x as f32 - r.screen.x - r.mid.0) / k, (y as f32 - r.screen.y - r.mid.1) / k);
            let put = ring::put(dx, dy, 30.0, BORDER);
            if put != r.put {
                r.put = put;
                let i = ring::slice(dx, dy, 8, 0.0).unwrap_or(0);
                let at = put.map(|_| place(i, 8, if ring::outer(dx, dy, BORDER) { FAR } else { NEAR }));
                let _ = r.light(self, at);
                let _ = r.letter(self);
                r.stage.commit();
                let to = put.and_then(zone).and_then(|z| {
                    let (free, now) = (arrange::free(r.monitor)?, wins::seen(h)?);
                    let gap = if put == Some(Put::Max) { 0.0 } else { (self.st.cfg.tiles.gap as f32 * k).round() };
                    Some(arrange::Aim { win: h, now, monitor: r.monitor, seen: z.place(free, gap) })
                });
                self.aim_at(to);
                // Its picture belongs above the preview.
                win::raise(r.win);
            }
        }
        self.ring = Some(r);
    }

    // What is in it.

    fn tool(&self, t: Tool) -> Slice {
        let st = &self.st;
        let on = |s: Slice, on: bool| Slice { on: Some(on), ..s };
        let (glyph, name) = face(t);
        match t {
            Tool::AddOn(n) => act(glyph, name, Act::AddOn(crate::addons::Ad::Ring(n, vec![]))),
            Tool::Shot => act(glyph, name, Act::Snap(rancor_core::snap::Mode::Area)),
            Tool::Draw => act(glyph, name, Act::Sketch),
            Tool::Board => act(glyph, name, Act::Board),
            Tool::Notes => act(glyph, name, Act::Open(What::Notes(0))),
            Tool::Clips => act(glyph, name, Act::Open(What::Clips)),
            Tool::Quiet => on(act(glyph, name, Act::Quiet), st.cfg.alerts.do_not_disturb),
            Tool::Awake => on(act(glyph, name, Act::Awake(if st.awake.is_some() { None } else { Some(i64::MAX) })), st.awake.is_some()),
            Tool::Profiles => {
                let now = self.worn.as_ref().map(|w| w.name.as_str());
                let all = st.cfg.profiles.all.iter().map(|p| on(act(crate::profile::glyph(p.kind), tr_name(&p.name), Act::Profile(p.name.clone())), now == Some(p.name.as_str())));
                let more = [act(g::MORE, tr("Panel"), Act::Open(What::Profile))];
                slice(glyph, name, Go::Ring(all.chain(more).collect()))
            }
            Tool::Dim => on(act(glyph, name, Act::Dim), st.cfg.tiles.dim),
            Tool::Film => on(act(glyph, name, Act::Film), st.film.is_some()),
            Tool::Words => act(glyph, name, Act::Snap(rancor_core::snap::Mode::Text)),
            Tool::Colour => act(glyph, name, Act::ColorPicker),
            Tool::Timer => {
                let min = |m: i64| act(g::TIMER, &format!("{m} min"), Act::Timer(m * 60));
                let mut v: Vec<Slice> = [5, 10, 15, 30, 45, 60].map(min).into();
                v.push(act(g::FOCUS, tr("Focus"), Act::Focus));
                if st.timer.is_some() {
                    v.insert(0, act(g::STOP, tr("Stop"), Act::TimerStop));
                }
                slice(glyph, name, Go::Ring(v))
            }
            Tool::Shelf => act(glyph, name, Act::Basket),
            Tool::Mirror => act(glyph, name, Act::Look),
            Tool::Files => act(glyph, name, Act::Files),
            Tool::Activity => act(glyph, name, Act::Open(What::Activity)),
            Tool::Clean => act(glyph, name, Act::Clean),
            Tool::Emoji => act(glyph, name, Act::Open(What::Emoji)),
            Tool::Search => act(glyph, name, Act::Open(What::Start)),
            Tool::Settings => act(glyph, name, Act::Open(What::Settings(Page::General))),
            Tool::Lock => act(glyph, name, Act::Session(Session::Lock)),
        }
    }
    fn tools(&self) -> Vec<Slice> {
        let there = |t: &Tool| match t {
            Tool::Profiles => self.st.cfg.profiles.on,
            Tool::Mirror => self.st.island(),
            Tool::Clips => self.st.cfg.feeds.clipboard,
            Tool::AddOn(n) => self.st.addon(*n).is_some(),
            _ => true,
        };
        self.st.cfg.ring.tools.iter().filter(|t| there(t)).map(|t| self.tool(*t)).collect()
    }
    fn room_for(&self, files: &[String], text: Option<&str>) -> Room {
        if let Some(t) = text {
            let t = t.to_string();
            let web = self.st.cfg.search.engine.url(t.trim());
            return Room::new(
                "",
                vec![
                    act(g::COPY, tr("Copy"), Act::Copy(t.clone())),
                    act(g::STASH, tr("Note"), Act::Jot(Jot::Add(t.clone()))),
                    act(g::SEARCH, tr("Search the web"), Act::Url(web)),
                    act(g::TODO, tr("To-do"), Act::Todo(t)),
                ],
            );
        }
        let one = files.len() == 1;
        let places = |to: fn(String) -> Do, moves: bool| {
            let mut v: Vec<Slice> = [
                (g::SCREEN, tr("Desktop"), Known::Desktop),
                (g::FILE, tr("Documents"), Known::Documents),
                (g::DOWNLOAD, tr("Downloads"), Known::Downloads),
                (g::PICTURE, tr("Pictures"), Known::Pictures),
            ]
            .into_iter()
            .filter_map(|(i, n, k)| Some(job(i, n, to(known(k)?))))
            .collect();
            v.push(job(g::MORE, tr("Choose…"), Do::Choose(moves)));
            v
        };
        let archive = files.iter().all(|f| matches!(extension(f).as_str(), "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst"));
        let folder = one && std::path::Path::new(&files[0]).is_dir();
        let mut general = vec![if archive { job(g::OPEN, tr("Unpack"), Do::Unzip) } else { job('\u{F012}', tr("Zip"), Do::Zip) }];
        general.push(job(g::LINK, tr("Copy path"), Do::Paths));
        general.push(slice(g::FOLDER, tr("Move to…"), Go::Ring(places(Do::Move, true))));
        general.push(slice(g::COPY, tr("Copy to…"), Go::Ring(places(Do::Copy, false))));
        if one {
            general.push(job(g::EDIT, tr("Rename"), Do::Rename));
        }
        general.push(job(g::SHELF, tr("Shelf"), Do::Shelf));
        for (n, _) in self.st.addons.all.iter().filter(|a| a.1.ring.as_ref().is_some_and(|r| r.files) && self.st.addon(a.0).is_some()) {
            let (glyph, name) = crate::addons::ring_face(*n);
            general.push(job(glyph, name, Do::AddOn(*n)));
        }
        if self.st.cfg.share.on {
            general.push(job(g::PHONE, tr("To the phone"), Do::Phone));
        }
        for f in self.st.friends.ready(&self.st.cfg.link) {
            general.push(job(crate::friends::glyph(f.kind), &tr("To {}").replace("{}", &f.name), Do::Craft(Craft::Send(f.id.clone()))));
        }
        if one && !folder {
            general.push(job(g::LENS, tr("Preview"), Do::Look));
        }
        let mut v = slices(craft::offers(files, true));
        if v.is_empty() {
            return Room::new("", general);
        }
        if one && Kind::of(&files[0], false) == Kind::Image {
            v.insert(3.min(v.len()), job(g::EDIT, tr("Draw or crop"), Do::Draw));
            v.push(job(g::TEXT, tr("Copy text"), Do::Words));
        }
        if one && v.len() < ring::MOST - 1 {
            v.push(job(g::LENS, tr("Preview"), Do::Look));
        }
        v.push(job(g::SHELF, tr("Shelf"), Do::Shelf));
        v.push(slice(g::FILE, tr("File"), Go::Ring(general.into_iter().filter(|s| !matches!(s.go, Go::Do(Do::Shelf))).collect())));
        Room::new("", v)
    }

    // Using it.

    fn with_ring(&mut self, f: impl FnOnce(&mut App, &mut Ring)) {
        if let Some(mut r) = self.ring.take() {
            f(self, &mut r);
            self.ring = Some(r);
        }
    }
    fn ring_go(&mut self, i: usize) {
        let Some(r) = &mut self.ring else { return };
        let Some(s) = r.rooms.last().and_then(|x| x.slices.get(i)).cloned() else { return };
        match s.go {
            Go::Ring(v) => {
                r.rooms.push(Room::new(&s.label, v));
                r.mode = Mode::Click;
                r.still = None;
                self.with_ring(|a, r| {
                    let _ = r.turn(a, true);
                });
                self.ring_keys();
            }
            Go::Act(a) => {
                self.end_ring();
                let at = self.keyboard();
                self.act(a, at);
            }
            Go::Do(Do::Rename) => self.ring_form(Asking::Rename),
            Go::Do(Do::Craft(Craft::Ask(a))) => self.ring_form(Asking::For(a)),
            Go::Do(d) => {
                let files = std::mem::take(&mut r.files);
                self.end_ring();
                self.do_with(d, files);
            }
        }
    }
    fn ring_back(&mut self) {
        let Some(r) = &mut self.ring else { return };
        if r.rooms.len() < 2 {
            return self.end_ring();
        }
        r.rooms.pop();
        r.still = None;
        self.with_ring(|a, r| {
            let _ = r.turn(a, false);
        });
    }
    pub fn ring_key(&mut self, vk: u16, shift: bool) {
        let Some(r) = &mut self.ring else { return };
        if r.windowed() {
            if VIRTUAL_KEY(vk) == VK_ESCAPE {
                self.end_ring();
            }
            return;
        }
        if r.mode != Mode::Click {
            return;
        }
        let Some(room) = r.rooms.last() else { return };
        let n = room.slices.len();
        let way = match VIRTUAL_KEY(vk) {
            VK_ESCAPE | VK_BACK => return self.ring_back(),
            VK_RETURN | VK_SPACE => match r.lit {
                Some(i) => return self.ring_go(i),
                None => return,
            },
            VK_UP => (0.0, -1.0),
            VK_DOWN => (0.0, 1.0),
            VK_LEFT => (-1.0, 0.0),
            VK_RIGHT => (1.0, 0.0),
            VK_TAB => {
                let i = r.lit.map_or(0, |i| if shift { (i + n - 1) % n } else { (i + 1) % n });
                return self.ring_light(i);
            }
            _ => {
                // The keys of letters and digits have the numbers of these.
                if let Some(i) = char::from_u32(vk as u32).and_then(|c| room.letters.iter().position(|l| *l == c)) {
                    self.ring_light(i);
                    self.ring_go(i);
                }
                return;
            }
        };
        if let Some(i) = ring::step(r.lit, way, n) {
            self.ring_light(i);
        }
    }
    fn ring_light(&mut self, i: usize) {
        self.with_ring(|a, r| {
            r.keyed = true;
            r.lit = None;
            r.choose(a, Some(i));
            if let Some(s) = r.rooms.last().and_then(|x| x.slices.get(i)) {
                crate::uia::announce(a, &s.label);
            }
        });
    }
    /// It is no longer wanted, and leaves.
    pub fn end_ring(&mut self) {
        let Some(mut r) = self.ring.take() else { return };
        if r.mode == Mode::Gone {
            self.ring = Some(r);
            return;
        }
        keys::take(0);
        if r.windowed() {
            self.aim_at(None);
        }
        if let Some(h) = r.before.take().filter(|h| *h != 0 && wins::exists(*h)) {
            wins::front(h);
        }
        let seen = r.mode != Mode::Catch;
        r.mode = Mode::Gone;
        win::through(r.win);
        let calm = self.motion.follow().map(|_| Spring::new(34.0, 1.0));
        if !seen || calm.is_none() {
            return drop_it(r);
        }
        let (now, to) = (Instant::now(), r.all(0.86));
        for x in [Some(&mut r.plate), Some(&mut r.face), r.old.as_mut()].into_iter().flatten() {
            let _ = x.go(now, to, calm);
            let _ = x.fade(now, 0.0, calm);
        }
        let _ = r.spot.fade(now, 0.0, calm);
        if let Some(c) = &mut r.card {
            let _ = c.fade(now, 0.0, calm);
        }
        r.stage.commit();
        self.ring = Some(r);
        self.after(Tick::Ring, 220);
    }
    /// At once, without a trace.
    pub fn drop_ring(&mut self) {
        self.cancel(Tick::Ring);
        if let Some(r) = self.ring.take() {
            keys::take(0);
            if r.windowed() {
                self.aim_at(None);
            }
            drop_it(r);
        }
    }
    /// It is out of sight by now; or nothing was on the pointer.
    pub fn ring_tick(&mut self) {
        if self.ring.as_ref().is_some_and(|r| matches!(r.mode, Mode::Gone | Mode::Catch)) {
            self.drop_ring();
        }
    }

    /// Everything that happens to its window. `true`: nobody else needs to know.
    pub fn ring_event(&mut self, e: &Ev) -> bool {
        let Some(r) = &mut self.ring else { return false };
        let (mine, mode) = (r.win, r.mode);
        match *e {
            Ev::Move(h, x, y) if h == mine => {
                if mode == Mode::Click {
                    self.with_ring(|a, r| {
                        let to = r.over(x as f32, y as f32);
                        if r.still.is_none() {
                            r.choose(a, to);
                        }
                    });
                }
                true
            }
            Ev::Press(h, b, x, y) if h == mine => {
                self.ring_press(b, x as f32, y as f32);
                true
            }
            Ev::Release(h, ..) | Ev::Leave(h) | Ev::Wheel(h, ..) if h == mine => {
                if let Some(f) = &mut r.form {
                    f.pulled = false;
                }
                true
            }
            Ev::Key(k) if win::in_front() == mine => {
                if mode == Mode::Form {
                    self.form_key(k);
                } else {
                    self.ring_key(k, win::held(VK_SHIFT));
                }
                true
            }
            Ev::Char(c) if win::in_front() == mine => {
                if mode == Mode::Form && !c.is_control() {
                    if let Some(f) = r.form.as_mut().filter(|f| f.ask != Asking::Rename || !"\\/:*?\"<>|".contains(c)) {
                        f.text.insert(&c.to_string());
                        f.wrong = false;
                    }
                    self.with_ring(|a, r| {
                        let _ = r.write(a);
                    });
                }
                true
            }
            Ev::Active(h, on) if h == mine => {
                if !on && mode == Mode::Form {
                    // Somebody else is wanted, and keeps the keyboard.
                    r.before = None;
                    self.end_ring();
                }
                true
            }
            Ev::Drag(h, at) if h == mine => {
                match at {
                    Some((x, y)) => self.ring_drag(x as f32, y as f32),
                    None => self.end_ring(),
                }
                true
            }
            Ev::Drop(h, ref files, ref text, _) if h == mine => {
                if mode == Mode::Drag {
                    r.files.clone_from(files);
                    r.text.clone_from(text);
                    match r.lit.filter(|_| !files.is_empty() || text.is_some()) {
                        Some(i) => self.ring_go(i),
                        None => self.end_ring(),
                    }
                }
                true
            }
            // Another window came forward.
            Ev::Shell(4 | 0x8004, h) if h != mine && mode == Mode::Click && self.deaf() => {
                self.end_ring();
                false
            }
            Ev::Display => {
                self.drop_ring();
                false
            }
            _ => false,
        }
    }
    fn ring_drag(&mut self, x: f32, y: f32) {
        let Some(r) = &mut self.ring else { return };
        match r.mode {
            Mode::Catch => {
                let shelf = r.shelf;
                self.cancel(Tick::Ring);
                let files = crate::drop::held();
                let text = crate::drop::held_text().filter(|t| files.is_empty() && !t.trim().is_empty());
                if files.is_empty() && text.is_none() {
                    return self.drop_ring();
                }
                if shelf {
                    self.drop_ring();
                    if !files.is_empty() {
                        self.basket_comes();
                    }
                    return;
                }
                let room = self.room_for(&files, text.as_deref());
                self.with_ring(|a, r| {
                    (r.mode, r.files, r.text) = (Mode::Drag, files, text);
                    r.rooms = vec![room];
                    let _ = r.show(a, (x, y));
                });
            }
            // Far from it the drag goes on to whatever is below.
            Mode::Drag if r.far(x, y) => self.end_ring(),
            Mode::Drag => self.with_ring(|a, r| {
                let to = r.over(x, y);
                r.choose(a, to);
            }),
            _ => {}
        }
    }
    fn ring_press(&mut self, b: Button, x: f32, y: f32) {
        let Some(r) = &mut self.ring else { return };
        match r.mode {
            Mode::Click => {
                r.still = None;
                let to = r.over(x, y);
                let far = r.far(x, y);
                match to {
                    _ if far => self.end_ring(),
                    _ if b != Button::Left => self.ring_back(),
                    Some(i) => self.ring_go(i),
                    None => self.ring_back(),
                }
            }
            Mode::Form => {
                let (at, k) = (r.card_at(), r.scale);
                if !at.contains(x, y) {
                    return self.end_ring();
                }
                let sh = &self.gfx.shared;
                if let Some(f) = r.form.as_mut().filter(|f| !f.ask.secret()) {
                    let shift = crate::files::kit::shift(sh, &f.text, FORM.0 - 54.0, 15.0);
                    f.text.place(sh.char_at(&f.text.text, 15.0, 400, (x - at.x) / k - 27.0 + shift), win::held(VK_SHIFT));
                }
                self.with_ring(|a, r| {
                    let _ = r.write(a);
                });
            }
            _ => {}
        }
    }

    // Something has to be typed.

    /// Ask for it although no ring is open.
    fn ask_for(&mut self, ask: Asking, files: Vec<String>) {
        if self.run.hands_off || self.snap.is_some() || self.mission.is_some() || self.sketch_on() {
            return;
        }
        self.drop_ring();
        self.close(false);
        let Ok(mut r) = Ring::new(self, util::cursor(), Mode::Form) else { return };
        r.files = files;
        win::visible(r.win, true);
        win::raise(r.win);
        self.ring = Some(r);
        self.ring_form(ask);
    }
    fn ring_form(&mut self, ask: Asking) {
        let Some(r) = &mut self.ring else { return };
        let Some(path) = r.files.first().cloned() else { return self.end_ring() };
        let mut text = TextBox::new("");
        if ask == Asking::Rename {
            let old = name(&path).to_string();
            text = TextBox::new(&old);
            // The name without its ending, which most want to keep.
            let stem = if std::path::Path::new(&path).is_dir() { old.chars().count() } else { util::file_stem(&path).chars().count() };
            text.caret = stem;
            text.anchor = 0;
        }
        let said = ask.words().0;
        r.form = Some(Form { ask, text, pulled: false, wrong: false });
        r.mode = Mode::Form;
        keys::take(0);
        let was = wins::foreground();
        self.with_ring(|a, r| {
            r.before = Some(r.before.filter(|h| *h != 0).unwrap_or(was));
            let _ = r.open_form(a);
            win::focus(r.win);
            crate::uia::announce(a, said);
        });
    }
    fn form_key(&mut self, k: u16) {
        let host = self.link_host();
        let Some(r) = &mut self.ring else { return };
        let Some(f) = &mut r.form else { return };
        match VIRTUAL_KEY(k) {
            VK_ESCAPE => return self.end_ring(),
            VK_RETURN => {
                let (ask, typed) = (f.ask.clone(), f.text.text.clone());
                let next = match &ask {
                    Asking::For(a) => craft::typed(*a, &typed, &r.files),
                    Asking::Key(c) => Some(c.clone()).filter(|_| !typed.is_empty()),
                    Asking::Rename | Asking::Model => Some(Craft::Edit),
                };
                let Some(next) = next else {
                    f.wrong = true;
                    return self.with_ring(|a, r| _ = r.write(a));
                };
                let files = std::mem::take(&mut r.files);
                self.end_ring();
                return match ask {
                    Asking::Rename => {
                        let (path, to) = (files[0].clone(), typed.trim().trim_end_matches('.').to_string());
                        if !to.is_empty() && to != name(&path) {
                            self.work(g::EDIT, tr("Renaming"), Job::Rename(path, to));
                        }
                    }
                    Asking::Key(_) => self.craft(next, files, &typed),
                    Asking::Model => self.fetch_model(files),
                    Asking::For(_) => self.craft(next, files, ""),
                };
            }
            // What is hidden is not to be copied either.
            VK_C | VK_X if f.ask.secret() && win::held(VK_CONTROL) => return,
            _ => _ = edit_key(&mut f.text, k, host),
        }
        self.with_ring(|a, r| {
            let _ = r.write(a);
        });
    }

    // Doing it.

    pub fn do_with(&mut self, d: Do, files: Vec<String>) {
        let Some(first) = files.first().cloned() else { return };
        let dir = std::path::Path::new(&first).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let new = |stem: &str, ext: &str| {
            let n = rancor_core::listing::free_name(stem, ext, |n| dir.join(n).exists());
            dir.join(n).to_string_lossy().into_owned()
        };
        match d {
            Do::Craft(c) => self.craft(c, files, ""),
            Do::Zip => {
                let stem = if files.len() == 1 { util::file_stem(&first) } else { dir.file_name().map_or(tr("Files").into(), |n| n.to_string_lossy().into_owned()) };
                self.work('\u{F012}', tr("Zipping"), Job::Pack(files, new(&stem, "zip")))
            }
            Do::Unzip => {
                for f in files {
                    let to = new(util::file_stem(&f).trim_end_matches(".tar"), "");
                    self.work(g::OPEN, tr("Unpacking"), Job::Unpack(f, to));
                }
            }
            Do::Paths => {
                let t = files.iter().map(|f| if files.len() > 1 { format!("\"{f}\"") } else { f.clone() }).collect::<Vec<_>>().join("\r\n");
                if self.copy(&t) {
                    self.flash(Flash::Copied(tr("Path").into()), 1800);
                }
            }
            Do::Move(to) => self.work(g::FOLDER, tr("Moving"), Job::Move(files, to)),
            Do::Copy(to) => self.work(g::COPY, tr("Copying"), Job::Copy(files, to)),
            Do::Choose(moves) => {
                let link = self.link.clone();
                util::thread("choose", move || {
                    if let Some(to) = crate::pick::folder() {
                        link.send(Msg::ChosenPlace(moves, files, to));
                    }
                });
            }
            Do::Rename => self.ring_for(files),
            Do::Shelf => self.basket_add(files),
            Do::AddOn(n) => self.addon_act(crate::addons::Ad::Ring(n, files)),
            Do::Phone => self.craft(Craft::Phone, files, ""),
            Do::Look => util::thread("open", move || {
                if !crate::files::look_at(&first) {
                    util::open(&first);
                }
            }),
            Do::Draw => self.draw_on(first),
            Do::Words => {
                let link = self.link.clone();
                util::thread("read", move || {
                    let t = rancor_platform::image::load(&first, 0).and_then(|p| rancor_platform::snap::read(&p)).unwrap_or_default();
                    link.send(Msg::Read(t));
                });
            }
        }
    }
    /// Something new out of these files.
    pub fn craft(&mut self, c: Craft, files: Vec<String>, key: &str) {
        match &c {
            Craft::Ask(a) => self.ask_for(Asking::For(*a), files),
            Craft::Codes => {
                let link = self.link.clone();
                util::thread("codes", move || {
                    let found = files.first().and_then(|f| rancor_platform::image::load(f, 0).ok()).map(|p| rancor_platform::pictures::codes(&p)).unwrap_or_default();
                    link.send(Msg::Codes(found.into_iter().map(|c| c.text).collect()));
                });
            }
            Craft::Send(id) if self.st.friends.here.contains_key(id) => {
                let id = id.clone();
                self.friend_files(&id, files);
            }
            Craft::Send(_) => self.say(tr("It is not here right now"), tr("Is it switched on, and in the same network?")),
            // It is off until somebody wants it, and here is where.
            Craft::Phone if !self.st.cfg.share.on => self.act(Act::Open(What::Settings(crate::state::Page::Phone)), self.keyboard()),
            Craft::Phone => {
                self.hand_over(&files);
                let at = self.keyboard();
                self.act(Act::Open(What::Live), at);
                self.act(Act::Room(crate::state::Room::Phone), at);
            }
            Craft::Safe | Craft::Edit => {
                let how = if c == Craft::Safe { craft::SAFE } else { craft::EDIT };
                util::thread("open", move || _ = files.first().map(|f| crate::files::look_at(&format!("{how}{f}"))));
            }
            Craft::Make(rancor_platform::folder::Make::Cutout) if !rancor_platform::cutout::have() => self.ask_for(Asking::Model, files),
            _ => {
                if let Some((glyph, doing, job)) = craft::job(&c, &files, key) {
                    self.do_next(Work { glyph, doing, job, of: Some((c, files)) });
                } else {
                    self.say(tr("That did not work"), "");
                }
            }
        }
    }
    /// What Files or the desktop asks for.
    pub fn crafted(&mut self, t: &str) {
        if let Ok((c, files)) = serde_json::from_str::<(Craft, Vec<String>)>(t) {
            self.craft(c, files, "");
        }
    }
    fn fetch_model(&mut self, files: Vec<String>) {
        let (link, end) = (self.link.clone(), self.link.clone());
        self.working = Some(Working { glyph: g::DOWNLOAD, doing: tr("Fetching the model"), part: 0.0, stop: Default::default(), of: None });
        self.working(None);
        util::thread("model", move || {
            let ok = rancor_platform::cutout::fetch(&|v| link.send(Msg::Step(v)));
            end.send(Msg::Model(ok, files));
        });
    }
    /// The model is here, or not.
    pub fn modelled(&mut self, ok: bool, files: Vec<String>) {
        self.worked(Done { made: vec![], ..Default::default() });
        if ok {
            self.craft(Craft::Make(rancor_platform::folder::Make::Cutout), files, "");
        } else {
            self.say(tr("The model could not be fetched"), tr("Is there a connection?"));
        }
    }
    /// What the codes say: copied, and opened where that makes sense.
    pub fn coded(&mut self, v: Vec<String>) {
        let Some(t) = v.first().cloned() else { return self.say(tr("No code found in it"), "") };
        let all = v.join("\r\n");
        if self.copy(&all) {
            let web = t.starts_with("https://") || t.starts_with("http://");
            self.flash(if web && v.len() == 1 { Flash::Code(t) } else { Flash::Written(all) }, 9000);
        }
    }
    /// Let it be done, and tell how it goes in the island.
    pub fn work(&mut self, glyph: char, doing: &'static str, job: Job) {
        self.do_next(Work { glyph, doing, job, of: None });
    }
    /// One after the other: two films at once would only take longer.
    fn do_next(&mut self, w: Work) {
        if self.run.hands_off {
            return;
        }
        if self.working.is_some() {
            return self.waiting.push_back(w);
        }
        let (link, end) = (self.link.clone(), self.link.clone());
        // What takes no time at all is not worth a word before it is done.
        let stop = Arc::new(AtomicBool::new(false));
        self.working = Some(Working { glyph: w.glyph, doing: w.doing, part: 0.0, stop: stop.clone(), of: w.of });
        self.after(Tick::Working, 260);
        let last = std::sync::atomic::AtomicU32::new(0);
        let step = move |v: f32| {
            // A hundred steps are enough for whoever looks at it.
            let n = (v * 100.0) as u32;
            if last.swap(n, Relaxed) != n {
                link.send(Msg::Step(v));
            }
            !stop.load(Relaxed)
        };
        rancor_platform::folder::work_on(0, w.job, step, move |d| end.send(Msg::Worked(d)));
    }
    pub fn stop_work(&mut self) {
        self.waiting.clear();
        if let Some(w) = &self.working {
            w.stop.store(true, Relaxed);
        }
    }
    pub fn working(&mut self, step: Option<f32>) {
        let Some(w) = &mut self.working else { return };
        if let Some(v) = step {
            w.part = v;
            if !matches!(self.st.flash, Some((Flash::Work(..), _))) {
                return;
            }
        }
        let f = Flash::Work(w.glyph, w.doing, (w.part * 100.0) as u8);
        self.flash(f, 600_000);
    }
    /// Something begins that takes a while and is no work with files. `None` if something else is not done yet.
    pub fn began(&mut self, glyph: char, doing: &'static str) -> Option<Arc<AtomicBool>> {
        if self.working.is_some() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.working = Some(Working { glyph, doing, part: 0.0, stop: stop.clone(), of: None });
        self.after(Tick::Working, 260);
        Some(stop)
    }
    /// It is done, and whatever waits comes next. Says what it was for.
    pub fn over(&mut self) -> Option<(Craft, Vec<String>)> {
        let of = self.working.take().and_then(|w| w.of);
        self.cancel(Tick::Working);
        if matches!(self.st.flash, Some((Flash::Work(..), _))) {
            self.st.flash = None;
            self.dirty |= crate::views::topic::PILL;
        }
        if let Some(w) = self.waiting.pop_front() {
            self.do_next(w);
        }
        of
    }
    pub fn worked(&mut self, d: Done) {
        let of = self.over();
        if d.stopped {
            return self.flash(Flash::Copied(tr("Stopped").into()), 1600);
        }
        if let (Some(Why::Locked), Some((c, files))) = (d.why, &of) {
            let (c, files) = (c.clone(), files.clone());
            return self.ask_for(Asking::Key(c), files);
        }
        let why = match d.why {
            Some(Why::Unknown) => tr("Windows cannot read this kind of file"),
            Some(Why::Small) => tr("It cannot be made that small"),
            Some(Why::Damaged) => tr("The file is damaged"),
            Some(Why::Disk) => tr("Nothing can be written there"),
            _ => "",
        };
        if d.failed && d.made.is_empty() && d.undo.is_none() {
            return self.say(tr("That did not work"), why);
        }
        if d.failed {
            self.say(tr("Some of them did not work"), why);
        }
        let first = d.made.first().cloned().unwrap_or_default();
        if d.undo.is_none() && first.is_empty() {
            return;
        }
        self.undo = d.undo.map(Undo::Files);
        crate::uia::announce(self, &format!("{} {}", tr("Done"), called(&d.made)));
        self.flash(Flash::Made(first, d.made.len(), self.undo.is_some()), 8000);
    }
    /// Take the last thing back.
    pub fn take_back(&mut self) {
        self.st.flash = None;
        self.dirty |= crate::views::topic::PILL;
        match self.undo.take() {
            Some(Undo::Files(j)) => {
                let link = self.link.clone();
                rancor_platform::folder::work(0, j, move |d| {
                    link.send(Msg::Worked(Done { failed: d.failed, ..Default::default() }));
                });
                self.flash(Flash::Copied(tr("Undone").into()), 1600);
            }
            Some(Undo::Profile(was)) => self.want_profile(crate::profile::Wish { back: true, ..crate::profile::Wish::new(was) }),
            Some(Undo::Rules(v)) => v.iter().for_each(|(at, rule)| self.unrule(*at, rule)),
            None => {}
        }
    }
}
/// Something to do with files, and what it was asked for as.
pub struct Work {
    glyph: char,
    doing: &'static str,
    job: Job,
    of: Option<(Craft, Vec<String>)>,
}
/// What is being done, and how much of it is done.
pub struct Working {
    glyph: char,
    doing: &'static str,
    part: f32,
    stop: Arc<AtomicBool>,
    of: Option<(Craft, Vec<String>)>,
}
/// What can be taken back.
pub enum Undo {
    Files(Job),
    /// The one that was on before, if any.
    Profile(Option<String>),
    /// What rules have done: when, and which.
    Rules(Vec<(i64, String)>),
}
/// The profiles that come with it have names that are translated.
pub fn tr_name(n: &str) -> &str {
    match n {
        "Work" => tr("Work"),
        "Gaming" => tr("Gaming"),
        "Dev" => tr("Dev"),
        "Hybrid" => tr("Hybrid"),
        _ => n,
    }
}
impl Ring {
    fn open_form(&mut self, a: &App) -> Result<()> {
        let now = Instant::now();
        let calm = a.motion.follow().map(|_| Spring::new(30.0, 1.0));
        for x in [&mut self.plate, &mut self.face, &mut self.spot] {
            x.fade(now, 0.0, calm)?;
        }
        let at = self.card_at();
        self.card = Some(self.stage.actor((at.w, at.h))?);
        self.write(a)?;
        let small = rect(at.cx() - at.w * 0.41, at.cy() - at.h * 0.41, at.w * 0.82, at.h * 0.82);
        if let Some(c) = &mut self.card {
            c.go(now, if calm.is_some() { small } else { at }, None)?;
            c.go(now, at, a.motion.follow().map(|_| Spring::new(24.0, 0.8)))?;
            c.fade(now, 1.0, calm)?;
        }
        self.stage.commit();
        Ok(())
    }
}
