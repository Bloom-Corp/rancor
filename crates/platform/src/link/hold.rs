//! One pointer and one keyboard for two computers. A line one dot wide lies on the edge towards the other one and costs
//! nothing until the pointer stands on it; only while the pointer is over there do we listen to mouse and keys, and hold
//! them back here.
use super::{Out, Pipe};
use crate::util::{self, monitors};
use rancor_core::link::{along, edge, enter, leaves, Pad, Reach, Screen, Side};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What we press here for others carries this, so that nobody takes it for a loop.
const MARK: usize = 0x5243_4c4b;
/// The pointer has to stand at the edge this long, in milliseconds, so that it is not lost while reaching for something there.
const STAY: u32 = 130;
const TELL: u32 = WM_APP + 21;
/// Nobody comes back at a place, only back.
const NOWHERE: usize = usize::MAX;

/// Somebody holds our pointer right now, so it does not go anywhere from here.
static HELD: AtomicBool = AtomicBool::new(false);
/// To whom it went, and the thread that knows.
static AWAY: Mutex<Option<(String, u32)>> = Mutex::new(None);

fn screens() -> Vec<Screen> {
    monitors().iter().map(|m| (m.x, m.y, m.w, m.h)).collect()
}
fn holds(m: &util::Monitor, p: (i32, i32)) -> bool {
    p.0 >= m.x && p.0 < m.x + m.w && p.1 >= m.y && p.1 < m.y + m.h
}
fn button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(util::holds)
}

/// It comes back from this one: that far along the edge, or just where it was.
pub fn back(id: &str, at: Option<f64>) {
    let a = AWAY.lock().unwrap();
    if let Some((_, t)) = a.as_ref().filter(|a| a.0 == id) {
        unsafe {
            let _ = PostThreadMessageW(*t, TELL, WPARAM(at.map_or(NOWHERE, |a| (a.clamp(0.0, 1.0) * 1e6) as usize)), LPARAM(0));
        }
    }
}
pub fn all_back() {
    let id = AWAY.lock().unwrap().as_ref().map(|a| a.0.clone());
    if let Some(id) = id {
        back(&id, None);
    }
}

/// Watches the edges for as long as it lives.
pub struct Watch {
    pub what: Vec<(String, Side)>,
    pub lines: Vec<u32>,
    thread: u32,
}
struct Way {
    id: String,
    side: Side,
    out: Pipe,
    edge: Vec<Screen>,
    strips: Vec<HWND>,
}
struct Gone {
    way: usize,
    from: (i32, i32),
    scale: f64,
    /// The keys and buttons that went down while it was over there.
    down: HashSet<u16>,
    hooks: Vec<HHOOK>,
    veil: HWND,
}
#[derive(Default)]
struct Here {
    ways: Vec<Way>,
    gone: Option<Gone>,
    went: Option<Box<dyn Fn(Option<String>)>>,
}
thread_local! {
    static HERE: RefCell<Here> = RefCell::default();
    /// Where the pointer was when the lines were laid, or when it came back. Only resting there is no wish to go over.
    static RESTS: Cell<(i32, i32)> = const { Cell::new((i32::MIN, 0)) };
}

