//! From signing in to the desktop: whether to start at all, the picture that covers the screens until everything is
//! there, and what was open before Windows ended.
use crate::app::{file, App, Tick};
use crate::files::Which;
use crate::views::topic;
use crate::win;
use rancor_compose::glass::{fade, scale};
use rancor_compose::{Bitmap, Gfx, Layer};
use rancor_core::again::{self, Go, Open, Session, Start};
use rancor_core::i18n::{plural, tr};
use rancor_core::{rect, store, APP};
use rancor_motion::Spring;
use rancor_platform::again as seen;
use rancor_platform::util::{self, hwnd, Monitor};
use rancor_platform::{image, taskbar};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

// Whether to start.

fn tries() -> std::path::PathBuf {
    file("starts.txt")
}
fn tried() -> u32 {
    std::fs::read_to_string(tries()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}
/// Called right after the sign-in. A start counts as failed until `through` says otherwise.
pub fn may() -> bool {
    let quiet = std::env::var_os("RANCOR_TEST").is_some();
    let go = again::go(util::holds(VK_SHIFT), tried());
    let text = match go {
        Go::On => {
            let _ = std::fs::create_dir_all(util::data_dir());
            let _ = std::fs::write(tries(), (tried() + 1).to_string());
            return true;
        }
        Go::Held => tr("Rancor stayed out because Shift was held down. Start it now?"),
        Go::Failed => tr("Rancor ended twice right after starting, so it stays out this time. Start it anyway?"),
    };
    through();
    if quiet {
        println!("{go:?}");
        return false;
    }
    // Plain Windows, whatever was hidden for us.
    rancor_platform::restore();
    let to = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), to) == IDYES }
}
/// The first seconds went well.
pub fn through() {
    let _ = std::fs::remove_file(tries());
}

// The picture.

/// How long it stays at least, at most, and how long it takes to go.
const LEAST: Duration = Duration::from_millis(700);
const MOST: Duration = Duration::from_secs(5);
const MELTS: Duration = Duration::from_millis(620);
/// Whoever has not come this far by then hangs, and must not hide the screen any longer.
const LOST: Duration = Duration::from_secs(14);

struct Pane {
    win: isize,
    all: ContainerVisual,
    back: SpriteVisual,
    mark: ContainerVisual,
    _target: DesktopWindowTarget,
    _layers: Vec<Rc<Layer>>,
}
impl Drop for Pane {
    fn drop(&mut self) {
        win::destroy(self.win);
    }
}
pub struct Dawn {
    panes: Vec<Pane>,
    since: Instant,
    going: bool,
    done: Arc<AtomicBool>,
}
impl Drop for Dawn {
    fn drop(&mut self) {
        self.done.store(true, SeqCst);
    }
}

