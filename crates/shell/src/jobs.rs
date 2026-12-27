//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use crate::state::Part;
use rancor_core::agents::Agent;
use rancor_core::color::Color;
use rancor_core::date::{self, Date};
use rancor_core::feeds::{self, Town, Weather};
use rancor_core::i18n::tr;
use rancor_core::ics::Event;
use rancor_core::listing::Item;
use rancor_core::lyrics::Lyrics;
use rancor_core::order::Order as _;
use rancor_core::removal::Remove;
use rancor_core::stash::{is_shot, Picture, StashKind};
use rancor_core::usage::{self, Plan};
use rancor_platform as os;
use rancor_platform::image::Pixels;
use rancor_platform::util::{data_dir, hwnd, thread};
use rancor_platform::Post;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    /// What is in a menu of the program in front.
    Lines(isize, Vec<Option<rancor_core::menubar::Line>>),
    Key(os::keys::Key),
    /// Where the window goes that the user is pulling around.
    Aim(Option<os::arrange::Aim>),
    Sign(rancor_core::gesture::Sign),
    Track(Option<os::media::Track>),
    Share(rancor_platform::share::Event),
    Phone(os::phone::Event),
    Friend(os::link::Event),
    /// The line to them is open, or could not be.
    FriendsOn(Option<os::link::Link>),
    FriendFiles(String, Vec<String>),
    FriendIcon(String),
    /// The program that shows the screen of a phone, if it is here.
    FriendScreen(Option<String>),
    /// The cover of a song on the phone.
    Cover(String, Option<Pixels>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Screens(Vec<os::power::Screen>),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Windows(os::wins::Change),
    Desks(os::desks::Desks),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Programs(Vec<os::procs::Program>),
    /// A program was made to end, or why not.
    Ended(String, Option<&'static str>),
    Copied(Copied),
    /// A picture we took ourselves, and what was written in one.
    Snapped(Option<Copied>),
    /// A film has begun; it is complete, or what went wrong.
    Rolling,
    Filmed(String, Result<(), String>),
    /// The camera for a film.
    Face(Result<rancor_platform::camera::Camera, rancor_platform::camera::Why>),
    /// What became of the last moments, and of which turn.
    Kept(u32, rancor_platform::film::Kept),
    Read(String),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    /// What that program left behind.
    Left(String, Vec<os::left::Left>),
    Apps(Vec<os::apps::App>),
    /// What is pinned to the taskbar: the id and the program.
    Pins(Vec<(String, String)>),
    Name(String, String),
    /// Sticks and disks that can be pulled out; and one that has just come.
    Sticks(Vec<os::stats::Disk>, Option<char>),
    /// It can be pulled out, or who still needs it.
    Ejected(String, Result<(), String>),
    /// This could not be started.
    Lost(String),
    /// How many screens are connected.
    Beams(usize),
    /// An agent asks for something, or has gone; the answer goes where it waits.
    Hands(u64, Option<rancor_core::gate::Asked>, Option<Sender<rancor_core::gate::Told>>),
    /// The user has allowed this work with files; and it is done.
    Handle(u64, rancor_core::gate::Files, String, Sender<rancor_core::gate::Told>),
    HandsDone(u64, String, os::folder::Done, Sender<rancor_core::gate::Told>),
    /// Whether a program for agents knows about us, or what went wrong.
    Linked(crate::hands::Tool, Result<Option<bool>, String>),
    Den(crate::hands::Den),
    /// T3 Code in the room says something, or has gone.
    Second(u32, Option<String>),
    /// How the screen of an agent looks in the room.
    Sight(u32, Pixels),
    /// A folder for the room was chosen.
    Shared(String),
    /// Everything out of one file; nothing if it is none of ours.
    Restored(Option<std::collections::BTreeMap<String, String>>),
    BackedUp(Result<String, String>),
    Mouse(os::seek::Mouse),
    /// The text that was marked with it.
    Words(os::reader::Chosen),
    /// What can be clicked in a window.
    Spots(os::reader::Spots),
    /// A long picture is being taken.
    Rolled(os::roll::Seen),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    /// What is chosen in the window of Explorer that was in front.
    Chosen(Vec<String>),
    /// The words of the song with this name, if there are any.
    Lyrics(String, Option<Lyrics>),
    Rates(Option<rancor_core::convert::Rates>),
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    /// And when the calendars were written last.
    Events(Vec<Event>, Option<std::time::SystemTime>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    /// So much of the work with files is done, 0–1; and all of it.
    Step(f32),
    /// Another computer: where to, and what is to be done there; and what came of it.
    MoveTo(String, crate::moving::Packer),
    Moving(crate::moving::Said),
    /// What the codes in a picture say.
    Codes(Vec<String>),
    /// The model for cutting out is here, or not, and what it was wanted for.
    Model(bool, Vec<String>),
    Worked(os::folder::Done),
    /// These files go to this folder; `true`: they move there.
    ChosenPlace(bool, Vec<String>, String),
    /// How everything is before a profile changes it, and which one is wanted.
    Outside(Box<rancor_core::profile::Things>, crate::profile::Wish),
    /// Something on the screen moves and wants to be told of every frame.
    Beat,
    /// Apps that run without a window, and their processes.
    Background(HashMap<String, Vec<u32>>),
    /// What is in a folder of the dock; nothing if it is gone or a file.
    Shelf(String, Option<Vec<Item>>),
    /// Something has changed there.
    ShelfMoved(String),
    /// Something has changed in the folder for downloads; what is on its way there: the file, what it will be, its size.
    Camera(Result<os::camera::Camera, os::camera::Why>),
    LoadsMoved,
    Loads(Vec<(String, String, u64)>),
    /// Whether there is anything in the recycle bin.
    Bin(bool),
    /// What Windows' settings say now; `false`: a change was not taken.
    System(Box<os::system::System>, bool),
    Knob(Box<os::knobs::Found>, bool),
    /// That was all about it.
    Asked,
    /// How much of the disk something takes; `None`: that was all.
    Part(Option<(Part, u64)>),
    ChosenIcon(String, String),
    ChosenFilm(String),
    /// This opens with that profile.
    ChosenOpen(usize, String),
    /// A folder for a rule, and whether things go there.
    ChosenRule(Option<usize>, bool, String),
    RulesMoved,
    /// Something is new in the folder with the setup of all computers; that folder was chosen; what is in it.
    SameMoved,
    /// An add-on has said something; a file with one was chosen; files for one are read.
    AddOn(rancor_core::addon::Name, u32, crate::addons::Came),
    AddOnFile(String),
    AddOnRing(rancor_core::addon::Name, serde_json::Value),
    SameFolder(String),
    Same(String, Option<Vec<rancor_core::same::Sheet>>),
    /// What the rules have done, and when to look again.
    Ruled(Vec<rancor_core::rules::Deed>, Option<i64>),
    Unruled(bool),
    /// What they would do; and whether the model and a signature are here.
    Sights(Vec<crate::rules::Sight>, (bool, bool)),
    Dev(crate::state::Dev),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Whether somebody wants to be told of every frame.
static BEAT: AtomicBool = AtomicBool::new(false);
static BEATING: AtomicBool = AtomicBool::new(false);
/// Send `Msg::Beat` with every picture on the screen, or no longer.
pub fn beat(link: &Link, on: bool) {
    BEAT.store(on, SeqCst);
    if !on || BEATING.swap(true, SeqCst) {
        return;
    }
    let link = link.clone();
    thread("beat", move || {
        while BEAT.load(SeqCst) {
            if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
            link.send(Msg::Beat);
        }
        BEATING.store(false, SeqCst);
    });
}

/// Which of these apps run? Given are their ids and programs.
pub fn background(link: &Link, apps: Vec<(String, String)>) {
    let link = link.clone();
    thread("running", move || {
        let me = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
        let all: Vec<(u32, String)> = os::dock::running().into_iter().map(|(pid, p)| (pid, p.to_lowercase())).filter(|p| p.1 != me).collect();
        let mut out = HashMap::new();
        for (id, exe) in apps {
            let of = |p: &str| match id.split_once('!').and_then(|(family, _)| family.rsplit_once('_')) {
                // `Name_Publisher!App` lives in `…\WindowsApps\Name_1.2_x64__Publisher`.
                Some((name, by)) => p.split_once("\\windowsapps\\").is_some_and(|(_, p)| p.starts_with(&format!("{}_", name.to_lowercase())) && p.contains(&format!("__{}\\", by.to_lowercase()))),
                None => !exe.is_empty() && p == exe.to_lowercase(),
            };
            let pids: Vec<u32> = all.iter().filter(|(_, p)| of(p)).map(|p| p.0).collect();
            if !pids.is_empty() {
                out.insert(id, pids);
            }
        }
        link.send(Msg::Background(out));
    });
}

/// See what is in a folder of the dock.
pub fn shelf(link: &Link, dir: String, by: rancor_core::config::Rank) {
    let link = link.clone();
    thread("shelf", move || {
        let v = if std::path::Path::new(&dir).is_dir() { os::folder::list(&dir).ok() } else { None };
        let v = v.map(|mut v| {
            rancor_core::dock::rank(&mut v, by);
            // The rest is in Files.
            v.truncate(301);
            v
        });
        link.send(Msg::Shelf(dir, v));
    });
}

/// Look for files that a browser has not finished yet.
pub fn loads(link: &Link, dir: String) {
    let link = link.clone();
    thread("loads", move || {
        let all = os::folder::list(&dir).unwrap_or_default();
        let size = |p: &str| std::fs::metadata(p).map(|m| m.len()).ok();
        // A folder only says how large a file was when it was closed last, so ask the file.
        let v = all.iter().filter_map(|i| Some((i.path.clone(), format!("{dir}\\{}", rancor_core::listing::finished(&i.name)?), size(&i.path)?))).collect();
        link.send(Msg::Loads(v));
    });
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<String>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        let (old, stale) = channel::<String>();
        for _ in 0..4 {
            let (rx, link, old) = (rx.clone(), link.clone(), old.clone());
            thread("pictures", move || loop {
                let Ok(key) = rx.lock().unwrap().recv() else { return };
                if let Some((p, good)) = crate::icons::quick(&key) {
                    if !good {
                        let _ = old.send(key.clone());
                    }
                    link.send(Msg::Icon(key, Some(p)));
                    continue;
                }
                let p = crate::icons::load(&key);
                if let Some(p) = p.as_ref().filter(|_| crate::icons::wanted(&key)) {
                    crate::icons::put(&key, p);
                }
                link.send(Msg::Icon(key, p));
            });
        }
        // A program may have a new face by now. That can wait until everything else is done.
        let link = link.clone();
        thread("old pictures", move || {
            while let Ok(key) = stale.recv() {
                std::thread::sleep(Duration::from_secs(20));
                crate::icons::tidy();
                for key in std::iter::once(key).chain(stale.try_iter()) {
                    if let Some(p) = crate::icons::again(&key) {
                        link.send(Msg::Icon(key, Some(p)));
                    }
                    std::thread::sleep(Duration::from_millis(60));
                }
            }
        });
        Loader(tx)
    }
    pub fn load(&self, key: String) {
        let _ = self.0.send(key);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read(0).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => rancor_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

/// What was chosen on the screen.
pub enum Take {
    /// As it was seen, with round corners.
    Seen(Pixels, f32),
    /// A window with something in front of it. What was seen has to do if it does not paint itself.
    Window(isize, Pixels, f32),
}
/// Save it and copy it, or read what is written in it.
pub fn snap(link: &Link, t: Take, text: bool, in_pictures: bool) {
    let link = link.clone();
    thread("snap", move || {
        let (mut p, q) = match t {
            Take::Seen(p, q) => (p, q),
            Take::Window(h, seen, q) => {
                let (p, k) = os::snap::window(h).unwrap_or((seen, 1.0));
                (p, q * k)
            }
        };
        if text {
            // A code says more than whatever is written around it.
            let codes: Vec<String> = os::pictures::codes(&p).into_iter().map(|c| c.text).collect();
            return link.send(if codes.is_empty() { Msg::Read(os::snap::read(&p).unwrap_or_default()) } else { Msg::Codes(codes) });
        }
        if q > 0.0 && p.w > 8 && p.h > 8 {
            // The line around a window lets shine through what is behind it.
            p = p.cut(rancor_core::rect(1.0, 1.0, p.w as f32 - 2.0, p.h as f32 - 2.0));
            p.round(q - 1.0);
        }
        link.send(Msg::Snapped(keep_shot(&p, link.host, in_pictures)));
    });
}
fn keep_shot(p: &Pixels, host: isize, in_pictures: bool) -> Option<Copied> {
    use os::folder::{known, Known};
    let stamp = date::stamp(os::util::local_now());
    let dir = match known(Known::Screenshots).filter(|_| in_pictures) {
        Some(d) => std::path::PathBuf::from(d),
        // A folder of its own goes with the picture when the list forgets it.
        None => data_dir().join("stash").join(format!("shot {stamp}")),
    };
    std::fs::create_dir_all(&dir).ok()?;
    let name = rancor_core::listing::free_name(&format!("{} {stamp}", tr("Screenshot")), "png", |n| dir.join(n).exists());
    let path = dir.join(name);
    os::image::save_png(&path, p).ok()?;
    let png = std::fs::read(&path).ok()?;
    os::clipboard::write_picture(host, &png, p);
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: png.len() as u64, shot: true }),
        small: Some(p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

/// What to measure besides the processor and memory.
#[derive(Clone, Copy)]
pub struct Measure {
    /// `Some(true)`: what takes the most memory, `Some(false)`: processor.
    pub top: Option<bool>,
    pub disks: bool,
    /// Everything that runs.
    pub all: bool,
}
/// Measures the computer when asked.
pub fn stats(link: &Link) -> Sender<Measure> {
    let (tx, rx) = channel::<Measure>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        let mut w = None;
        while let Ok(mut what) = rx.recv() {
            while let Ok(w) = rx.try_recv() {
                what = w;
            }
            let now = s.sample(what.disks);
            link.send(Msg::Stats(now, what.top.map(|m| s.top(6, m))));
            // What it remembers is let go when nobody looks.
            if what.all {
                link.send(Msg::Programs(w.get_or_insert_with(os::procs::Watcher::default).look()));
            } else {
                w = None;
            }
        }
    });
    tx
}

pub fn apps(link: &Link) {
    let link = link.clone();
    thread("apps", move || {
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Steam puts shortcuts of its own into the Start menu.
            if !v.iter().any(|a| a.name == g.name) {
                v.push(g);
            }
        }
        v.order_key(|a| a.name.chars().flat_map(|c| rancor_core::search::fold(c).to_lowercase()).collect::<String>());
        link.send(Msg::Apps(v));
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App, look: bool) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        let gone = done.is_ok();
        link.send(Msg::Uninstalled(a.id, a.name.clone(), done));
        // Packages leave nothing, and games of Steam leave what somebody has played.
        if let (true, true, Remove::Entry(e)) = (gone, look, &a.remove) {
            use rancor_core::leftover::Program;
            // The uninstaller may still be busy with its last files.
            std::thread::sleep(Duration::from_secs(6));
            let stem = |p: &str| os::util::file_stem(p);
            let was = Program { name: a.name.clone(), maker: e.maker.clone(), stem: stem(&a.target) };
            // Its own shortcut may be there a little longer.
            let others: Vec<Program> = os::apps::programs().into_iter().filter(|p| p.name != a.name && p.name != e.name).collect();
            let v = os::left::find(&was, &others);
            if !v.is_empty() {
                link.send(Msg::Left(a.name, v));
            }
        }
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

/// Change something in Windows, if there is something, and look how it is set now.
pub fn system(link: &Link, change: Option<os::system::Do>) {
    let link = link.clone();
    thread("system", move || {
        let ok = change.is_none_or(|c| os::system::change(&c));
        link.send(Msg::System(Box::new(os::system::look()), ok));
    });
}

/// Look at another part of the settings of Windows, after changing something there.
pub fn knob(link: &Link, side: os::knobs::Side, change: Option<os::knobs::Do>) {
    use os::knobs::{updates, Do, Found, Side};
    let link = link.clone();
    thread("knob", move || {
        let ok = change.as_ref().is_none_or(os::knobs::change);
        if side == Side::Updates {
            link.send(Msg::Knob(Box::new(Found::When(updates::when())), ok));
            // Asking for all of it again takes long, and pausing changes nothing about it.
            if matches!(change, Some(Do::Updates(updates::Do::Pause(_) | updates::Do::Hours(..)))) {
                return link.send(Msg::Asked);
            }
        }
        link.send(Msg::Knob(Box::new(os::knobs::look(side)), ok));
        link.send(Msg::Asked);
    });
}

static WEIGHING: AtomicU64 = AtomicU64::new(0);
pub fn stop_weighing() {
    WEIGHING.fetch_add(1, SeqCst);
}
/// Adds up what fills the disk, one part after the other, until nobody looks any more.
pub fn weigh(link: &Link) {
    let turn = WEIGHING.fetch_add(1, SeqCst) + 1;
    let link = link.clone();
    thread("weigh", move || {
        let on = || WEIGHING.load(SeqCst) == turn;
        let dir = |var: &str, rest: &str| std::env::var_os(var).map(|v| PathBuf::from(v).join(rest));
        let home = |s: &str| dir("USERPROFILE", s);
        for (part, dirs) in [
            (Part::Documents, vec![home("Documents"), home("Desktop")]),
            (Part::Downloads, vec![home("Downloads")]),
            (Part::Pictures, vec![home("Pictures")]),
            (Part::Media, vec![home("Music"), home("Videos")]),
            (Part::Apps, vec![dir("ProgramFiles", ""), dir("ProgramFiles(x86)", "")]),
            (Part::Data, vec![home("AppData"), dir("ProgramData", "")]),
        ] {
            let mut sum = 0;
            for d in dirs.into_iter().flatten() {
                let Some(n) = os::system::weigh(&d, &on) else { return };
                sum += n;
            }
            link.send(Msg::Part(Some((part, sum))));
        }
        link.send(Msg::Part(None));
    });
}

/// Which sticks are there? `came`: the one Windows has just told us about.
pub fn sticks(link: &Link, came: Option<char>) {
    let link = link.clone();
    thread("sticks", move || {
        let v = os::drives::all().into_iter().filter(|d| d.1).map(|d| d.0).collect();
        link.send(Msg::Sticks(v, came));
    });
}
pub fn eject(link: &Link, letter: char, name: String) {
    let link = link.clone();
    thread("eject", move || {
        let r = os::drives::eject(letter);
        link.send(Msg::Ejected(name, r));
        let v = os::drives::all().into_iter().filter(|d| d.1).map(|d| d.0).collect();
        link.send(Msg::Sticks(v, None));
    });
}
/// Start what was typed, and keep it in the list of Windows if that worked.
pub fn run(link: &Link, line: String, admin: bool, files: bool) {
    let link = link.clone();
    // Folders open where folders open.
    let open = move |line: &str| if files && crate::files::open(&os::runs::full(line)) { Ok(()) } else { os::runs::run(line, admin) };
    thread("run", move || match open(&line) {
        Ok(()) => os::runs::remember(&line),
        Err(true) => {}
        Err(false) => link.send(Msg::Lost(line)),
    });
}
pub fn beams(link: &Link) {
    let link = link.clone();
    thread("screens", move || link.send(Msg::Beams(os::beam::screens())));
}
/// Ask where to, and write it there.
pub fn back_up(link: &Link, text: String) {
    let link = link.clone();
    thread("backup", move || {
        let name = format!("Rancor {}.{}", date::stamp(os::util::local_now()), rancor_core::backup::EXT);
        if let Some(p) = crate::pick::place(&name) {
            let r = rancor_core::store::write_atomic(std::path::Path::new(&p), text.as_bytes());
            link.send(Msg::BackedUp(r.map(|_| p).map_err(|e| e.to_string())));
        }
    });
}
pub fn bring_back(link: &Link) {
    let link = link.clone();
    thread("backup", move || {
        if let Some(p) = crate::pick::file(crate::pick::Kind::Backup) {
            link.send(Msg::Restored(rancor_core::store::read(std::path::Path::new(&p)).and_then(|t| rancor_core::backup::unpack(&t)).map(|b| b.1)));
        }
    });
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// `path`: only what begins like that, right there.
pub fn files(link: &Link, query: String, path: bool) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        let hits = if path { os::runs::complete(&query, 8) } else { os::files::search(&query, 8).unwrap_or_default() };
        // Something else was typed in the meantime.
        if QUERY.load(SeqCst) == turn {
            link.send(Msg::Files(query, hits));
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
/// What currencies are worth today, from the European Central Bank.
pub fn rates(link: &Link) {
    let link = link.clone();
    thread("rates", move || link.send(Msg::Rates(os::web::get("https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml").ok().and_then(|t| rancor_core::convert::Rates::read(&t)))));
}
/// The words of a song. `name` comes back with them.
pub fn lyrics(link: &Link, name: String, t: &os::media::Track) {
    let (song, singer) = rancor_core::lyrics::clean(&t.title, &t.artist);
    let (url, seconds) = (rancor_core::lyrics::address(&song, &singer), t.duration);
    let link = link.clone();
    thread("lyrics", move || {
        if let Ok(j) = os::web::get(&url) {
            link.send(Msg::Lyrics(name, rancor_core::lyrics::pick(&j, seconds)));
        }
    });
}
/// What the cover of a song looks like that only the name is known of.
pub fn cover(link: &Link, key: String, title: String, artist: String, seconds: f64) {
    use rancor_core::phone::store;
    let link = link.clone();
    thread("cover", move || {
        let p = os::web::get(&store::song_address(&title, &artist)).ok().and_then(|j| store::song(&j, &title, &artist, seconds));
        let p = p.and_then(|a| os::web::fetch(&a, 4 << 20, |_| {}).ok()).and_then(|b| os::image::decode(&b, 400).ok());
        link.send(Msg::Cover(key, p));
    });
}
pub fn towns(link: &Link, name: &str) {
    let lang = if rancor_core::i18n::polish() { "pl" } else { "en" };
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={lang}&name={}", rancor_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
/// The events of all calendars that are not hidden. `ask`: ask the servers for what is new first.
pub fn calendars(link: &Link, urls: Vec<String>, ask: bool) {
    let link = link.clone();
    thread("calendars", move || {
        use os::agenda;
        let today = Date::of(os::util::local_now());
        if ask {
            agenda::mirror(&urls);
            agenda::sync();
        }
        let stamp = agenda::stamp();
        let books = agenda::books();
        let things: Vec<_> = books.iter().map(|b| agenda::things(&b.id)).collect();
        let mut all: Vec<_> = agenda::events(&books, &things, today.add(-60), today.add(370)).into_iter().map(|e| e.2).collect();
        all.order_key(|e| e.start);
        link.send(Msg::Events(all, stamp));
    });
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.order();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| rancor_core::agents::agents(&r))));
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &rancor_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let f = claude_file();
        let mut all: Vec<Plan> = std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)).into_iter().collect();
        if cfg.codex {
            all.extend(codex());
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { t3: files.map(|_| t3.len()), own: vec![] };
        if cfg.t3 {
            all.extend(t3);
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        // Claude and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.order_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            _ => 2 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        link.send(Msg::Limits(all, found));
    });
}
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 290) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
}
fn codex() -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    let root = PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".codex\sessions");
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.order();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.order_key(|f| std::cmp::Reverse(f.0));
    files.iter().take(5).find_map(|(at, f)| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        usage::codex(&String::from_utf8_lossy(&b), *at)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
/// The width of one rib.
const RIB: f32 = 20.0;
/// A small picture of the whole screen as glass shows it.
pub fn soften(mut p: Pixels, m: &os::util::Monitor, ribs: bool) -> Pixels {
    // Ribs bend what is behind them, so something of it has to be left.
    p.blur(if ribs { 5 } else { 9 });
    if ribs {
        p.ribbed(m.w.max(1) as u32, RIB * m.scale)
    } else {
        p
    }
}
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<os::util::Monitor>, ribs: bool) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = rancor_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|m| {
                let p = os::wallpaper::pixels(&os::wallpaper::current(m.x + m.w / 2, m.y + m.h / 2), (m.w / 8).max(1) as u32, (m.h / 8).max(1) as u32);
                (m.id, soften(p, &m, ribs))
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a film for the desktop.
pub fn choose_film(link: &Link) {
    let link = link.clone();
    thread("film", move || {
        if let Some(p) = crate::pick::file(crate::pick::Kind::Film) {
            link.send(Msg::ChosenFilm(p));
        }
    });
}
/// Let the user choose what opens with a profile: a folder, or a file.
pub fn choose_open(link: &Link, n: usize, folder: bool) {
    let link = link.clone();
    thread("open", move || {
        let p = if folder { crate::pick::folder() } else { crate::pick::file(crate::pick::Kind::Any) };
        if let Some(p) = p {
            link.send(Msg::ChosenOpen(n, p));
        }
    });
}
pub fn choose_rule(link: &Link, n: Option<usize>, to: bool) {
    let link = link.clone();
    thread("open", move || {
        if let Some(p) = crate::pick::folder() {
            link.send(Msg::ChosenRule(n, to, p));
        }
    });
}
/// Which servers run, and what git says about those folders.
pub fn dev(link: &Link, folders: Vec<String>, old: Option<Vec<rancor_core::repo::Repo>>) {
    let link = link.clone();
    thread("dev", move || {
        let ports = os::ports::open();
        let repos = old.unwrap_or_else(|| os::git::find(&folders).iter().filter_map(|p| os::git::look(p)).collect());
        link.send(Msg::Dev(crate::state::Dev { ports, repos }));
    });
}
/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file(crate::pick::Kind::Picture) {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}