unsafe extern "system" fn strip(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEMOVE => {
                if !HELD.load(SeqCst) && RESTS.get() != util::cursor() {
                    RESTS.set((i32::MIN, 0));
                    SetTimer(Some(h), 1, STAY, None);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == 2 => {
                let _ = KillTimer(Some(h), 2);
                RESTS.set(util::cursor());
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                LRESULT(0)
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), 1);
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                let p = util::cursor();
                let on = p.0 >= r.left && p.0 < r.right && p.1 >= r.top && p.1 < r.bottom;
                if on && !button_down() && !HELD.load(SeqCst) {
                    let _ = PostThreadMessageW(GetCurrentThreadId(), TELL + 1, WPARAM(h.0 as usize), LPARAM(0));
                }
                LRESULT(0)
            }
            // Whoever presses the last dot means what lies under it.
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                let _ = ShowWindow(h, SW_HIDE);
                let b = (m == WM_RBUTTONDOWN) as u8;
                press(&[click(b, false), click(b, true)]);
                SetTimer(Some(h), 2, 1500, None);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                let _ = PostThreadMessageW(GetCurrentThreadId(), TELL + 2, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_SETCURSOR if GetWindowLongPtrW(h, GWLP_USERDATA) == 1 => {
                SetCursor(None);
                LRESULT(1)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn window(r: Screen, veil: bool) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let class = w!("RancorEdge");
        let c = WNDCLASSW { lpfnWndProc: Some(strip), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class, w!(""), WS_POPUP, r.0, r.1, r.2, r.3, None, None, Some(inst.into()), None).ok()?;
        // Not quite nothing, or the pointer falls through.
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
        SetWindowLongPtrW(h, GWLP_USERDATA, veil as isize);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        Some(h)
    }
}
impl Watch {
    pub fn start(v: Vec<(String, Side, Pipe)>, lines: Vec<u32>, went: impl Fn(Option<String>) + Send + 'static) -> Watch {
        let what = v.iter().map(|x| (x.0.clone(), x.1)).collect();
        let (tx, rx) = channel();
        util::thread("link edge", move || unsafe {
            // A slow answer here makes every mouse in Windows slow.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            HERE.with_borrow_mut(|h| {
                h.ways = v.into_iter().map(|(id, side, out)| Way { id, side, out, edge: vec![], strips: vec![] }).collect();
                h.went = Some(Box::new(went));
            });
            lay();
            let _ = tx.send(GetCurrentThreadId());
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                match m.message {
                    TELL if m.hwnd.is_invalid() => home((m.wParam.0 != NOWHERE).then_some(m.wParam.0 as f64 / 1e6)),
                    x if x == TELL + 1 && m.hwnd.is_invalid() => leave(m.wParam.0 as isize),
                    x if x == TELL + 2 && m.hwnd.is_invalid() => {
                        home(None);
                        lay();
                    }
                    _ => _ = DispatchMessageW(&m),
                }
            }
            home(None);
            HERE.with_borrow_mut(|h| h.ways.drain(..).flat_map(|w| w.strips).for_each(|s| _ = DestroyWindow(s)));
        });
        Watch { what, lines, thread: rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or(0) }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