/// How many ribs the glass of the start picture has.
const RIBS: f32 = 20.0;
/// The picture of the desktop behind ribbed glass. Asking Windows for it takes too long now, but it keeps a copy.
fn behind() -> Option<image::Pixels> {
    let own = std::path::Path::new(&std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let mut p = image::load(&own.to_string_lossy(), 480).ok()?;
    p = p.shrink((p.w / 2).max(1), (p.h / 2).max(1));
    p.blur(6);
    // A little darker, so that the mark can be seen on snow as well.
    p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| *q = [q[0], q[1], q[2], 255].map(|v| (v as u32 * 82 / 100) as u8));
    p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
    Some(p)
}
impl Dawn {
    pub fn new(gfx: &Rc<Gfx>) -> Option<Dawn> {
        let since = Instant::now();
        let back = behind();
        let panes: Vec<Pane> = util::monitors().iter().filter_map(|m| pane(gfx, m, back.as_ref()).ok()).collect();
        if panes.is_empty() {
            return None;
        }
        for p in &panes {
            win::visible(p.win, true);
        }
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        util::thread("dawn", move || {
            while since.elapsed() < LOST {
                std::thread::sleep(Duration::from_millis(500));
                if d.load(SeqCst) {
                    return;
                }
            }
            // The guard brings back the taskbar, and the next start counts this one as failed.
            std::process::exit(crate::guard::PANIC as i32);
        });
        Some(Dawn { panes, since, going: false, done })
    }
    /// Above the bar and the dock, which came after it.
    pub fn raise(&self) {
        for p in &self.panes {
            let _ = unsafe { SetWindowPos(hwnd(p.win), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }
    /// It becomes the desktop.
    fn melt(&mut self) {
        self.going = true;
        for p in &self.panes {
            win::through(p.win);
            let _ = fade(&p.mark, None, 0.0, MELTS / 3, Duration::ZERO);
            let _ = scale(&p.mark, None, 1.35, Some(Spring::new(12.0, 1.0)), Duration::ZERO);
            let _ = scale(&p.back, None, 1.06, Some(Spring::new(7.0, 1.0)), Duration::ZERO);
            let _ = fade(&p.all, None, 0.0, MELTS - Duration::from_millis(100), Duration::from_millis(80));
        }
    }
}
fn pane(gfx: &Rc<Gfx>, m: &Monitor, back: Option<&image::Pixels>) -> Result<Pane> {
    let win = win::board(m.x, m.y, m.w, m.h)?;
    let make = || -> Result<Pane> {
        let c = gfx.compositor.clone();
        let screen = Vector2 { X: m.w as f32, Y: m.h as f32 };
        let mid = Vector3 { X: screen.X / 2.0, Y: screen.Y / 2.0, Z: 0.0 };
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd(win), true)? };
        let all = c.CreateContainerVisual()?;
        all.SetSize(screen)?;
        target.SetRoot(&all)?;
        let mut layers = vec![];
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetSize(screen)?;
        sprite.SetCenterPoint(mid)?;
        match back {
            Some(b) => {
                let l = gfx.layer()?;
                // The part of it that this screen shows.
                let k = (b.w as f32 / screen.X).min(b.h as f32 / screen.Y);
                let (w, h) = (screen.X * k, screen.Y * k);
                let b = b.cut(rect((b.w as f32 - w) / 2.0, (b.h as f32 - h) / 2.0, w, h)).ribbed(m.w.max(1) as u32, screen.X / RIBS);
                let (w, h) = (b.w as f32, b.h as f32);
                let b = Bitmap::new(b.w, b.h, b.bgra);
                l.paint(w, h, 1.0, |p| p.image(&b, rect(0.0, 0.0, w, h), 0.0, 1.0))?;
                l.stretch()?;
                sprite.SetBrush(l.brush())?;
                layers.push(Rc::new(l));
            }
            None => sprite.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 14, G: 13, B: 20 })?)?,
        }
        all.Children()?.InsertAtTop(&sprite)?;
        // The mark in the middle.
        let px = (m.h as f32 * 0.11).clamp(64.0, 220.0).round();
        let l = gfx.layer()?;
        l.paint(px, px, 1.0, |p| {
            let white = rancor_core::color::Color::WHITE;
            for (i, len) in [0.62f32, 0.96, 0.62].into_iter().enumerate() {
                let w = px * 0.17;
                let x = px / 2.0 + (i as f32 - 1.0) * px * 0.30;
                let (dx, dy) = (px * 0.15 * len, (px * len - w) / 2.0);
                p.line((x + dx, px / 2.0 - dy), (x - dx, px / 2.0 + dy), w, white.alpha(if i == 1 { 1.0 } else { 0.82 }));
            }
        })?;
        l.stretch()?;
        let mark = c.CreateContainerVisual()?;
        let size = Vector2 { X: px, Y: px };
        mark.SetSize(size)?;
        mark.SetOffset(Vector3 { X: mid.X - px / 2.0, Y: mid.Y - px / 2.0, Z: 0.0 })?;
        mark.SetCenterPoint(Vector3 { X: px / 2.0, Y: px / 2.0, Z: 0.0 })?;
        let v = c.CreateSpriteVisual()?;
        v.SetSize(size)?;
        v.SetBrush(l.brush())?;
        mark.Children()?.InsertAtTop(&v)?;
        all.Children()?.InsertAtTop(&mark)?;
        layers.push(Rc::new(l));
        fade(&mark, Some(0.0), 1.0, Duration::from_millis(280), Duration::ZERO)?;
        scale(&mark, Some(0.86), 1.0, Some(Spring::new(11.0, 0.8)), Duration::ZERO)?;
        Ok(Pane { win, all, back: sprite, mark, _target: target, _layers: layers })
    };
    make().inspect_err(|_| win::destroy(win))
}

// What was open.

fn kept() -> std::path::PathBuf {
    file("session.json")
}
#[derive(Default)]
pub struct Opened {
    /// What lies in the file, so that it is only written when something is different.
    last: Arc<Mutex<Vec<Open>>>,
    /// What is still to be opened again. Until then nothing is written over it.
    back: Vec<Open>,
    ended: bool,
}
/// Start one thing; ours without a detour.
pub fn start(s: &Start) {
    match s {
        Start::App(id) => match Which::ALL.into_iter().find(|w| w.app_id() == id) {
            Some(w) => _ = crate::files::app(w, ""),
            None => _ = seen::start(s),
        },
        Start::Folder(p, true) => _ = crate::files::open(p),
        _ => _ = seen::start(s),
    }
}

