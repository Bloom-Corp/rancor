//! What the mouse does, wherever it is: somebody shakes it and looks for the pointer, or marks text with it. Costs nothing
//! while it rests. Windows tells only one window of a program about the mouse, so everybody who wants to know asks here.
use crate::util::cursor;
use crate::Post;
use rancor_core::letters::{Marked, Marking};
use rancor_core::shake::Shake;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static THREAD: AtomicU32 = AtomicU32::new(0);
/// Somebody wants to know as well when it is shaken with something on it.
pub static HAND: AtomicBool = AtomicBool::new(false);
/// Which of it is wanted.
pub static SHAKES: AtomicBool = AtomicBool::new(false);
pub static MARKS: AtomicBool = AtomicBool::new(false);
/// Tell of the next press or turn of the wheel, once.
pub static NEXT: AtomicBool = AtomicBool::new(false);
/// A fast mouse moves a thousand times a second. So often is enough.
const EVERY: Duration = Duration::from_millis(9);
/// The same while nobody waits for it to be shaken.
const RARELY: Duration = Duration::from_millis(24);

pub enum Mouse {
    /// Shaken, `true`: with something on it. Again and again.
    Shaken(bool),
    /// Perhaps text was marked.
    Marked(Marked),
    /// A button went down, or the wheel was turned; see `NEXT`.
    Next,
}

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
/// The button that pulls things is held.
fn pulling() -> bool {
    down(if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON })
}
fn free() -> bool {
    // Whoever holds a button is drawing or pulling something, and a game has no pointer.
    let mut i = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let there = unsafe { GetCursorInfo(&mut i) }.is_ok() && i.flags == CURSOR_SHOWING;
    there && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(down)
}

/// The buttons and the wheel in one message of the mouse.
fn buttons(l: LPARAM) -> u32 {
    let (mut r, mut n) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
    unsafe {
        let got = GetRawInputData(HRAWINPUT(l.0 as _), RID_INPUT, Some(&mut r as *mut _ as _), &mut n, size_of::<RAWINPUTHEADER>() as u32);
        if got == u32::MAX || r.header.dwType != RIM_TYPEMOUSE.0 {
            return 0;
        }
        r.data.mouse.Anonymous.Anonymous.usButtonFlags as u32
    }
}

/// Listen, and say what it does. Does nothing if it listens already.
pub fn start(post: Post<Mouse>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("seek", move || unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("RancorSeek"), ..Default::default() };
        RegisterClassW(&c);
        let Ok(h) = CreateWindowExW(Default::default(), w!("RancorSeek"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
        let mouse = |how, to| RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: how, hwndTarget: to };
        let _ = RegisterRawInputDevices(&[mouse(RIDEV_INPUTSINK, h)], size_of::<RAWINPUTDEVICE>() as u32);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let (mut m, mut s, mut marking) = (MSG::default(), Shake::default(), Marking::default());
        let mut press = |l: LPARAM| {
            let b = buttons(l);
            if b == 0 {
                return;
            }
            if b & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN | RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0 && NEXT.swap(false, Relaxed)
            {
                post(Mouse::Next);
            }
            if MARKS.load(Relaxed) {
                let other = GetSystemMetrics(SM_SWAPBUTTON) != 0;
                let (down, up) = if other { (RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP) } else { (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP) };
                if b & down != 0 {
                    marking.down(GetTickCount64(), cursor(), GetDoubleClickTime() as u64);
                }
                if let Some(m) = Some(()).filter(|_| b & up != 0).and_then(|_| marking.up(cursor())) {
                    post(Mouse::Marked(m));
                }
            }
        };
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            // It has to be read before Windows clears it away.
            if m.message == WM_INPUT {
                press(m.lParam);
            }
            DispatchMessageW(&m);
            if m.message != WM_INPUT {
                continue;
            }
            let (x, y) = cursor();
            let shakes = SHAKES.load(Relaxed);
            if shakes && s.at(GetTickCount64(), x as f32, y as f32) {
                if free() {
                    post(Mouse::Shaken(false));
                } else if HAND.load(Relaxed) && pulling() {
                    post(Mouse::Shaken(true));
                    s.forget();
                } else {
                    s.forget();
                }
            }
            std::thread::sleep(if shakes { EVERY } else { RARELY });
            // Of those that came in the meantime only the buttons say something new.
            while PeekMessageW(&mut m, Some(h), WM_INPUT, WM_INPUT, PM_REMOVE).as_bool() {
                press(m.lParam);
                DispatchMessageW(&m);
            }
        }
        let _ = RegisterRawInputDevices(&[mouse(RIDEV_REMOVE, HWND::default())], size_of::<RAWINPUTDEVICE>() as u32);
        let _ = DestroyWindow(h);
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(Duration::from_secs(1));
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// All pointers of Windows, by their numbers.
const POINTERS: [u32; 14] = [32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650, 32651];
/// Make the small one invisible while there is a large one, or show it again as the user has it. Whoever watches over us
/// shows it as well, should we fail.
pub fn hide(on: bool) {
    unsafe {
        if !on {
            let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default());
            return;
        }
        let (keep, none) = ([0xffu8; 128], [0u8; 128]);
        for p in POINTERS {
            // Windows takes each of them away with it.
            if let Ok(c) = CreateCursor(None, 0, 0, 32, 32, keep.as_ptr() as _, none.as_ptr() as _) {
                let _ = SetSystemCursor(c, SYSTEM_CURSOR_ID(p));
            }
        }
    }
}