/// Lay the lines along the edges, as the screens are now.
fn lay() {
    let all = screens();
    RESTS.set(util::cursor());
    HERE.with_borrow_mut(|h| {
        let mut taken = vec![];
        for w in &mut h.ways {
            w.strips.drain(..).for_each(|s| unsafe { _ = DestroyWindow(s) });
            w.edge = edge(&all, w.side);
            // Two on the same side: the first one has it.
            if !taken.contains(&w.side) {
                taken.push(w.side);
                w.strips = w.edge.iter().filter_map(|r| window(*r, false)).collect();
            }
        }
    });
}
/// Over to the other one.
fn leave(strip: isize) {
    let done = HERE.with_borrow_mut(|h| unsafe {
        if h.gone.is_some() {
            return None;
        }
        let i = h.ways.iter().position(|w| w.strips.iter().any(|s| util::id(*s) == strip))?;
        let from = util::cursor();
        let at = along(&h.ways[i].edge, h.ways[i].side, from);
        let m = monitors().into_iter().find(|m| holds(m, from))?;
        let centre = (m.x + m.w / 2, m.y + m.h / 2);
        // Two hooks or none: half of it would be worse than nothing.
        let one = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0).ok()?;
        let Ok(two) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) else {
            let _ = UnhookWindowsHookEx(one);
            return None;
        };
        let veil = window((centre.0 - 8, centre.1 - 8, 16, 16), true).unwrap_or_default();
        util::point(centre);
        h.gone = Some(Gone { way: i, from, scale: 1.0 / m.scale.max(1.0) as f64, down: HashSet::new(), hooks: vec![one, two], veil });
        let w = &h.ways[i];
        let _ = w.out.send(Out::Reach(Reach::Comes(at)));
        *AWAY.lock().unwrap() = Some((w.id.clone(), GetCurrentThreadId()));
        Some(w.id.clone())
    });
    if let Some(id) = done {
        HERE.with_borrow(|h| h.went.as_ref().inspect(|f| f(Some(id))).is_some());
    }
}
/// Back here.
fn home(at: Option<f64>) {
    let was = HERE.with_borrow_mut(|h| unsafe {
        let g = h.gone.take()?;
        g.hooks.iter().for_each(|k| _ = UnhookWindowsHookEx(*k));
        if !g.veil.is_invalid() {
            let _ = DestroyWindow(g.veil);
        }
        let w = &h.ways[g.way];
        let _ = w.out.send(Out::Reach(Reach::Over));
        let to = at.and_then(|a| enter(&w.edge, w.side, a)).unwrap_or(g.from);
        RESTS.set(to);
        util::point(to);
        *AWAY.lock().unwrap() = None;
        Some(())
    });
    if was.is_some() {
        HERE.with_borrow(|h| h.went.as_ref().inspect(|f| f(None)).is_some());
    }
}
/// Is it over there? Then this goes the same way.
fn over(f: impl FnOnce(&mut Gone, &Pipe) -> bool) -> bool {
    HERE.with(|h| {
        // While something else is being done with it, nothing is held back.
        let Ok(mut h) = h.try_borrow_mut() else { return false };
        let h = &mut *h;
        let Some(g) = &mut h.gone else { return false };
        let out = &h.ways[g.way].out;
        f(g, out)
    })
}
unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            let side = (m.mouseData >> 16) as i16;
            let what = |g: &Gone| match w.0 as u32 {
                WM_MOUSEMOVE => {
                    // It still stands where it was; this is where the hand wants it.
                    let at = util::cursor();
                    let (x, y) = (m.pt.x - at.0, m.pt.y - at.1);
                    (x != 0 || y != 0).then_some(Reach::Move(x as f64 * g.scale, y as f64 * g.scale))
                }
                WM_LBUTTONDOWN => Some(Reach::Button(0, true)),
                WM_LBUTTONUP => Some(Reach::Button(0, false)),
                WM_RBUTTONDOWN => Some(Reach::Button(1, true)),
                WM_RBUTTONUP => Some(Reach::Button(1, false)),
                WM_MBUTTONDOWN => Some(Reach::Button(2, true)),
                WM_MBUTTONUP => Some(Reach::Button(2, false)),
                WM_XBUTTONDOWN => Some(Reach::Button(2 + side.clamp(1, 2) as u8, true)),
                WM_XBUTTONUP => Some(Reach::Button(2 + side.clamp(1, 2) as u8, false)),
                WM_MOUSEWHEEL => Some(Reach::Wheel(side as i32, false)),
                WM_MOUSEHWHEEL => Some(Reach::Wheel(side as i32, true)),
                _ => None,
            };
            let swallow = over(|g, out| {
                if let Some(r) = what(g) {
                    let _ = out.send(Out::Reach(r));
                    return true;
                }
                // Our own step to the middle goes through.
                w.0 as u32 != WM_MOUSEMOVE
            });
            if swallow {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let vk = k.vkCode as u16;
            let swallow = over(|g, out| {
                if !down && !g.down.contains(&vk) {
                    // It went down while the pointer was still here, so here it goes up.
                    return false;
                }
                if down {
                    g.down.insert(vk);
                } else {
                    g.down.remove(&vk);
                }
                let has = |a: VIRTUAL_KEY, b: VIRTUAL_KEY| g.down.contains(&a.0) || g.down.contains(&b.0);
                if down && vk == VK_ESCAPE.0 && has(VK_LCONTROL, VK_RCONTROL) && has(VK_LMENU, VK_RMENU) {
                    // The way back that always works.
                    let _ = PostThreadMessageW(GetCurrentThreadId(), TELL, WPARAM(NOWHERE), LPARAM(0));
                    return true;
                }
                let _ = out.send(Out::Reach(Reach::Key(vk, k.scanCode as u16, k.flags.contains(LLKHF_EXTENDED), down)));
                true
            });
            if swallow {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn mouse(x: i32, y: i32, data: i32, f: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: f, time: 0, dwExtraInfo: MARK } } }
}
fn press(all: &[INPUT]) {
    if !all.is_empty() {
        unsafe {
            SendInput(all, size_of::<INPUT>() as i32);
        }
    }
}
/// The pointer exactly there, as if a hand had moved it.
fn to(x: i32, y: i32) -> INPUT {
    let v = |i| unsafe { GetSystemMetrics(i) };
    let (l, t, w, h) = (v(SM_XVIRTUALSCREEN), v(SM_YVIRTUALSCREEN), v(SM_CXVIRTUALSCREEN).max(1) as i64, v(SM_CYVIRTUALSCREEN).max(1) as i64);
    let one = |p: i32, from: i32, n: i64| (((p - from) as i64 * 65536 + n - 1) / n) as i32;
    mouse(one(x, l, w), one(y, t, h), 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)
}
fn click(b: u8, down: bool) -> INPUT {
    // Windows changes the two over by itself, if somebody has asked for that.
    let b = if b < 2 && unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { 1 - b } else { b };
    let (d, u, data) = match b {
        0 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        n => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, n as i32 - 2),
    };
    mouse(0, 0, data, if down { d } else { u })
}
fn key(vk: u16, scan: u16, added: bool, down: bool) -> INPUT {
    let mut f = KEYBD_EVENT_FLAGS(0);
    if added {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        f |= KEYEVENTF_KEYUP;
    }
    // By its place on the keyboard, so that the language of this computer decides what it writes.
    if scan != 0 {
        f |= KEYEVENTF_SCANCODE;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: f, time: 0, dwExtraInfo: MARK } } }
}

