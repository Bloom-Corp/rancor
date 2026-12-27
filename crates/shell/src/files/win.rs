//! An ordinary window without the frame Windows draws: it can be moved, resized, snapped and
//! minimised like any other, but everything in it is ours.
use rancor_compose::Gfx;
use rancor_core::Rect;
pub use rancor_platform::touch::May;
use rancor_platform::touch::{self, Did};
use rancor_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}
/// What happened to a window. Points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Size,
    Move(i32, i32),
    Leave,
    /// With a second click close after the first.
    Press(Button, i32, i32, bool),
    Release(Button, i32, i32),
    Lost,
    Wheel(i32, i32, i32),
    /// The same to the sides: a wheel that tilts, or two fingers.
    Side(i32),
    /// Two fingers went apart or together, by how much.
    Pinch(f32, i32, i32),
    Key(u16),
    /// A key was let go; only those who asked for Alt hear of it.
    Up(u16),
    Char(char),
    Active(bool),
    Timer(usize),
    Settings,
    Close,
    /// Another copy was started and leaves it to this one: a preview or a folder, and of what.
    Ask(super::What, String),
    /// The screen or what others keep of it has changed; Explorer has started again.
    Screen,
    Shell,
    /// The desktop of Windows may have come over ours, or other windows cover it.
    Around,
    /// A disk came or went.
    Drives,
    /// Things from elsewhere, or our own, over the window: where, and whether they would be moved.
    Drag(Option<(i32, i32)>),
    Drop(Vec<String>, bool, i32, i32),
    /// Asked for by a screen reader, and of what.
    Read(usize, crate::uia::Ask),
}

/// What the window has to know at once when Windows asks what is under the pointer. In pixels.
#[derive(Default)]
pub struct Hold {
    /// Here the window can be taken and moved, but not where something can be clicked.
    pub bar: Vec<Rect>,
    pub spots: Vec<Rect>,
    /// The button that makes it big; Windows shows its layouts there.
    pub big: Rect,
    /// What fingers do in it. Nothing said: they roll.
    pub fingers: Option<May>,
    /// How far one step of the wheel goes here, where that is not usual.
    pub pace: Option<f32>,
}

thread_local! {
    static HOLDS: RefCell<HashMap<isize, Hold>> = RefCell::new(HashMap::new());
    static LEAST: RefCell<HashMap<isize, (f32, f32)>> = RefCell::new(HashMap::new());
    static WATCHED: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    static CURSOR: Cell<bool> = const { Cell::new(false) };
    static WIDE: Cell<bool> = const { Cell::new(false) };
    static CROSS: Cell<bool> = const { Cell::new(false) };
    static WITH_ALT: RefCell<Vec<isize>> = const { RefCell::new(vec![]) };
    static SHAPE: Cell<Cursor> = const { Cell::new(Cursor::Arrow) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static REST: [Cell<f32>; 2] = const { [Cell::new(0.0), Cell::new(0.0)] };
    static COUNT: Cell<u32> = const { Cell::new(0) };
}
pub fn hold(h: isize, v: Hold) {
    HOLDS.with_borrow_mut(|m| m.insert(h, v));
}
/// It wants to hear of every key together with Alt.
pub fn has_alt(h: isize) -> bool {
    WITH_ALT.with_borrow(|v| v.contains(&h))
}
pub fn with_alt(h: isize) {
    WITH_ALT.with_borrow_mut(|v| v.push(h));
}
/// It is not made smaller than this.
pub fn least(h: isize, size: (f32, f32)) {
    LEAST.with_borrow_mut(|m| m.insert(h, size));
}
/// What the pointer looks like over a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Cross,
    Text,
    Hand,
    Move,
    Wide,
    High,
    Falling,
    Rising,
    /// Out of sight while a film plays.
    Gone,
}
pub fn cursor(c: Cursor) {
    if SHAPE.replace(c) != c {
        arrow();
    }
}
/// The pointer is over a line that can be pulled to the sides.
pub fn wide_cursor(on: bool) {
    if WIDE.replace(on) != on {
        arrow();
    }
}
/// Something can be drawn there.
pub fn cross_cursor(on: bool) {
    if CROSS.replace(on) != on {
        arrow();
    }
}
/// The pointer is over text that can be edited.
pub fn text_cursor(on: bool) {
    if CURSOR.replace(on) != on {
        arrow();
    }
}
fn arrow() {
    unsafe {
        if SHAPE.get() == Cursor::Gone {
            SetCursor(None);
            return;
        }
        if let Ok(c) = LoadCursorW(
            None,
            if CURSOR.get() {
                IDC_IBEAM
            } else if WIDE.get() {
                IDC_SIZEWE
            } else if CROSS.get() {
                IDC_CROSS
            } else {
                match SHAPE.get() {
                    Cursor::Arrow | Cursor::Gone => IDC_ARROW,
                    Cursor::Cross => IDC_CROSS,
                    Cursor::Text => IDC_IBEAM,
                    Cursor::Hand => IDC_HAND,
                    Cursor::Move => IDC_SIZEALL,
                    Cursor::Wide => IDC_SIZEWE,
                    Cursor::High => IDC_SIZENS,
                    Cursor::Falling => IDC_SIZENWSE,
                    Cursor::Rising => IDC_SIZENESW,
                }
            },
        ) {
            SetCursor(Some(c));
        }
    }
}

