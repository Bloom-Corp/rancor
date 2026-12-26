//! The mouse is shaken: somebody looks for the pointer. Listens to its movements, which costs nothing while it rests.
use crate::util::cursor;
use crate::Post;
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
/// A fast mouse moves a thousand times a second. So often is enough.
const EVERY: Duration = Duration::from_millis(9);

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

/// Say so again and again while it is shaken; `true`: with something on it. Does nothing if it listens already.
pub fn start(post: Post<bool>) {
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
        let (mut m, mut s) = (MSG::default(), Shake::default());
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
            if m.message != WM_INPUT {
                continue;
            }
            let (x, y) = cursor();
            if s.at(GetTickCount64(), x as f32, y as f32) {
                if free() {
                    post(false);
                } else if HAND.load(Relaxed) && pulling() {
                    post(true);
                    s.forget();
                } else {
                    s.forget();
                }
            }
            std::thread::sleep(EVERY);
            // Those that came in the meantime say nothing new.
            while PeekMessageW(&mut m, Some(h), WM_INPUT, WM_INPUT, PM_REMOVE).as_bool() {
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
