//! Files and their preview: two programs of their own, in the same executable. They share with the
//! bar how everything looks and moves, and live in a process of their own, so that neither can take
//! the other down.
mod art;
mod board;
mod browser;
mod calendar;
mod camera;
mod canvas;
mod desk;
mod drag;
mod gallery;
pub mod ink;
pub mod kit;
mod leaf;
mod look;
mod reel;
pub mod room;
mod scroll;
mod sheet;
mod walk;
pub mod which;
mod win;

mod centre;
pub mod chat;
mod clock;
mod console;
mod player;
mod sums;
mod text;
mod voice;

use crate::uia::Ask as Asked;
#[cfg(feature = "pictures")]
pub use art::app as icon;
use board::Paper;
use browser::Browser;
use desk::Desk;
use look::{Look, Soon};
use rancor_compose::{Bitmap, Gfx};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::config::{Config, Lang, MotionSpeed, MotionStyle, Theme};
use rancor_core::listing::{Item, Kind};
use rancor_core::store;
use rancor_core::tags::Tags;
use rancor_motion::{Motion, Speed, Style};
use rancor_platform::{apps, util};
use room::{Room, Window};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
pub use which::Which;
pub(crate) use win::Ev;
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What Windows knows the app by.
pub const ID: &str = "Rancor.Files";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Files,
    Preview,
    /// The preview, with everything to draw on a picture.
    Draw,
    /// A board to draw on, or the one that was open last.
    Board,
    /// A program asks for a file. What it wants comes as JSON.
    Ask,
    /// The desktop. How it is to be comes as JSON, or nothing when it is to go.
    Desktop,
    /// One of our small programs: its name, and after a line break what it is to open.
    App,
}
/// Where a new process finds it.
const ASKED: &str = "RANCOR_ASK";