/// The window of the desktop, or 0.
static DESK: AtomicIsize = AtomicIsize::new(0);
thread_local! {
    static AGAIN: Cell<u32> = const { Cell::new(0) };
}
unsafe extern "system" fn around(_: HWINEVENTHOOK, _: u32, _: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW.0 {
        super::event(DESK.load(Relaxed), Ev::Around);
    }
}

pub const WAKE: u32 = WM_APP + 9;
const CLASS: PCWSTR = w!("RancorWindow");
const HOST: PCWSTR = w!("RancorWindowHost");

fn border(h: HWND) -> i32 {
    unsafe {
        let d = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let send = |e| super::event(me, e);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let client = || {
            let mut p = POINT { x, y };
            let _ = ScreenToClient(h, &mut p);
            (p.x, p.y)
        };
        let watch = |outside: bool| {
            if WATCHED.replace((me, outside)) != (me, outside) {
                let flags = if outside { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE };
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: flags, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
        };
        if let Some(r) = rancor_platform::folder::menu_message(m, w, l) {
            return r;
        }
        if m == WM_GETOBJECT {
            return crate::uia::answer_for(h, w, l).unwrap_or_else(|| DefWindowProcW(h, m, w, l));
        }
        let big = w.0 as u32 == HTMAXBUTTON;
        if me == DESK.load(Relaxed) {
            match m {
                WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
                WM_NCCALCSIZE | WM_GETMINMAXINFO => return DefWindowProcW(h, m, w, l),
                // It stays below all other windows, also when it is clicked: only `lie_down` moves it.
                WM_WINDOWPOSCHANGING => {
                    let p = &mut *(l.0 as *mut WINDOWPOS);
                    p.flags |= SWP_NOZORDER;
                    return LRESULT(0);
                }
                WM_DISPLAYCHANGE | WM_DPICHANGED => {
                    send(Ev::Screen);
                    return LRESULT(0);
                }
                WM_SETTINGCHANGE => send(Ev::Screen),
                // Nobody closes the desktop with Alt+F4.
                WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_CLOSE => return LRESULT(0),
                _ if m != 0 && m == AGAIN.get() && w.0 != rancor_platform::tray::OURS => send(Ev::Shell),
                _ => {}
            }
        }
        match m {
            WM_NCCALCSIZE if w.0 != 0 => {
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                let r = DefWindowProcW(h, m, w, l);
                if r.0 != 0 {
                    return r;
                }
                // The borders at the sides stay, invisible, to be grabbed; the title goes.
                p.rgrc[0].top = if IsZoomed(h).as_bool() { top + border(h) } else { top };
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, m, w, l);
                if r.0 != HTCLIENT as isize {
                    return r;
                }
                let (x, y) = client();
                if y < border(h) && !IsZoomed(h).as_bool() && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
                    let mut c = RECT::default();
                    let _ = GetClientRect(h, &mut c);
                    let e = border(h) * 2;
                    return LRESULT(if x < e {
                        HTTOPLEFT
                    } else if x > c.right - e {
                        HTTOPRIGHT
                    } else {
                        HTTOP
                    } as isize);
                }
                let (x, y) = (x as f32, y as f32);
                return LRESULT(HOLDS.with_borrow(|m| {
                    m.get(&me).map_or(HTCLIENT, |o| match () {
                        _ if o.big.contains(x, y) => HTMAXBUTTON,
                        _ if o.bar.iter().any(|r| r.contains(x, y)) && !o.spots.iter().any(|r| r.contains(x, y)) => HTCAPTION,
                        _ => HTCLIENT,
                    })
                }) as isize);
            }
            WM_NCMOUSEMOVE => {
                watch(true);
                let (x, y) = client();
                send(if big { Ev::Move(x, y) } else { Ev::Leave });
                return DefWindowProcW(h, m, w, l);
            }
            WM_NCMOUSELEAVE => {
                WATCHED.set((0, false));
                send(Ev::Leave);
            }
            WM_NCLBUTTONDOWN if big => {
                let (x, y) = client();
                send(Ev::Press(Button::Left, x, y, false));
            }
            WM_NCLBUTTONDBLCLK if big => {}
            WM_NCLBUTTONUP if big => {
                let (x, y) = client();
                send(Ev::Release(Button::Left, x, y));
            }
            WM_MOUSEMOVE => {
                watch(false);
                send(Ev::Move(x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set((0, false));
                send(Ev::Leave);
            }
            WM_LBUTTONDOWN => send(Ev::Press(Button::Left, x, y, false)),
            WM_LBUTTONDBLCLK => send(Ev::Press(Button::Left, x, y, true)),
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => send(Ev::Press(Button::Right, x, y, false)),
            WM_MBUTTONDOWN => send(Ev::Press(Button::Middle, x, y, false)),
            WM_LBUTTONUP => send(Ev::Release(Button::Left, x, y)),
            WM_RBUTTONUP => send(Ev::Release(Button::Right, x, y)),
            WM_MBUTTONUP => send(Ev::Release(Button::Middle, x, y)),
            WM_XBUTTONUP => {
                // The buttons at the side of a mouse.
                send(Ev::Key(if (w.0 >> 16) & 1 != 0 { VK_BROWSER_BACK.0 } else { VK_BROWSER_FORWARD.0 }));
                return LRESULT(1);
            }
            WM_CAPTURECHANGED => send(Ev::Lost),
            WM_MOUSEWHEEL => {
                let (x, y) = client();
                send(Ev::Wheel((w.0 >> 16) as i16 as i32, x, y));
            }
            WM_GESTURENOTIFY => {
                let may = HOLDS.with_borrow(|m| m.get(&me).and_then(|o| o.fingers)).unwrap_or(if me == DESK.load(Relaxed) { May::Pull } else { May::Roll });
                REST.with(|r| r.iter().for_each(|r| r.set(0.0)));
                touch::begins(h, l, |_, _| may);
                return DefWindowProcW(h, m, w, l);
            }
            WM_GESTURE => {
                let Some(did) = touch::goes(h, l) else { return DefWindowProcW(h, m, w, l) };
                let pace = HOLDS.with_borrow(|m| m.get(&me).and_then(|o| o.pace)).unwrap_or(0.9) * GetDpiForWindow(h) as f32 / 96.0;
                match did {
                    Some(Did::Roll { by, at }) => REST.with(|r| {
                        let n = [by.0, by.1].map(|v| v as f32);
                        let (side, up) = (touch::steps(n[0], pace, &r[0]), touch::steps(n[1], pace, &r[1]));
                        if up != 0 {
                            send(Ev::Wheel(up, at.0, at.1));
                        }
                        if side != 0 {
                            send(Ev::Side(-side));
                        }
                    }),
                    Some(Did::Pinch { by, at }) => send(Ev::Pinch(by, at.0, at.1)),
                    None => {}
                }
            }
            WM_MOUSEHWHEEL => send(Ev::Side((w.0 >> 16) as i16 as i32)),
            WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
                arrow();
                return LRESULT(1);
            }
            WM_KEYDOWN => send(Ev::Key(w.0 as u16)),
            // Alt with an arrow is ours; Alt+F4 and Alt+Space belong to Windows.
            WM_SYSKEYDOWN if [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_RETURN, VK_F10].contains(&VIRTUAL_KEY(w.0 as u16)) => send(Ev::Key(w.0 as u16)),
            // But those who asked for it hear of all others.
            WM_SYSKEYDOWN if ![VK_F4, VK_SPACE, VK_TAB, VK_ESCAPE].contains(&VIRTUAL_KEY(w.0 as u16)) && WITH_ALT.with_borrow(|v| v.contains(&me)) => send(Ev::Key(w.0 as u16)),
            WM_KEYUP if WITH_ALT.with_borrow(|v| v.contains(&me)) => send(Ev::Up(w.0 as u16)),
            WM_SYSCHAR if w.0 != 32 && WITH_ALT.with_borrow(|v| v.contains(&me)) => {
                if let Some(c) = char::from_u32(w.0 as u32) {
                    send(Ev::Char(c));
                }
            }
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        send(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                send(Ev::Active(w.0 & 0xffff != WA_INACTIVE as usize));
                return DefWindowProcW(h, m, w, l);
            }
            WM_SIZE => {
                if w.0 as u32 != SIZE_MINIMIZED {
                    send(Ev::Size);
                }
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                send(Ev::Size);
            }
            WM_GETMINMAXINFO => {
                let i = &mut *(l.0 as *mut MINMAXINFO);
                let k = GetDpiForWindow(h) as f32 / 96.0;
                let (w, t) = LEAST.with_borrow(|v| v.get(&me).copied()).unwrap_or((520.0, 420.0));
                i.ptMinTrackSize = POINT { x: (w * k) as i32, y: (t * k) as i32 };
            }
            WM_COPYDATA => {
                let d = &*(l.0 as *const COPYDATASTRUCT);
                if d.dwData == LEAVE {
                    PostQuitMessage(0);
                } else if !d.lpData.is_null() {
                    let t = std::slice::from_raw_parts(d.lpData as *const u16, d.cbData as usize / 2);
                    let what = match d.dwData {
                        LOOK => super::What::Preview,
                        DRAW => super::What::Draw,
                        ASK => super::What::Ask,
                        DESKTOP => super::What::Desktop,
                        BOARD => super::What::Board,
                        APP => super::What::App,
                        _ => super::What::Files,
                    };
                    send(Ev::Ask(what, String::from_utf16_lossy(t)));
                }
                return LRESULT(1);
            }
            WM_SETTINGCHANGE => send(Ev::Settings),
            WM_DEVICECHANGE if matches!(w.0 as u32, 0x8000 | 0x8004) => send(Ev::Drives),
            WM_TIMER if w.0 == SOON => {
                let _ = KillTimer(Some(h), SOON);
                super::woken();
            }
            WM_TIMER => send(Ev::Timer(w.0)),
            WM_CLOSE => send(Ev::Close),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
            }
            WM_DESTROY => {
                HOLDS.with_borrow_mut(|m| m.remove(&me));
                WITH_ALT.with_borrow_mut(|v| v.retain(|h| *h != me));
                if DESK.load(Relaxed) == me {
                    DESK.store(0, Relaxed);
                }
                super::gone(me);
            }
            WAKE => super::woken(),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        for name in [CLASS, HOST, rancor_platform::desk::CLASS] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}
const OPEN: usize = 1;
const LOOK: usize = 2;
const LEAVE: usize = 3;
const DRAW: usize = 4;
const ASK: usize = 5;
const DESKTOP: usize = 6;
const BOARD: usize = 7;
const APP: usize = 8;
fn home() -> HSTRING {
    place(APART.load(Relaxed))
}
/// Some programs run in a process of their own, so that work in them outlives an update of the rest.
static APART: AtomicBool = AtomicBool::new(false);
pub fn set_apart() {
    APART.store(true, Relaxed);
}
fn place(apart: bool) -> HSTRING {
    let mut s = rancor_platform::util::data_dir().into_os_string();
    if apart {
        s.push("|apart");
    }
    s.as_os_str().into()
}
fn tell(apart: bool, what: usize, text: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, HOST, &place(apart)) else { return false };
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let t: Vec<u16> = text.encode_utf16().collect();
        let d = COPYDATASTRUCT { dwData: what, cbData: t.len() as u32 * 2, lpData: t.as_ptr() as _ };
        let mut r = 0;
        // Should it hang, a new one is better than none.
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&d as *const _ as isize), SMTO_ABORTIFHUNG, 1500, Some(&mut r)).0 != 0 && r == 1
    }
}
/// Leave it to the copy that is running already, if there is one.
pub fn ask(what: super::What, path: &str) -> bool {
    let what = match what {
        super::What::Files => OPEN,
        super::What::Preview => LOOK,
        super::What::Draw => DRAW,
        super::What::Ask => ASK,
        super::What::Desktop => DESKTOP,
        super::What::Board => BOARD,
        super::What::App => APP,
    };
    tell(what == APP && super::apart(path), what, path)
}
/// Is there a copy that runs?
pub fn running() -> bool {
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, HOST, &home()).is_ok() }
}
/// The running copy is to end.
pub fn leave() {
    tell(false, LEAVE, "");
}
/// Those that run apart too.
pub fn leave_all() {
    leave();
    tell(true, LEAVE, "");
}