impl App {
    /// Everything is built.
    pub fn begin(&mut self) {
        if !self.run.trial {
            crate::install::renew_autostart();
        }
        if self.run.signed_in {
            self.after(Tick::Through, 20_000);
            if self.st.cfg.general.again {
                let s: Session = store::load(&kept());
                let (signed, booted) = seen::session();
                if !s.list.is_empty() && !s.is(signed, booted) {
                    self.open.back = s.list;
                    // Those that start with Windows come first, and are not started twice.
                    self.after(Tick::Back, 6000);
                }
            }
        }
        if let Some(d) = &self.dawn {
            d.raise();
            self.after(Tick::Dawn, 60);
        }
        self.after(Tick::Open, 15_000);
    }
    pub fn dawn_tick(&mut self) {
        let there = !self.st.apps.is_empty() && self.st.icons.borrow().values().any(|i| i.is_some());
        let Some(d) = &mut self.dawn else { return };
        if d.going {
            self.dawn = None;
            return;
        }
        let t = d.since.elapsed();
        if t > MOST || t > LEAST && there {
            d.melt();
            self.after(Tick::Dawn, MELTS.as_millis() as u64);
        } else {
            self.after(Tick::Dawn, 50);
        }
    }
    /// The switches for the time after the sign-in, whenever the settings change.
    pub fn early(&self) {
        if !self.run.trial && !self.run.hands_off {
            seen::at_once(self.st.cfg.general.dawn && self.st.autostart);
        }
    }

    /// Write down what is open. `now`: Windows ends, so wait until it is written.
    pub fn note_open(&mut self, now: bool) {
        let asked = self.run.trial && std::env::var_os("RANCOR_AGAIN").is_none();
        if !self.st.cfg.general.again || asked || self.open.ended || !self.open.back.is_empty() {
            return;
        }
        let st = &self.st;
        let all: Vec<seen::Seen> = st.wins.iter().filter_map(|w| Some(seen::Seen { win: w.hwnd, app: self.app_of(w)?.to_string(), exe: w.exe.clone(), pid: w.pid, away: w.minimized })).collect();
        let last = self.open.last.clone();
        let (tell, told) = channel();
        util::thread_alone("again", move || {
            let list = seen::note(&all);
            let mut last = last.lock().unwrap();
            if *last != list {
                let (signed, booted) = seen::session();
                let _ = store::save(&kept(), &Session { signed, booted, list: list.clone() });
                *last = list;
            }
            let _ = tell.send(());
        });
        if now {
            let _ = told.recv_timeout(Duration::from_millis(1500));
        }
    }
    pub fn open_again(&mut self) {
        let list = std::mem::take(&mut self.open.back);
        self.windows();
        let n = self.seat_all(list, Duration::from_secs(90));
        if n > 0 {
            self.say(tr("Where you left off"), &plural(n as u64, "app opens again", "apps open again", ["program otwiera się znowu", "programy otwierają się znowu", "programów otwiera się znowu"]));
        }
        self.after(Tick::Open, 30_000);
    }
    /// The session of Windows ends.
    pub fn ending(&mut self) {
        through();
        self.windows();
        self.note_open(true);
        // The others close now, and that is not what is to be opened again.
        self.open.ended = true;
        let early = !self.run.trial && self.st.autostart && self.st.cfg.general.replace_taskbar && self.st.cfg.general.dawn;
        taskbar::stay(early);
    }
    pub fn stays(&mut self) {
        self.open.ended = false;
        taskbar::stay(false);
    }
    /// All of Rancor from the first moment on, or as it was before.
    pub fn everywhere(&mut self, on: bool) {
        let mut by_itself = self.st.autostart;
        self.set(|c| by_itself = c.everywhere(on, by_itself));
        if by_itself != self.st.autostart {
            self.by_itself(by_itself);
        }
        self.early();
        self.dirty |= topic::VIEW;
    }
    /// Start with Windows, or not.
    pub fn by_itself(&mut self, on: bool) {
        if let Err(e) = crate::install::set_autostart(on) {
            self.say(tr("That did not work"), &e.message());
        }
        self.st.autostart = crate::install::autostart();
        self.early();
        self.dirty |= topic::VIEW;
    }
}
