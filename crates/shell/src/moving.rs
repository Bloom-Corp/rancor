//! To another computer and from one: a folder with the settings, the list of apps and the files, and a stick that
//! installs Windows with Rancor.
use crate::app::App;
use crate::files::Which;
use crate::jobs::{Link, Msg};
use crate::ui::g;
use crate::views::topic;
use rancor_core::answer::{self, Had, Move, BOX, FOLDERS, LIST};
use rancor_core::i18n::{plural, tr};
use rancor_core::order::Order as _;
use rancor_core::{backup, store};
use rancor_platform::folder::{known, Known};
use rancor_platform::moving::{self as os, Stick, Sum};
use rancor_platform::store as shop;
use rancor_platform::util;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// What can be pressed on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Mv {
    /// This folder goes along, or stays.
    Folder(usize),
    Apps,
    /// Ask where to, and put everything there.
    Pack,
    /// Ask where it lies.
    Look,
    Settings,
    Install,
    Files,
    Stick(char, bool),
}
/// What came of it.
#[derive(Debug)]
pub enum Said {
    Packed(Result<(String, Sum, usize), String>),
    Found(Option<Box<Found>>),
    Put(Sum),
    Sticks(Vec<Stick>),
    Stick(Result<bool, String>),
}
/// A box from another computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub at: PathBuf,
    pub what: Move,
    pub settings: bool,
}
pub struct Moving {
    pub folders: [bool; FOLDERS.len()],
    pub apps: bool,
    pub found: Option<Found>,
    pub sticks: Vec<Stick>,
}
impl Default for Moving {
    fn default() -> Self {
        Moving { folders: [true, true, false, false, true, false], apps: true, found: None, sticks: vec![] }
    }
}
const SETTINGS: &str = "settings.rancor";

/// Where a folder is on this computer.
fn mine(name: &str) -> Option<PathBuf> {
    let k = match name {
        "Desktop" => Known::Desktop,
        "Documents" => Known::Documents,
        "Downloads" => Known::Downloads,
        "Music" => Known::Music,
        "Pictures" => Known::Pictures,
        "Videos" => Known::Videos,
        _ => return None,
    };
    known(k).map(PathBuf::from)
}
/// The programs here that the installer of Windows can get again. `None` if it does not answer.
fn apps() -> Option<Vec<Had>> {
    let (tell, told) = channel();
    let tell = std::sync::Mutex::new(tell);
    let ask = shop::open(move |s| _ = tell.lock().unwrap().send(s));
    ask.send(shop::Cmd::Mine).ok()?;
    let until = Instant::now() + Duration::from_secs(90);
    while let Ok(s) = told.recv_timeout(until.saturating_duration_since(Instant::now())) {
        match s {
            shop::Say::Mine(v) => {
                let mut v: Vec<Had> = v.into_iter().filter(|a| a.listed && answer::is_id(&a.id)).map(|a| Had { id: a.id, name: a.name }).collect();
                v.order_key(|a| a.name.to_lowercase());
                v.dedup_by(|a, b| a.id == b.id);
                return Some(v);
            }
            shop::Say::Broken(_) => return None,
            _ => {}
        }
    }
    None
}
/// What lies in this folder, or in the box inside it.
pub fn look(at: &Path) -> Option<Found> {
    [at.to_path_buf(), at.join(BOX)].into_iter().find_map(|p| {
        let what = Move::read(&store::read(&p.join(LIST))?)?;
        Some(Found { settings: p.join(SETTINGS).is_file(), at: p, what })
    })
}
/// A name for the box that is not taken by the one of another computer.
fn boxed(at: &Path, from: &str) -> PathBuf {
    let first = at.join(BOX);
    match look(&first) {
        Some(f) if f.what.from != from => (2..100).map(|n| at.join(format!("{BOX} {n}"))).find(|p| look(p).is_none_or(|f| f.what.from == from)).unwrap_or(first),
        _ => first,
    }
}
struct Bag {
    settings: String,
    folders: Vec<&'static str>,
    apps: bool,
}
fn pack(at: &Path, b: Bag, step: &dyn Fn(f32) -> bool) -> Result<(String, Sum, usize), String> {
    let from = std::env::var("COMPUTERNAME").unwrap_or_default();
    let to = boxed(at, &from);
    let wrong = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&to).map_err(wrong)?;
    store::write_atomic(&to.join(SETTINGS), b.settings.as_bytes()).map_err(wrong)?;
    let apps = if b.apps { apps().unwrap_or_default() } else { vec![] };
    let pairs: Vec<_> = b.folders.iter().filter_map(|n| Some((mine(n)?, to.join(n)))).filter(|p| p.0.is_dir() && !to.starts_with(&p.0)).collect();
    let s = if pairs.is_empty() { Sum::default() } else { os::copy(&pairs, step) };
    let m = Move { rancor: 1, made: util::now(), from, folders: b.folders.iter().filter(|f| to.join(f).is_dir()).map(|f| f.to_string()).collect(), apps };
    // The list comes last: without it nobody takes a half full box for a whole one.
    store::save(&to.join(LIST), &m).map_err(wrong)?;
    Ok((to.to_string_lossy().into_owned(), s, m.apps.len()))
}