#[cfg(test)]
pub static SEEN: Mutex<Option<Vec<Reach>>> = Mutex::new(None);

/// Our pointer in the hand of somebody else.
#[derive(Default)]
pub struct Held {
    on: bool,
    /// What was lost of a dot, for the next time.
    rest: (f64, f64),
    keys: Vec<(u16, u16, bool)>,
    buttons: Vec<u8>,
}
impl Held {
    pub fn on(&self) -> bool {
        self.on
    }
    /// Do what it says. If the pointer leaves over the side the other one stands on, this is where.
    pub fn take(&mut self, r: Reach, side: Side) -> Option<f64> {
        #[cfg(test)]
        if let Some(v) = SEEN.lock().unwrap().as_mut() {
            // A computer that only writes down what it is told. A wheel turned down sends the pointer back.
            self.on |= matches!(r, Reach::Comes(_));
            v.push(r);
            return matches!(r, Reach::Wheel(..-1, _)).then(|| {
                self.on = false;
                0.25
            });
        }
        if let Reach::Comes(at) = r {
            let e = edge(&screens(), side);
            let (x, y) = enter(&e, side, at)?;
            self.on = true;
            self.rest = (0.0, 0.0);
            HELD.store(true, SeqCst);
            press(&[to(x, y)]);
            return None;
        }
        if !self.on {
            return None;
        }
        match r {
            Reach::Move(dx, dy) => {
                let p = util::cursor();
                let e = edge(&screens(), side);
                if self.buttons.is_empty() && leaves(&e, side, p, (dx, dy)) {
                    self.let_go();
                    return Some(along(&e, side, p));
                }
                let k = monitors().iter().find(|m| holds(m, p)).map_or(1.0, |m| m.scale) as f64;
                let (x, y) = (dx * k + self.rest.0, dy * k + self.rest.1);
                self.rest = (x - x.round(), y - y.round());
                press(&[to(p.0 + x.round() as i32, p.1 + y.round() as i32)]);
            }
            Reach::Button(b, down) => {
                self.buttons.retain(|x| *x != b);
                if down {
                    self.buttons.push(b);
                }
                press(&[click(b, down)]);
            }
            Reach::Wheel(n, side) => press(&[mouse(0, 0, n, if side { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL })]),
            Reach::Key(vk, scan, added, down) => {
                self.keys.retain(|k| (k.0, k.1) != (vk, scan));
                if down {
                    self.keys.push((vk, scan, added));
                }
                press(&[key(vk, scan, added, down)]);
            }
            _ => {}
        }
        None
    }
    /// Nothing stays pressed. Was it held at all?
    pub fn let_go(&mut self) -> bool {
        let mut v: Vec<INPUT> = self.buttons.drain(..).map(|b| click(b, false)).collect();
        v.extend(self.keys.drain(..).map(|(a, b, c)| key(a, b, c, false)));
        press(&v);
        let was = std::mem::take(&mut self.on);
        if was {
            HELD.store(false, SeqCst);
        }
        was
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// What the touchpad on a phone does.
pub fn pad(p: &Pad) {
    let hold = |with: &[bool; 4]| -> Vec<VIRTUAL_KEY> { [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].into_iter().zip(with).filter(|x| *x.1).map(|x| x.0).collect() };
    let around = |keys: &[VIRTUAL_KEY], inner: Vec<INPUT>| {
        let mut v: Vec<INPUT> = keys.iter().map(|k| key(k.0, 0, false, true)).collect();
        v.extend(inner);
        v.extend(keys.iter().rev().map(|k| key(k.0, 0, false, false)));
        press(&v);
    };
    static LEFT: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));
    match p {
        Pad::Move(x, y) => {
            let mut l = LEFT.lock().unwrap();
            let (x, y) = (x + l.0, y + l.1);
            *l = (x - x.round(), y - y.round());
            press(&[mouse(x.round() as i32, y.round() as i32, 0, MOUSEEVENTF_MOVE)]);
        }
        Pad::Wheel(x, y) => {
            let mut v = vec![];
            if y.abs() >= 1.0 {
                v.push(mouse(0, 0, *y as i32, MOUSEEVENTF_WHEEL));
            }
            if x.abs() >= 1.0 {
                v.push(mouse(0, 0, -*x as i32, MOUSEEVENTF_HWHEEL));
            }
            press(&v);
        }
        Pad::Click(b, n) => press(&(0..*n).flat_map(|_| [click(*b, true), click(*b, false)]).collect::<Vec<_>>()),
        Pad::Down => press(&[click(0, true)]),
        Pad::Up => press(&[click(0, false)]),
        Pad::Key(k, with) => {
            let added = matches!(k, 0x21..=0x28 | 0x2e);
            around(&hold(with), vec![key(*k, 0, added, true), key(*k, 0, added, false)]);
        }
        Pad::Write(t, with) => {
            let keys = hold(with);
            // With Ctrl or Alt held it is a key; otherwise the letter itself, whatever the language.
            if with[0] || with[1] || with[3] {
                let all: Vec<INPUT> =
                    t.encode_utf16().map(|c| unsafe { VkKeyScanW(c) }).filter(|k| *k != -1).flat_map(|k| [key(k as u16 & 255, 0, false, true), key(k as u16 & 255, 0, false, false)]).collect();
                return around(&keys, all);
            }
            let one = |c: u16, up: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: c, dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE }, time: 0, dwExtraInfo: MARK } },
            };
            press(&t.encode_utf16().flat_map(|c| [one(c, false), one(c, true)]).collect::<Vec<_>>());
        }
    }
}