/// A window came up that may be asking for a file. If it does, ours comes in its place. Runs on a thread of its own.
pub fn instead(h: isize) {
    use rancor_platform::dialogs::{is, read, there, veil};
    use std::os::windows::process::CommandExt;
    util::thread("ask", move || {
        let since = Instant::now();
        while !is(h) {
            if since.elapsed() > Duration::from_millis(400) || !there(h) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if !veil(h, true) {
            return;
        }
        let back = || {
            veil(h, false);
        };
        let Some(a) = read(h) else { return back() };
        let json = serde_json::to_string(&a).unwrap_or_default();
        let begun = win::ask(What::Ask, &json) || std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--ask").env(ASKED, &json).creation_flags(0).spawn()).is_ok();
        if !begun {
            return back();
        }
        // As long as it cannot be seen there has to be somebody who shows ours.
        let since = Instant::now();
        while there(h) {
            std::thread::sleep(Duration::from_millis(200));
            if !win::running() && since.elapsed() > Duration::from_secs(3) {
                back();
                return crate::win::focus(h);
            }
        }
    });
}
/// The desktop as the settings want it. Runs on a thread of its own.
pub fn desktop(d: &rancor_core::config::Asked) {
    use std::os::windows::process::CommandExt;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static WANTED: AtomicU32 = AtomicU32::new(0);
    let json = if d.look.on { serde_json::to_string(d).unwrap_or_default() } else { String::new() };
    let turn = WANTED.fetch_add(1, SeqCst) + 1;
    util::thread("desktop", move || {
        // What the user does quickly one after the other arrives in this order, or not at all.
        std::thread::sleep(Duration::from_millis(60));
        let mut tries = 0;
        while WANTED.load(SeqCst) == turn && tries < 4 {
            let since = Instant::now();
            if json.is_empty() {
                win::ask(What::Desktop, "");
                return;
            }
            if win::ask(What::Desktop, &json) {
                // It belongs to a process that shows other things too. When that is gone, somebody has to notice.
                let Some(p) = win::process() else { return };
                crate::guard::ended(p, Duration::from_millis(u32::MAX as u64));
            } else if let Ok(mut c) = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--desktop").env(ASKED, &json).creation_flags(0).spawn()) {
                let _ = c.wait();
            }
            if WANTED.load(SeqCst) == turn {
                rancor_platform::desk::restore();
            }
            tries = if since.elapsed() > Duration::from_secs(300) { 0 } else { tries + 1 };
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}
/// It is to go, as we do.
pub fn no_desktop() {
    desktop(&Default::default());
}
/// Draw on a picture.
pub fn draw_on(path: &str) -> bool {
    begin(What::Draw, "--draw", path)
}

/// Show a board; without a path the last one.
pub fn board(path: &str) -> bool {
    begin(What::Board, "--board", path)
}
/// The board that belongs to something with this name. It need not be there yet.
pub fn board_of(name: &str) -> bool {
    board(&board::named(name))
}
/// Open one of our small programs. `with` may be empty.
pub fn app(which: Which, with: &str) -> bool {
    let s = if with.is_empty() { which.id().to_string() } else { format!("{}\n{with}", which.id()) };
    if win::ask(What::App, &s) {
        return true;
    }
    std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--app").arg(which.id()).arg(with).spawn()).is_ok()
}
fn room(e: &mut Env, which: Which, what: &str) -> Result<Box<dyn Window>> {
    Ok(match which {
        Which::Store => Box::new(Room::new::<centre::Centre>(e, what)?),
        Which::Clock => Box::new(Room::new::<clock::Clock>(e, what)?),
        Which::Terminal => Box::new(Room::new::<console::Console>(e, what)?),
        Which::Drop => Box::new(Room::other::<console::Console>(e, what, which)?),
        Which::Calendar => Box::new(Room::new::<calendar::Calendar>(e, what)?),
        Which::Photos => Box::new(Room::new::<gallery::Gallery>(e, what)?),
        Which::Player => Box::new(Room::new::<player::Player>(e, what)?),
        Which::Voice => Box::new(Room::new::<voice::Voice>(e, what)?),
        Which::Camera => Box::new(Room::new::<camera::Camera>(e, what)?),
        Which::Text => Box::new(Room::new::<text::Text>(e, what)?),
        Which::Chat => Box::new(Room::new::<chat::Chat>(e, what)?),
        _ => Box::new(Room::new::<sums::Sums>(e, what)?),
    })
}
/// A command line in this folder: ours, or that of Windows if the user wants it so.
pub fn terminal(dir: &str) {
    let ours = Config::load(&util::data_dir().join("config.toml")).general.terminal;
    if !ours || !app(Which::Terminal, &format!("in {dir}")) {
        util::terminal(dir);
    }
}
/// Does this one run in a process of its own? `what`: its name, and what it is to open.
pub fn apart(what: &str) -> bool {
    matches!(what.split('\n').next().and_then(Which::from), Some(Which::Terminal | Which::Drop | Which::Text))
}
/// Is it a file with a board in it?
pub fn is_board(path: &str) -> bool {
    rancor_core::listing::extension(path) == board::EXT
}

/// Open a file with whatever opens such files; a board is ours, whatever Windows thinks. Blocks for a while.
pub fn open_file(path: &str) {
    if !(is_board(path) && board(path)) {
        util::open(path);
    }
}

/// Show a file in the preview.
pub fn look_at(path: &str) -> bool {
    begin(What::Preview, "--preview", path)
}

/// Show a folder, the bin or a file in its folder. `what` may also be one of the names the shell
/// has for them. False when it is none of these.
pub fn open(what: &str) -> bool {
    use rancor_platform::folder::{known, Known};
    let to = match what {
        "shell:RecycleBinFolder" => Some("bin".into()),
        "shell:Downloads" => known(Known::Downloads),
        "shell:Personal" => known(Known::Documents),
        "shell:My Pictures" => known(Known::Pictures),
        "shell:My Video" => known(Known::Videos),
        _ => std::path::Path::new(what).is_dir().then(|| what.to_string()),
    };
    to.is_some_and(|t| open_with(&t))
}
/// The same for something in its folder.
pub fn open_with(path: &str) -> bool {
    begin(What::Files, "--files", path)
}
fn begin(what: What, how: &str, path: &str) -> bool {
    use std::os::windows::process::CommandExt;
    if win::ask(what, path) {
        return true;
    }
    // A backslash before the closing quote would become part of the path.
    let slash = if path.ends_with('\\') { "\\" } else { "" };
    std::env::current_exe().and_then(|e| std::process::Command::new(e).arg(how).raw_arg(format!("\"{path}{slash}\"")).spawn()).is_ok()
}
/// Whoever runs is to end, so that the program can be replaced.
pub fn leave() {
    win::leave();
}
/// Also those with work in them.
pub fn leave_all() {
    win::leave_all();
}

type Said = Box<dyn FnOnce(&mut App) + Send>;
/// How threads tell what they have found.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Said>,
    host: isize,
}
impl Link {
    pub fn send(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        if self.tx.send(Box::new(f)).is_ok() {
            win::wake(self.host);
        }
    }
    /// Something for a window, after what is being done now.
    fn event(&self, h: isize, e: Ev) {
        QUEUE.with_borrow_mut(|q| q.push_back((h, e)));
        win::wake(self.host);
    }
}

/// What windows ask of each other and of the program.
pub enum Wish {
    /// Look at one of these things of a window.
    Look(isize, Item),
    /// The preview is closed, or wants what is next to it.
    Unlook,
    Step(isize, rancor_core::listing::Step),
    Window(String),
    Close(isize),
    /// The desktop goes.
    Bare,
    /// The board is closed.
    Unboard,
    /// So is one of the small programs.
    Unroom(isize),
    /// One more window of a small program.
    Another(Which, String),
    /// Something that runs a message loop of its own, so it waits until nobody else is busy.
    Later(Box<dyn FnOnce()>),
}

pub enum Thumb {
    Asked,
    None,
    Here(Rc<Bitmap>),
}

type Wants = (Mutex<Vec<(String, String, u32, Kind)>>, Condvar);

/// What all windows share.
pub struct Env {
    pub gfx: Rc<Gfx>,
    pub pal: Palette,
    pub motion: Motion,
    /// Blur is wanted and possible.
    pub clear: bool,
    pub h24: bool,
    /// The desktop is ours, so a film can be its picture.
    pub desk: bool,
    /// Text in pictures can be chosen.
    pub words: bool,
    pub link: Link,
    pub wishes: Vec<Wish>,
    pub tags: Tags,
    /// Goes up with every change of them.
    pub tagged: u32,
    thumbs: HashMap<String, Thumb>,
    wants: Arc<Wants>,
}
impl Env {
    /// The picture of a file, if it has one of its own. What is not there yet is asked for.
    pub fn thumb(&mut self, i: &Item, px: u32) -> Option<Rc<Bitmap>> {
        if !(i.kind.pictured() || matches!(i.kind, Kind::App | Kind::Link)) || i.name.to_lowercase().ends_with(".svg") {
            return None;
        }
        let key = format!("{}|{}|{px}", i.path, i.modified);
        match self.thumbs.get(&key) {
            Some(Thumb::Here(b)) => return Some(b.clone()),
            Some(_) => return None,
            None => {}
        }
        self.thumbs.insert(key.clone(), Thumb::Asked);
        self.wants.0.lock().unwrap().push((key, i.path.clone(), px, i.kind));
        self.wants.1.notify_one();
        None
    }
    /// Another folder: what has not been looked at yet need not be looked for.
    pub fn forget(&mut self) {
        for (k, ..) in self.wants.0.lock().unwrap().drain(..) {
            self.thumbs.remove(&k);
        }
        if self.thumbs.len() > 500 {
            self.thumbs.clear();
        }
    }
    fn tags_file() -> std::path::PathBuf {
        util::data_dir().join("tags.json")
    }
    fn tags_changed(&mut self) {
        self.tagged += 1;
        let _ = store::save(&Self::tags_file(), &self.tags);
    }
    /// Mark these, or take the mark off.
    pub fn tag(&mut self, paths: &[String], tag: usize, on: bool) {
        for p in paths {
            self.tags.set(p, tag, on, || rancor_platform::folder::identity(p));
        }
        self.tags_changed();
    }
    /// Something was moved by us: from where to where.
    pub fn moved(&mut self, pairs: &[(String, String)]) {
        let mut any = false;
        for (a, b) in pairs {
            any |= self.tags.moved(a, b);
        }
        if any {
            self.tags_changed();
        }
    }
    /// Look for what has marks and was moved by somebody else. On a thread, as a disk may sleep.
    pub fn mend(&mut self) {
        let all = self.tags.all();
        if all.is_empty() {
            return;
        }
        let link = self.link.clone();
        util::thread("tags", move || {
            use rancor_platform::folder::{identity, whereabouts};
            let (mut moved, mut known, mut gone) = (vec![], vec![], vec![]);
            for (path, id) in all {
                match identity(&path) {
                    // Programs that save by writing a new file and renaming it give it a new number.
                    Some(now) => {
                        if id != Some(now) {
                            known.push((path, now));
                        }
                    }
                    None => match id.and_then(|i| whereabouts(i, &path)) {
                        // In the bin it keeps its place here, for the case that it comes back.
                        Some(to) if to.to_lowercase().contains(r"\$recycle.bin\") => {}
                        Some(to) => moved.push((path, to)),
                        // The disk is there and the file is not.
                        None if id.is_some_and(|i| path.get(..3).and_then(identity).is_some_and(|r| r.0 == i.0)) => gone.push(path),
                        None => {}
                    },
                }
            }
            if !(moved.is_empty() && known.is_empty() && gone.is_empty()) {
                link.send(move |a| {
                    let e = &mut a.env;
                    moved.iter().for_each(|(a, b)| _ = e.tags.moved(a, b));
                    known.into_iter().for_each(|(p, i)| _ = e.tags.known(&p, i));
                    gone.iter().for_each(|p| _ = e.tags.forget(p));
                    e.tags_changed();
                });
            }
        });
    }
    pub fn later(&mut self, f: impl FnOnce() + 'static) {
        self.wishes.push(Wish::Later(Box::new(f)));
    }
}
fn start_painters(link: &Link, wants: &Arc<Wants>) {
    for _ in 0..2 {
        let (link, wants) = (link.clone(), wants.clone());
        util::thread("thumbs", move || loop {
            let (key, path, px, kind) = {
                let mut w = wants.0.lock().unwrap();
                loop {
                    // The last one asked for is the one being looked at.
                    match w.pop() {
                        Some(x) => break x,
                        None => w = wants.1.wait(w).unwrap(),
                    }
                }
            };
            let p = if matches!(kind, Kind::App | Kind::Link) { apps::icon(&path, px as i32) } else { apps::thumbnail(&path, px as i32) };
            link.send(move |a| {
                let t = p.map_or(Thumb::None, |p| Thumb::Here(Bitmap::new(p.w, p.h, p.bgra)));
                if let Some(old) = a.env.thumbs.get_mut(&key) {
                    *old = t;
                    a.browsers.iter_mut().for_each(|b| b.pictured(&path));
                    if let Some(d) = &mut a.desk {
                        d.pictured(&path);
                    }
                    a.rooms.iter_mut().for_each(|r| r.pictured(&path));
                }
            });
        });
    }
}

pub struct App {
    pub env: Env,
    pub browsers: Vec<Browser>,
    pub look: Option<Look>,
    pub desk: Option<Desk>,
    pub paper: Option<Paper>,
    pub rooms: Vec<Box<dyn Window>>,
    said: Receiver<Said>,
    painted: Instant,
    /// The ring of the keys, how much of what happens next we do ourselves, and whether a letter is to be left out.
    walk: Option<walk::Walk>,
    own: usize,
    eat: bool,
}

/// What is in a window for those who cannot see it, and which part and which thing in it has the keyboard.
pub type Read = (Vec<crate::uia::Group>, Option<(usize, usize)>);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<(isize, Ev)>> = const { RefCell::new(VecDeque::new()) };
}

/// Something happened to a window. It is dealt with at once, unless something else is being dealt with.
pub fn event(h: isize, e: Ev) {
    QUEUE.with_borrow_mut(|q| q.push_back((h, e)));
    pump();
}
/// The same, but only after whoever says so has got an answer.
pub fn later(h: isize, e: Ev) {
    QUEUE.with_borrow_mut(|q| q.push_back((h, e)));
    win::wake(h);
}
pub fn woken() {
    pump();
}
pub fn gone(h: isize) {
    drag::refuse(h);
}
fn pump() {
    loop {
        let later = APP.with(|a| {
            let Ok(mut a) = a.try_borrow_mut() else { return vec![] };
            let Some(a) = a.as_mut() else { return vec![] };
            a.work()
        });
        if later.is_empty() {
            return;
        }
        // These read messages on their own, and end up here again while they do.
        later.into_iter().for_each(|f| f());
    }
}

impl App {
    fn work(&mut self) -> Vec<Box<dyn FnOnce()>> {
        let mut later = vec![];
        loop {
            while let Ok(f) = self.said.try_recv() {
                f(self);
            }
            let Some((h, e)) = QUEUE.with_borrow_mut(|q| q.pop_front()) else { break };
            if e == Ev::Settings {
                self.env.pal = Palette::new(true, rgb(0), 0.5);
                look_up(&mut self.env);
                self.browsers.iter_mut().for_each(|b| b.restyle(&self.env));
                if let Some(l) = &mut self.look {
                    l.restyle(&self.env);
                }
                if let Some(d) = &mut self.desk {
                    d.restyle(&self.env);
                }
                if let Some(p) = &mut self.paper {
                    p.restyle(&self.env);
                }
                self.rooms.iter_mut().for_each(|r| r.restyle(&self.env));
                continue;
            }
            if let Ev::Ask(what, path) = e {
                self.asked(what, &path);
                self.wishes(&mut later);
                continue;
            }
            if let Ev::Read(id, ask) = e {
                self.read(h, id, ask);
                self.wishes(&mut later);
                continue;
            }
            if self.walked(h, &e) {
                continue;
            }
            let r = if let Some(b) = self.browsers.iter_mut().find(|b| b.h() == h) {
                b.event(&mut self.env, e)
            } else if let Some(l) = self.look.as_mut().filter(|l| l.h() == h) {
                l.event(&mut self.env, e)
            } else if let Some(d) = self.desk.as_mut().filter(|d| d.h() == h) {
                d.event(&mut self.env, e)
            } else if let Some(p) = self.paper.as_mut().filter(|p| p.h() == h) {
                p.event(&mut self.env, e)
            } else if let Some(r) = self.rooms.iter_mut().find(|r| r.h() == h) {
                r.event(&mut self.env, e)
            } else {
                Ok(())
            };
            if let Err(e) = r {
                eprintln!("{e}");
            }
            self.wishes(&mut later);
        }
        self.wishes(&mut later);
        if self.env.gfx.recover() {
            self.browsers.iter_mut().for_each(|b| b.restyle(&self.env));
        }
        // A wheel turned fast says so more often than any screen can show.
        if self.painted.elapsed() < Duration::from_millis(10) && win::busy() {
            win::soon(self.env.link.host);
            return later;
        }
        self.painted = Instant::now();
        for b in &mut self.browsers {
            let _ = b.paint(&mut self.env);
        }
        if let Some(l) = &mut self.look {
            let _ = l.paint(&mut self.env);
        }
        if let Some(d) = &mut self.desk {
            let _ = d.paint(&mut self.env);
        }
        if let Some(p) = &mut self.paper {
            let _ = p.paint(&mut self.env);
        }
        for r in &mut self.rooms {
            if let Err(e) = r.paint(&mut self.env) {
                eprintln!("{e}");
            }
        }
        self.follow();
        if crate::uia::heard() {
            self.tell();
        }
        later
    }
    /// Whoever has a window read to them hears what is in it now.
    fn tell(&self) {
        let tell = |h: isize, read: &dyn Fn() -> Read| {
            if crate::uia::known(h) {
                let (groups, focus) = read();
                let focus = self.walk.as_ref().filter(|w| w.h == h).map(|w| w.at).or(focus);
                crate::uia::show(h, groups, focus);
            }
        };
        self.browsers.iter().for_each(|b| tell(b.h(), &|| b.read()));
        self.look.iter().for_each(|l| tell(l.h(), &|| l.read()));
        self.desk.iter().for_each(|d| tell(d.h(), &|| d.read()));
        self.paper.iter().for_each(|p| tell(p.h(), &|| p.read()));
        self.rooms.iter().for_each(|r| tell(r.h(), &|| r.read()));
    }
    /// A screen reader wants something of a window.
    fn read(&mut self, h: isize, id: usize, a: Asked) {
        let e = &mut self.env;
        if a == Asked::Look {
            // Everything is painted once more, and this time what is written is noted.
            self.browsers.iter_mut().filter(|b| b.h() == h).for_each(|b| b.restyle(e));
            self.look.iter_mut().filter(|l| l.h() == h).for_each(|l| l.restyle(e));
            self.desk.iter_mut().filter(|d| d.h() == h).for_each(|d| d.restyle(e));
            self.paper.iter_mut().filter(|p| p.h() == h).for_each(|p| p.restyle(e));
            self.rooms.iter_mut().filter(|r| r.h() == h).for_each(|r| r.restyle(e));
            return;
        }
        let Some((part, n, r, item)) = crate::uia::thing(h, id) else { return };
        if let Some(room) = self.rooms.iter_mut().find(|r| r.h() == h) {
            if room.asked(e, part, n, &a) {
                return;
            }
        }
        if let (Asked::Text(s), Some(b)) = (&a, self.browsers.iter_mut().find(|b| b.h() == h)) {
            return b.write(e, s);
        }
        // The rest is what a hand would do there.
        let value = if let Asked::Value(v) = a { Some(v) } else { None };
        let mut v = walk::click(r, win::Button::Left, value, a == Asked::Press && item);
        if a == Asked::Focus && !item {
            v.truncate(1);
        }
        self.hand(h, v);
    }
    fn wishes(&mut self, later: &mut Vec<Box<dyn FnOnce()>>) {
        while !self.env.wishes.is_empty() {
            for w in std::mem::take(&mut self.env.wishes) {
                match w {
                    Wish::Later(f) => later.push(f),
                    Wish::Look(owner, i) => {
                        if let Some(l) = &mut self.look {
                            if !l.busy() {
                                let _ = l.show(&mut self.env, i);
                            }
                        } else {
                            self.look = Look::new(&mut self.env, i, Some(owner)).ok();
                        }
                    }
                    Wish::Unlook => {
                        if let Some(l) = self.look.take() {
                            let (h, owner) = (l.h(), l.owner);
                            drop(l);
                            win::destroy(h);
                            match owner {
                                Some(o) if self.browsers.iter().any(|b| b.h() == o) || self.desk.as_ref().is_some_and(|d| d.h() == o) || self.rooms.iter().any(|r| r.h() == o) => crate::win::focus(o),
                                _ => {}
                            }
                        }
                    }
                    Wish::Step(owner, s) => {
                        if let Some(b) = self.browsers.iter_mut().find(|b| b.h() == owner) {
                            if let Some(i) = b.step(&self.env, s) {
                                self.env.wishes.push(Wish::Look(owner, i));
                            }
                        } else if let Some(d) = self.desk.as_mut().filter(|d| d.h() == owner) {
                            if let Some(i) = d.step(s) {
                                self.env.wishes.push(Wish::Look(owner, i));
                            }
                        } else if let Some(i) = self.rooms.iter_mut().find(|r| r.h() == owner).and_then(|r| r.step(s)) {
                            self.env.wishes.push(Wish::Look(owner, i));
                        }
                    }
                    Wish::Bare => {
                        self.env.desk = false;
                        if let Some(d) = self.desk.take() {
                            let h = d.h();
                            drop(d);
                            win::destroy(h);
                        }
                    }
                    Wish::Unboard => {
                        if let Some(p) = self.paper.take() {
                            let h = p.h();
                            drop(p);
                            win::destroy(h);
                        }
                    }
                    Wish::Unroom(h) => {
                        self.rooms.retain(|r| r.h() != h);
                        win::destroy(h);
                    }
                    Wish::Another(w, with) => match room(&mut self.env, w, &with) {
                        Ok(r) => self.rooms.push(r),
                        Err(e) => eprintln!("{e}"),
                    },
                    Wish::Window(p) => self.window(&p),
                    Wish::Close(h) => {
                        self.browsers.retain(|b| b.h() != h);
                        if let Some(l) = self.look.as_mut().filter(|l| l.owner == Some(h)) {
                            if l.busy() {
                                l.owner = None;
                            } else {
                                self.env.wishes.push(Wish::Unlook);
                            }
                        }
                        win::destroy(h);
                    }
                }
            }
        }
        if self.browsers.is_empty() && self.look.is_none() && self.desk.is_none() && self.paper.is_none() && self.rooms.is_empty() {
            unsafe { PostQuitMessage(0) };
        }
    }
    fn asked(&mut self, what: What, path: &str) {
        if what == What::Ask {
            return self.answer(path);
        }
        if what == What::Desktop {
            return self.set_desk(path);
        }
        if what == What::App {
            let (id, with) = path.split_once('\n').unwrap_or((path, ""));
            let Some(w) = Which::from(id) else { return };
            if let Some(r) = self.rooms.iter_mut().rev().find(|r| r.which() == w) {
                r.open(&mut self.env, with);
                if !with.starts_with("do:") && w != Which::Drop {
                    r.front();
                }
                return;
            }
            match room(&mut self.env, w, with) {
                Ok(r) => self.rooms.push(r),
                Err(e) => eprintln!("{e}"),
            }
            return;
        }
        if what == What::Board {
            match &mut self.paper {
                Some(p) => {
                    if !path.is_empty() {
                        p.open(&self.env, path);
                    }
                    p.front();
                }
                None => match Paper::new(&mut self.env, path) {
                    Ok(p) => self.paper = Some(p),
                    Err(e) => eprintln!("{e}"),
                },
            }
            return;
        }
        if what != What::Files {
            let (path, soon) = meant(what, path);
            let Some(i) = rancor_platform::folder::one(path) else { return };
            // Nobody loses what they are drawing because of another picture.
            if self.look.as_ref().is_some_and(|l| l.busy()) {
                return self.look.as_ref().unwrap().front();
            }
            match &mut self.look {
                Some(l) => {
                    l.owner = None;
                    l.begin_with(soon);
                    let _ = l.show(&mut self.env, i);
                    l.front();
                }
                None => {
                    self.look = Look::new(&mut self.env, i, None).ok();
                    if let Some(l) = &mut self.look {
                        l.begin_with(soon);
                    }
                }
            }
        } else if let Some(b) = self.browsers.iter().find(|b| b.shows(path)) {
            b.front();
        } else {
            self.window(path);
        }
    }
    /// `json`: what a program wants.
    fn answer(&mut self, json: &str) {
        let Ok(a) = serde_json::from_str::<rancor_core::ask::Ask>(json) else { return };
        let (h, at) = (a.window, browser::begin(&a));
        match Browser::new(&mut self.env, &at, Some(a)) {
            Ok(b) => self.browsers.push(b),
            Err(e) => {
                eprintln!("{e}");
                rancor_platform::dialogs::veil(h, false);
            }
        }
    }
    /// `json`: how the desktop is to be, or nothing.
    fn set_desk(&mut self, json: &str) {
        let Ok(look) = serde_json::from_str::<rancor_core::config::Asked>(json) else { return self.env.wishes.push(Wish::Bare) };
        look_up(&mut self.env);
        match &mut self.desk {
            Some(d) => d.wear(&mut self.env, look),
            None => match Desk::new(&mut self.env, look) {
                Ok(d) => {
                    self.desk = Some(d);
                    self.env.desk = true;
                }
                Err(e) => {
                    eprintln!("{e}");
                    rancor_platform::desk::restore();
                }
            },
        }
    }
    pub fn desk(&mut self) -> Option<(&mut Desk, &mut Env)> {
        self.desk.as_mut().map(|d| (d, &mut self.env))
    }
    fn window(&mut self, path: &str) {
        match Browser::new(&mut self.env, path, None) {
            Ok(b) => self.browsers.push(b),
            Err(e) => eprintln!("{e}"),
        }
    }
    pub fn browser(&mut self, h: isize) -> Option<(&mut Browser, &mut Env)> {
        self.browsers.iter_mut().find(|b| b.h() == h).map(|b| (b, &mut self.env))
    }
}

/// The path of a file, and what it is opened for.
fn meant(what: What, path: &str) -> (&str, Soon) {
    if let Some(p) = path.strip_prefix(crate::craft::SAFE) {
        (p, Soon::Safe)
    } else if let Some(p) = path.strip_prefix(crate::craft::EDIT) {
        (p, Soon::Edit)
    } else {
        (path, if what == What::Draw { Soon::Draw } else { Soon::Look })
    }
}

/// How everything looks: as the settings of the bar say.
fn look_up(e: &mut Env) {
    let sys = util::system_look();
    let cfg = Config::load(&util::data_dir().join("config.toml"));
    rancor_core::i18n::set_polish(match cfg.general.language {
        Lang::Auto => sys.polish,
        Lang::En => false,
        Lang::Pl => true,
    });
    let dark = match cfg.look.theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::Auto => sys.dark,
    };
    let blue = if dark { rgb(0x3b9cff) } else { rgb(0x0a6fe0) };
    e.pal = Palette::of(sys.stark, dark, Color::parse(&cfg.look.accent).unwrap_or(blue), cfg.look.tint);
    e.motion = Motion {
        style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
        speed: match cfg.look.speed {
            MotionSpeed::Relaxed => Speed::Relaxed,
            MotionSpeed::Normal => Speed::Normal,
            MotionSpeed::Snappy => Speed::Snappy,
        },
        reduced: !sys.animations,
    };
    e.words = cfg.general.words;
    e.clear = sys.transparency && cfg.look.glass.settled(rancor_platform::system::modest()) == rancor_core::config::Glass::Live;
    e.h24 = sys.h24;
    e.gfx.shared.set_family(&cfg.look.font);
}

/// `--files [folder or file]`, `--preview file` or `--draw file`.
pub fn start(what: What, path: &str) -> Result<()> {
    let full = |p: &str| if matches!(p, "" | "bin" | "recents") { p.to_string() } else { std::path::absolute(p).map_or(p.into(), |p| p.to_string_lossy().into_owned()) };
    // Of `"C:\\"` a program is given `C:"`.
    let (path, soon) = meant(what, path);
    let path = &if what == What::App { path.to_string() } else { full(&path.strip_suffix('"').map_or(path.to_string(), |p| format!("{p}\\"))) };
    let whole = match soon {
        Soon::Safe => format!("{}{path}", crate::craft::SAFE),
        Soon::Edit => format!("{}{path}", crate::craft::EDIT),
        _ => path.clone(),
    };
    if !matches!(what, What::Ask | What::Desktop) && win::ask(what, &whole) {
        return Ok(());
    }
    if what == What::App && apart(path) {
        win::set_apart();
    }
    unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&windows::core::HSTRING::from(ID))? };
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
    let _queue = unsafe { CreateDispatcherQueueController(options)? };
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    win::register()?;
    let (tx, said) = channel();
    let link = Link { tx, host: win::host()? };
    let wants: Arc<Wants> = Arc::new((Mutex::new(vec![]), Condvar::new()));
    start_painters(&link, &wants);
    let mut env = Env {
        gfx: Gfx::new()?,
        pal: Palette::new(true, rgb(0x3b9cff), 0.5),
        motion: Motion::default(),
        clear: true,
        words: true,
        h24: true,
        desk: false,
        link,
        wishes: vec![],
        tags: store::load(&Env::tags_file()),
        tagged: 0,
        thumbs: HashMap::new(),
        wants,
    };
    look_up(&mut env);
    env.mend();
    let mut app = App { env, browsers: vec![], look: None, desk: None, paper: None, rooms: vec![], said, painted: Instant::now(), walk: None, own: 0, eat: false };
    if what == What::Ask {
        app.answer(&std::env::var(ASKED).unwrap_or_default());
        if app.browsers.is_empty() {
            return Ok(());
        }
    } else if what == What::Desktop {
        app.set_desk(&std::env::var(ASKED).unwrap_or_default());
        if app.desk.is_none() {
            return Ok(());
        }
    } else if what == What::App {
        let (id, with) = path.split_once('\n').unwrap_or((path, ""));
        let w = Which::from(id).ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let r = room(&mut app.env, w, with)?;
        app.rooms.push(r);
    } else if what == What::Board {
        app.paper = Some(Paper::new(&mut app.env, path)?);
    } else if what != What::Files {
        let i = rancor_platform::folder::one(path).ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let mut l = Look::new(&mut app.env, i, None)?;
        l.begin_with(soon);
        app.look = Some(l);
    } else {
        app.browsers.push(Browser::new(&mut app.env, path, None)?);
    }
    APP.set(Some(app));
    pump();
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    // The windows go before the threads that draw for them.
    APP.set(None);
    Ok(())
}