impl App {
    /// A new computer: is there a box from the old one? Asked once, before the first tour is over.
    pub fn look_for_box(&self) {
        let link = self.link.clone();
        util::thread("box", move || {
            if let Some(f) = os::find_box().and_then(|p| look(&p)) {
                link.send(Msg::Moving(Said::Found(Some(Box::new(f)))));
            }
        });
    }
    /// The page is opened: is there a stick, and does a box lie on it?
    pub fn look_for_sticks(&self) {
        let (link, none) = (self.link.clone(), self.st.moving.found.is_none());
        util::thread("sticks", move || {
            link.send(Msg::Moving(Said::Sticks(os::sticks())));
            if let Some(f) = none.then(os::find_box).flatten().and_then(|p| look(&p)) {
                link.send(Msg::Moving(Said::Found(Some(Box::new(f)))));
            }
        });
    }
    /// Something with files that takes a while, seen in the island. Only one at a time.
    fn long(&mut self, glyph: char, doing: &'static str, f: impl FnOnce(&Link, &dyn Fn(f32) -> bool) + Send + 'static) {
        let Some(stop) = self.began(glyph, doing) else {
            return self.say(tr("One thing after the other"), tr("Something is still being copied or made"));
        };
        let link = self.link.clone();
        util::thread("moving", move || {
            util::gently();
            let last = AtomicU32::new(0);
            let l = link.clone();
            f(&link, &move |v| {
                let n = (v * 100.0) as u32;
                if last.swap(n, Relaxed) != n {
                    l.send(Msg::Step(v));
                }
                !stop.load(Relaxed)
            });
        });
    }
    pub fn moving(&mut self, m: Mv) {
        if self.run.hands_off && !matches!(m, Mv::Folder(_) | Mv::Apps) {
            return;
        }
        let link = self.link.clone();
        match m {
            Mv::Folder(n) => self.st.moving.folders[n] ^= true,
            Mv::Apps => self.st.moving.apps ^= true,
            Mv::Pack => {
                let settings = self.packed();
                let v = &self.st.moving;
                let bag = Bag { settings, folders: FOLDERS.into_iter().zip(v.folders).filter(|f| f.1).map(|f| f.0).collect(), apps: v.apps };
                util::thread("box", move || {
                    if let Some(p) = crate::pick::folder() {
                        link.send(Msg::MoveTo(p, Box::new(move |link, step, p| link.send(Msg::Moving(Said::Packed(pack(Path::new(p), bag, step)))))));
                    }
                });
            }
            Mv::Look => util::thread("box", move || {
                if let Some(p) = crate::pick::folder() {
                    link.send(Msg::Moving(Said::Found(look(Path::new(&p)).map(Box::new))));
                }
            }),
            Mv::Settings => {
                if let Some(f) = &self.st.moving.found {
                    self.restored(store::read(&f.at.join(SETTINGS)).and_then(|t| backup::unpack(&t)).map(|b| b.1));
                }
            }
            Mv::Install => {
                if let Some(f) = &self.st.moving.found {
                    let p = f.at.join(LIST);
                    util::thread("app", move || _ = crate::files::app(Which::Store, &format!("move:{}", p.display())));
                    self.close(false);
                }
            }
            Mv::Files => {
                let Some(f) = self.st.moving.found.clone() else { return };
                let pairs: Vec<_> = f.what.folders.iter().filter_map(|n| Some((f.at.join(n), mine(n)?))).collect();
                self.long(g::FOLDER, tr("Copying"), move |link, step| link.send(Msg::Moving(Said::Put(os::copy(&pairs, step)))));
            }
            Mv::Stick(c, true) => {
                let text = answer::xml(&os::here(true));
                self.long(g::STICK, tr("Preparing the stick"), move |link, _| link.send(Msg::Moving(Said::Stick(os::put_on(c, &text).map(|_| true)))));
            }
            Mv::Stick(c, false) => util::thread("stick", move || {
                os::take_off(c);
                link.send(Msg::Moving(Said::Stick(Ok(false))));
            }),
        }
        self.dirty |= topic::VIEW;
    }
    /// It is known where to, so it can begin.
    pub fn move_to(&mut self, p: String, f: Packer) {
        self.long(g::FOLDER, tr("Packing"), move |link, step| f(link, step, &p));
    }
    pub fn moved_on(&mut self, s: Said) {
        self.dirty |= topic::VIEW;
        if matches!(s, Said::Packed(_) | Said::Put(_) | Said::Stick(_)) {
            self.over();
        }
        match s {
            Said::Sticks(v) => self.st.moving.sticks = v,
            Said::Found(None) => self.say(tr("Nothing from Rancor in there"), tr("Choose the folder that was packed on the other computer")),
            Said::Found(Some(f)) => self.st.moving.found = Some(*f),
            Said::Packed(Err(e)) => self.say(tr("That did not work"), &e),
            Said::Packed(Ok((at, s, apps))) => {
                if s.stopped || s.short > 0 {
                    return self.say(&ended(&s), &told(&s));
                }
                let mut t = told(&s);
                if apps > 0 {
                    t = format!("{}, {t}", plural(apps as u64, "app in the list", "apps in the list", ["aplikacja na liście", "aplikacje na liście", "aplikacji na liście"]));
                }
                self.say(tr("Everything is packed"), &format!("{t}. {at}"));
            }
            Said::Put(s) => self.say(&ended(&s), &told(&s)),
            Said::Stick(r) => {
                match r {
                    Ok(true) => self.say(tr("The stick is ready"), tr("Start the new computer from it. Windows asks which disk to use, and Rancor is there after the first sign-in")),
                    Ok(false) => self.say(tr("The stick is as it was"), ""),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.look_for_sticks();
            }
        }
    }
}
/// The last part of packing, once it is known where to.
pub type Packer = Box<dyn FnOnce(&Link, &dyn Fn(f32) -> bool, &str) + Send>;

fn ended(s: &Sum) -> String {
    match s {
        _ if s.short > 0 => tr("There is not enough room"),
        _ if s.stopped => tr("Stopped"),
        _ => tr("The files are in place"),
    }
    .into()
}
/// How many files, and what stayed behind.
fn told(s: &Sum) -> String {
    if s.short > 0 {
        return tr("{} more is needed").replace("{}", &crate::ui::bytes(s.short));
    }
    let n = |n: u64| plural(n, "file", "files", ["plik", "pliki", "plików"]);
    let mut v = vec![format!("{} · {}", n(s.files), crate::ui::bytes(s.bytes))];
    if s.same > 0 {
        v.push(format!("{} {}", n(s.same), tr("there already")));
    }
    if s.left > 0 {
        v.push(format!("{} {}", n(s.left), tr("left behind: only in the cloud, or in use")));
    }
    v.join(", ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_box_and_back() {
        let d = std::env::temp_dir().join(format!("rancor-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(look(&d).is_none());
        let (at, s, n) = pack(&d, Bag { settings: "{}".into(), folders: vec![], apps: false }, &|_| true).unwrap();
        assert_eq!((s, n), (Sum::default(), 0));
        // Found by the folder it is in as well.
        assert_eq!(look(&d), look(Path::new(&at)));
        let f = look(&d).unwrap();
        assert!(f.settings && f.what.folders.is_empty());
        // The same computer takes its box again, another one gets its own.
        assert_eq!(boxed(&d, &f.what.from), d.join(BOX));
        assert_eq!(boxed(&d, "somebody else"), d.join(format!("{BOX} 2")));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn what_is_told() {
        let s = Sum { files: 1, bytes: 1024 * 1024 * 3, same: 2, left: 0, ..Default::default() };
        assert_eq!(told(&s), "1 file · 3.0 MB, 2 files there already");
    }
}
