//! What makes a computer easier to see, hear and use.
use crate::util::*;
use std::ffi::c_void;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ease {
    /// How large text is, in percent, 100–225.
    pub text: u32,
    /// The pointer, 1–15, and how wide the line is where one types, 1–20.
    pub pointer: u32,
    pub caret: u32,
    /// The bars at the side of a page are always there.
    pub bars: bool,
    pub transparency: bool,
    pub animations: bool,
    /// The screen flashes when there is a sound.
    pub flash: bool,
    /// So many seconds a message stays.
    pub messages: u32,
    /// Keys one after the other instead of together; short presses are nothing; a sound with Caps Lock.
    pub sticky: bool,
    pub filter: bool,
    pub beeps: bool,
    /// Pressing Shift five times and the like asks for these.
    pub shortcuts: bool,
    pub underline: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    Text(u32),
    Pointer(u32),
    Caret(u32),
    Bars(bool),
    Flash(bool),
    Messages(u32),
    Sticky(bool),
    Filter(bool),
    Beeps(bool),
    Shortcuts(bool),
    Underline(bool),
    /// One of the helpers of Windows.
    Start(Tool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Magnifier,
    Narrator,
    Captions,
    Keyboard,
    Voice,
}
const OURS: &str = r"Software\Microsoft\Accessibility";
const SAVE: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(3);

fn get<T>(what: SYSTEM_PARAMETERS_INFO_ACTION, mut v: T) -> T {
    unsafe {
        let _ = SystemParametersInfoW(what, size_of::<T>() as u32, Some(&mut v as *mut T as *mut c_void), Default::default());
    }
    v
}
fn put<T>(what: SYSTEM_PARAMETERS_INFO_ACTION, mut v: T) -> bool {
    unsafe { SystemParametersInfoW(what, size_of::<T>() as u32, Some(&mut v as *mut T as *mut c_void), SAVE).is_ok() }
}
/// Those that take the value itself where others take an address.
fn plain(what: SYSTEM_PARAMETERS_INFO_ACTION, v: u32) -> bool {
    unsafe { SystemParametersInfoW(what, 0, Some(v as usize as *mut c_void), SAVE).is_ok() }
}
fn sticky() -> STICKYKEYS {
    get(SPI_GETSTICKYKEYS, STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() })
}
fn filter() -> FILTERKEYS {
    get(SPI_GETFILTERKEYS, FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, ..Default::default() })
}
fn beeps() -> TOGGLEKEYS {
    get(SPI_GETTOGGLEKEYS, TOGGLEKEYS { cbSize: size_of::<TOGGLEKEYS>() as u32, ..Default::default() })
}
fn sentry() -> SOUNDSENTRYW {
    get(SPI_GETSOUNDSENTRY, SOUNDSENTRYW { cbSize: size_of::<SOUNDSENTRYW>() as u32, ..Default::default() })
}
/// The number behind each size of the pointer.
fn pointer_px(n: u32) -> u32 {
    32 + (n.clamp(1, 15) - 1) * 16
}
pub fn look() -> Ease {
    Ease {
        text: reg_u32(HKEY_CURRENT_USER, OURS, "TextScaleFactor").unwrap_or(100).clamp(100, 225),
        pointer: reg_u32(HKEY_CURRENT_USER, OURS, "CursorSize").unwrap_or(1).clamp(1, 15),
        caret: get(SPI_GETCARETWIDTH, 1u32).clamp(1, 20),
        bars: reg_u32(HKEY_CURRENT_USER, r"Control Panel\Accessibility", "DynamicScrollbars") == Some(0),
        transparency: reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency") != Some(0),
        animations: get(SPI_GETCLIENTAREAANIMATION, 1i32) != 0,
        flash: sentry().dwFlags.0 & 1 != 0,
        messages: get(SPI_GETMESSAGEDURATION, 5u32),
        sticky: sticky().dwFlags.0 & 1 != 0,
        filter: filter().dwFlags & 1 != 0,
        beeps: beeps().dwFlags & 1 != 0,
        shortcuts: (sticky().dwFlags.0 | filter().dwFlags | beeps().dwFlags) & 4 != 0,
        underline: get(SPI_GETKEYBOARDCUES, 0i32) != 0,
    }
}
fn bit(v: u32, bit: u32, on: bool) -> u32 {
    if on {
        v | bit
    } else {
        v & !bit
    }
}
pub fn change(d: &Do) -> bool {
    match d {
        Do::Text(n) => {
            let ok = reg_set_u32(HKEY_CURRENT_USER, OURS, "TextScaleFactor", (*n).clamp(100, 225)).is_ok();
            crate::system::tell("WindowMetrics");
            ok
        }
        Do::Pointer(n) => {
            let px = pointer_px(*n);
            let ok = reg_set_u32(HKEY_CURRENT_USER, OURS, "CursorSize", (*n).clamp(1, 15)).is_ok() && reg_set_u32(HKEY_CURRENT_USER, r"Control Panel\Cursors", "CursorBaseSize", px).is_ok();
            // Not written down anywhere, but what the settings of Windows send to make it so at once.
            ok && plain(SYSTEM_PARAMETERS_INFO_ACTION(0x2029), px)
        }
        Do::Caret(n) => plain(SPI_SETCARETWIDTH, (*n).clamp(1, 20)),
        Do::Bars(on) => {
            let ok = reg_set_u32(HKEY_CURRENT_USER, r"Control Panel\Accessibility", "DynamicScrollbars", !*on as u32).is_ok();
            crate::system::tell("Accessibility");
            ok
        }
        Do::Flash(on) => {
            let mut s = sentry();
            s.dwFlags = SOUNDSENTRY_FLAGS(bit(s.dwFlags.0, 1, *on));
            // The whole screen, not only a title.
            s.iWindowsEffect = SSWF_DISPLAY;
            put(SPI_SETSOUNDSENTRY, s)
        }
        Do::Messages(n) => plain(SPI_SETMESSAGEDURATION, (*n).clamp(5, 300)),
        Do::Sticky(on) => {
            let mut s = sticky();
            s.dwFlags = STICKYKEYS_FLAGS(bit(s.dwFlags.0, 1, *on));
            put(SPI_SETSTICKYKEYS, s)
        }
        Do::Filter(on) => {
            let mut s = filter();
            s.dwFlags = bit(s.dwFlags, 1, *on);
            put(SPI_SETFILTERKEYS, s)
        }
        Do::Beeps(on) => {
            let mut s = beeps();
            s.dwFlags = bit(s.dwFlags, 1, *on);
            put(SPI_SETTOGGLEKEYS, s)
        }
        Do::Shortcuts(on) => {
            let (mut s, mut f, mut b) = (sticky(), filter(), beeps());
            s.dwFlags = STICKYKEYS_FLAGS(bit(s.dwFlags.0, 4, *on));
            f.dwFlags = bit(f.dwFlags, 4, *on);
            b.dwFlags = bit(b.dwFlags, 4, *on);
            put(SPI_SETSTICKYKEYS, s) & put(SPI_SETFILTERKEYS, f) & put(SPI_SETTOGGLEKEYS, b)
        }
        Do::Underline(on) => plain(SPI_SETKEYBOARDCUES, *on as u32),
        Do::Start(t) => run(
            match t {
                Tool::Magnifier => "magnify.exe",
                Tool::Narrator => "narrator.exe",
                Tool::Captions => "livecaptions.exe",
                Tool::Keyboard => "osk.exe",
                Tool::Voice => "voiceaccess.exe",
            },
            "",
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_there_is_makes_sense() {
        let e = super::look();
        assert!((100..=225).contains(&e.text) && (1..=15).contains(&e.pointer) && e.messages >= 5, "{e:?}");
        assert_eq!((super::pointer_px(1), super::pointer_px(15)), (32, 256));
        assert_eq!((super::bit(4, 1, true), super::bit(5, 1, false)), (5, 4));
    }
}
