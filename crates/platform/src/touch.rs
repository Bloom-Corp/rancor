//! Fingers on the screen. Windows makes clicks of taps, right clicks of long presses, and pulls of
//! everything else. Here fingers also roll what can be rolled, and make things bigger with two of them.
//!
//! Windows asks once at the beginning of each touch what is wanted at that place, so nothing runs while nobody touches.
use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, POINTS};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::Touch::*;

// From Windows' winuser.h, where these are plain numbers.
const PAN: u32 = 1;
const UP_AND_DOWN: u32 = 2;
const SIDEWAYS: u32 = 4;
const GUTTER: u32 = 8;
const INERTIA: u32 = 16;
/// Everything there is to zoom, turn or tap with two fingers.
const ALL: u32 = 1;
const BEGIN: u32 = 1;

/// What fingers do at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    /// One finger is a mouse there.
    Pull,
    /// One finger up or down rolls; to the sides it still pulls.
    Roll,
    /// One finger is a mouse, two move everything and make it bigger.
    Two,
}
/// What they did. Points are pixels of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    Roll { by: (i32, i32), at: (i32, i32) },
    Pinch { by: f32, at: (i32, i32) },
}
thread_local! {
    static LAST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static APART: Cell<u64> = const { Cell::new(0) };
}

fn inside(h: HWND, p: POINTS) -> (i32, i32) {
    let mut p = POINT { x: p.x as i32, y: p.y as i32 };
    let _ = unsafe { ScreenToClient(h, &mut p) };
    (p.x, p.y)
}
fn wanted(m: May) -> [GESTURECONFIG; 5] {
    let one = |id: GESTURECONFIG_ID, want: u32, block: u32| GESTURECONFIG { dwID: id, dwWant: want, dwBlock: block };
    let pan = match m {
        May::Pull => one(GID_PAN, 0, PAN),
        May::Roll => one(GID_PAN, PAN | UP_AND_DOWN | GUTTER | INERTIA, SIDEWAYS),
        May::Two => one(GID_PAN, PAN | INERTIA, UP_AND_DOWN | GUTTER | SIDEWAYS),
    };
    let zoom = if m == May::Two { one(GID_ZOOM, ALL, 0) } else { one(GID_ZOOM, 0, ALL) };
    [pan, zoom, one(GID_ROTATE, 0, ALL), one(GID_TWOFINGERTAP, 0, ALL), one(GID_PRESSANDTAP, 0, ALL)]
}

/// For `WM_GESTURENOTIFY`, which still has to go to Windows afterwards.
///
/// # Safety
/// `l` is what came with the message.
pub unsafe fn begins(h: HWND, l: LPARAM, may: impl FnOnce(i32, i32) -> May) {
    let n = unsafe { &*(l.0 as *const GESTURENOTIFYSTRUCT) };
    let (x, y) = inside(h, n.ptsLocation);
    let _ = unsafe { SetGestureConfig(h, 0, &wanted(may(x, y)), size_of::<GESTURECONFIG>() as u32) };
}
/// For `WM_GESTURE`. `None`: it was nothing of ours and belongs to Windows; otherwise it is dealt with.
///
/// # Safety
/// `l` is what came with the message.
pub unsafe fn goes(h: HWND, l: LPARAM) -> Option<Option<Did>> {
    let from = HGESTUREINFO(l.0 as *mut _);
    let mut i = GESTUREINFO { cbSize: size_of::<GESTUREINFO>() as u32, ..Default::default() };
    unsafe { GetGestureInfo(from, &mut i) }.ok()?;
    let at = inside(h, i.ptsLocation);
    let begins = i.dwFlags & BEGIN != 0;
    let did = match GESTURECONFIG_ID(i.dwID) {
        GID_PAN => {
            let last = LAST.replace(at);
            (!begins && last != at).then_some(Did::Roll { by: (at.0 - last.0, at.1 - last.1), at })
        }
        GID_ZOOM => {
            let far = i.ullArguments & 0xffff_ffff;
            let last = APART.replace(far);
            (!begins && last > 0 && far > 0 && last != far).then_some(Did::Pinch { by: far as f32 / last as f32, at })
        }
        _ => return None,
    };
    let _ = unsafe { CloseGestureInfoHandle(from) };
    Some(did)
}

/// The same way of a finger in the steps of a wheel. What is left over waits for the next one, and it is never a
/// whole notch, because those glide and a finger is followed at once.
pub fn steps(px: f32, pace: f32, rest: &Cell<f32>) -> i32 {
    let all = px / pace + rest.get();
    let mut n = all.trunc() as i32;
    if n != 0 && n % 120 == 0 {
        n -= n.signum();
    }
    rest.set(all - n as f32);
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_finger_loses_nothing_on_the_way() {
        let rest = Cell::new(0.0);
        let sum: i32 = (0..300).map(|_| steps(1.0, 0.9 * 1.25, &rest)).sum();
        assert!((sum as f32 - 300.0 / 1.125).abs() < 1.1, "{sum}");
        rest.set(0.0);
        assert_eq!((steps(120.0, 1.0, &rest), steps(0.0, 1.0, &rest)), (119, 1));
        assert_eq!(steps(-240.0, 1.0, &Cell::new(0.0)), -239);
    }
    #[test]
    fn a_place_says_what_fingers_do() {
        let one = UP_AND_DOWN;
        assert_eq!(wanted(May::Pull)[0].dwWant, 0);
        assert!(wanted(May::Roll)[0].dwWant & one != 0 && wanted(May::Roll)[1].dwWant == 0);
        assert!(wanted(May::Two)[0].dwBlock & one != 0 && wanted(May::Two)[1].dwWant == ALL);
        assert!([May::Pull, May::Roll, May::Two].iter().all(|m| wanted(*m).iter().all(|g| g.dwWant & g.dwBlock == 0)));
    }
}