/// A window that is never shown and only hears from the threads.
pub fn host() -> Result<isize> {
    unsafe { CreateWindowExW(WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(GetModuleHandleW(None)?.into()), None).map(id) }
}
const SOON: usize = 99;
/// More from the mouse or the keyboard is waiting already.
pub fn busy() -> bool {
    unsafe { GetQueueStatus(QS_INPUT) >> 16 != 0 }
}
/// Look again in a moment, whatever else happens.
pub fn soon(host: isize) {
    unsafe {
        SetTimer(Some(hwnd(host)), SOON, 10, None);
    }
}
pub fn wake(host: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(host)), WAKE, WPARAM(0), LPARAM(0));
    }
}

/// A window and the tree of what is seen in it.
pub struct Stage {
    pub h: isize,
    pub root: ContainerVisual,
    _target: DesktopWindowTarget,
    pub scale: f32,
    /// In units of the interface.
    pub w: f32,
    pub hgt: f32,
    /// Where it was before it covered the screen.
    was: Option<WINDOWPLACEMENT>,
}
impl Stage {
    /// `size` in units of the interface, in the middle of the screen with the pointer, or a little beside `near`.
    pub fn new(gfx: &Rc<Gfx>, title: &str, size: (f32, f32), near: Option<isize>) -> Result<Stage> {
        unsafe {
            let hi = GetModuleHandleW(None)?;
            let (cx, cy) = rancor_platform::util::cursor();
            // What has no place of its own is nowhere near.
            let mut there = RECT::default();
            let near = near.filter(|h| GetWindowRect(hwnd(*h), &mut there).is_ok() && there.right > there.left);
            let m = match near {
                Some(h) => MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST),
                None => MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTOPRIMARY),
            };
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(m, &mut i);
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let k = dx as f32 / 96.0;
            let a = i.rcWork;
            let (w, h) = (((size.0 * k) as i32).min((a.right - a.left) * 94 / 100), ((size.1 * k) as i32).min((a.bottom - a.top) * 94 / 100));
            let (mut x, mut y) = (a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2);
            if let Some(n) = near {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd(n), &mut r);
                (x, y) = (r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2);
                x = x.clamp(a.left, (a.right - w).max(a.left));
                y = y.clamp(a.top, (a.bottom - h).max(a.top));
            }
            if near.is_none() {
                // The next one does not cover the last one.
                let n = COUNT.replace(COUNT.get() + 1) % 6;
                let step = (n as f32 * 28.0 * k) as i32;
                (x, y) = ((x + step).min((a.right - w).max(a.left)), (y + step).min((a.bottom - h).max(a.top)));
            }
            let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, &HSTRING::from(title), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(hi.into()), None)?;
            if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
                let _ = s.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(super::ID));
            }
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
            // Ask for the frame again, now that the answer is ours.
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let c = &gfx.compositor;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
            let root = c.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            target.SetRoot(&root)?;
            let mut s = Stage { h: id(h), root, _target: target, scale: k, w: 0.0, hgt: 0.0, was: None };
            s.measure();
            Ok(s)
        }
    }
    /// The desktop: as large as the first screen, below everything else, and seen through.
    pub fn desk(gfx: &Rc<Gfx>) -> Result<Stage> {
        unsafe {
            let hi = GetModuleHandleW(None)?;
            let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, rancor_platform::desk::CLASS, &home(), WS_POPUP, 0, 0, 100, 100, None, None, Some(hi.into()), None)?;
            DESK.store(id(h), Relaxed);
            // A window of this size would pass for a game or a film, and Windows would keep its messages back.
            let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
            AGAIN.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            for (a, b) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
                // They end with the process, as the desktop does.
                SetWinEventHook(a, b, None, Some(around), 0, 0, WINEVENT_OUTOFCONTEXT);
            }
            let c = &gfx.compositor;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
            let root = c.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            target.SetRoot(&root)?;
            let mut s = Stage { h: id(h), root, _target: target, scale: 1.0, w: 0.0, hgt: 0.0, was: None };
            s.spread();
            Ok(s)
        }
    }
    /// Fill the first screen. Answers what is left of it beside bars, in units of the interface.
    pub fn spread(&mut self) -> Rect {
        unsafe {
            let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(m, &mut i);
            let (a, f) = (i.rcWork, i.rcMonitor);
            let _ = SetWindowPos(hwnd(self.h), Some(HWND_BOTTOM), f.left, f.top, f.right - f.left, f.bottom - f.top, SWP_NOACTIVATE);
            self.measure();
            let k = self.scale;
            rancor_core::rect((a.left - f.left) as f32 / k, (a.top - f.top) as f32 / k, (a.right - a.left) as f32 / k, (a.bottom - a.top) as f32 / k)
        }
    }
    /// Without any frame, above all others, across the top of the screen with the pointer: `part` of its height.
    pub fn hang(&mut self, part: f32) {
        unsafe {
            let h = hwnd(self.h);
            let (x, y) = rancor_platform::util::cursor();
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY), &mut i);
            let a = i.rcWork;
            SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_CLIPCHILDREN).0 as isize);
            self.aside();
            let sharp = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &sharp as *const _ as _, 4);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), a.left, a.top, a.right - a.left, ((a.bottom - a.top) as f32 * part) as i32, SWP_FRAMECHANGED | SWP_NOACTIVATE);
            self.measure();
        }
    }
    /// Cover the whole screen it is on, or go back to where it was.
    pub fn fill(&mut self, on: bool) {
        unsafe {
            let h = hwnd(self.h);
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            let frame = WS_OVERLAPPEDWINDOW.0 as isize;
            let corners = if on { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as _, 4);
            let how = SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
            if on {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(h, &mut p);
                self.was = Some(p);
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i);
                let r = i.rcMonitor;
                SetWindowLongPtrW(h, GWL_STYLE, style & !frame);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, how);
            } else if let Some(mut p) = self.was.take() {
                if p.showCmd == SW_SHOWNORMAL.0 as u32 {
                    p.showCmd = SW_SHOWNOACTIVATE.0 as u32;
                }
                SetWindowLongPtrW(h, GWL_STYLE, style | frame);
                let _ = SetWindowPlacement(h, &p);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE);
            }
            self.measure();
        }
    }
    pub fn seen(&self) -> bool {
        unsafe { IsWindowVisible(hwnd(self.h)).as_bool() }
    }
    /// Its button in the taskbar asks for attention.
    pub fn flash(&self) {
        unsafe {
            let i = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: hwnd(self.h), dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
            let _ = FlashWindowEx(&i);
        }
    }
    /// Appear without taking the keyboard.
    pub fn lie(&self) {
        unsafe {
            let _ = ShowWindow(hwnd(self.h), SW_SHOWNOACTIVATE);
        }
        rancor_platform::desk::lie_down(self.h);
    }
    /// Ask Windows how big it is now. True when anything is different.
    pub fn measure(&mut self) -> bool {
        unsafe {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd(self.h), &mut r);
            let k = GetDpiForWindow(hwnd(self.h)).max(48) as f32 / 96.0;
            let new = (k, r.right as f32 / k, r.bottom as f32 / k);
            let was = (self.scale, self.w, self.hgt);
            (self.scale, self.w, self.hgt) = new;
            was != new
        }
    }
    /// Another size, in the middle of the screen or of `near`.
    pub fn resize(&self, size: (f32, f32), near: Option<isize>) {
        unsafe {
            let me = hwnd(self.h);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(near.map_or(me, hwnd), MONITOR_DEFAULTTONEAREST), &mut i);
            let a = i.rcWork;
            let (mut r, mut c) = (RECT::default(), RECT::default());
            let _ = GetWindowRect(me, &mut r);
            let _ = GetClientRect(me, &mut c);
            // The borders that nobody sees count for Windows.
            let more = (r.right - r.left - c.right, r.bottom - r.top - c.bottom);
            let fit = |v: f32, more: i32, room: i32| ((v * self.scale) as i32 + more).min(room * 94 / 100);
            let (w, h) = (fit(size.0, more.0, a.right - a.left), fit(size.1, more.1, a.bottom - a.top));
            let mut o = a;
            if let Some(n) = near {
                let _ = GetWindowRect(hwnd(n), &mut o);
            }
            let x = ((o.left + o.right - w) / 2).clamp(a.left, (a.right - w).max(a.left));
            let y = ((o.top + o.bottom - h) / 2).clamp(a.top, (a.bottom - h).max(a.top));
            let _ = SetWindowPos(me, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    pub fn dark(&self, on: bool) {
        let v = BOOL(on as i32);
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd(self.h), DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const _ as _, 4);
        }
    }
    pub fn show(&self) {
        let quiet = std::env::var_os("RANCOR_TEST").is_some();
        unsafe {
            if quiet {
                // Behind everything, so that nobody is disturbed.
                let _ = ShowWindow(hwnd(self.h), SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(hwnd(self.h), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            } else {
                let _ = ShowWindow(hwnd(self.h), if IsIconic(hwnd(self.h)).as_bool() { SW_RESTORE } else { SW_SHOW });
                crate::win::focus(self.h);
            }
        }
    }
    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(hwnd(self.h), SW_HIDE);
        }
    }
    /// It belongs to another program for a while, so it is no window of its own in the dock.
    pub fn aside(&self) {
        unsafe {
            let h = hwnd(self.h);
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_TOOLWINDOW.0 as isize);
        }
    }
    pub fn title(&self, s: &str) {
        unsafe {
            let _ = SetWindowTextW(hwnd(self.h), &HSTRING::from(s));
        }
    }
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    pub fn timer(&self, id: usize, ms: Option<u32>) {
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(hwnd(self.h)), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(hwnd(self.h)), id);
                }
            }
        }
    }
    pub fn big(&self) -> bool {
        unsafe { IsZoomed(hwnd(self.h)).as_bool() }
    }
    pub fn command(&self, c: u32) {
        unsafe {
            let _ = PostMessageW(Some(hwnd(self.h)), WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0));
        }
    }
    /// The window of one of our small programs: its own id, and its own picture.
    pub fn wear(&self, app: &str, gfx: &Rc<Gfx>, which: super::Which) -> Result<()> {
        unsafe {
            if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd(self.h)) {
                let _ = s.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(app));
            }
            for (kind, px) in [(ICON_BIG, 64), (ICON_SMALL, 24)] {
                let bgra = gfx.offscreen(px, px, 1.0, |p| which.draw(p, rancor_core::rect(0.0, 0.0, px as f32, px as f32)))?;
                if let Some(i) = rancor_platform::image::to_hicon(&rancor_platform::image::Pixels { w: px, h: px, bgra }) {
                    SendMessageW(hwnd(self.h), WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(i.0 as isize)));
                }
            }
            Ok(())
        }
    }
    /// The picture in the taskbar and in the list of windows.
    pub fn icon(&self) {
        unsafe {
            let Ok(exe) = std::env::current_exe() else { return };
            let mut big = HICON::default();
            if ExtractIconExW(&HSTRING::from(exe.as_os_str()), 1, Some(&mut big), None, 1) > 0 {
                SendMessageW(hwnd(self.h), WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
            }
        }
    }
}
pub fn destroy(h: isize) {
    crate::uia::forget(h);
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// The process of the copy that runs.
pub fn process() -> Option<u32> {
    unsafe {
        let h = FindWindowExW(Some(HWND_MESSAGE), None, HOST, &home()).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}
