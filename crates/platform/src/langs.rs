//! The languages of the keyboard, for whoever has more than one.
use crate::util::{hwnd, id, reg_keys, reg_text, text};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Lang {
    /// What Windows calls the two of them together: the language and what is on the keys.
    pub id: isize,
    /// In its own language, and in two letters.
    pub name: String,
    pub short: String,
}

fn word(id: isize) -> u32 {
    id as u32 & 0xffff
}
fn say(id: isize) -> Option<(String, String)> {
    unsafe {
        let mut n = [0u16; 85];
        (LCIDToLocaleName(word(id), Some(&mut n), 0) > 0).then_some(())?;
        let get = |what: u32| {
            let mut b = [0u16; 80];
            (GetLocaleInfoEx(PCWSTR(n.as_ptr()), what, Some(&mut b)) > 0).then(|| text(&b))
        };
        // LOCALE_SNATIVELANGUAGENAME and LOCALE_SISO639LANGNAME
        Some((rancor_core::i18n::capital(&get(0x4)?), get(0x59)?.to_uppercase()))
    }
}
/// What is on the keys, for two that have the same language.
fn keys(id: isize) -> Option<String> {
    const ALL: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
    let high = (id as u32) >> 16;
    let own = if high & 0xf000 == 0xf000 {
        let n = high & 0xfff;
        reg_keys(HKEY_LOCAL_MACHINE, ALL).into_iter().find(|k| reg_text(HKEY_LOCAL_MACHINE, &format!(r"{ALL}\{k}"), "Layout Id").and_then(|t| u32::from_str_radix(&t, 16).ok()) == Some(n))?
    } else {
        format!("{high:08x}")
    };
    reg_text(HKEY_LOCAL_MACHINE, &format!(r"{ALL}\{own}"), "Layout Text")
}
/// All of them, in the order Windows has them.
pub fn all() -> Vec<Lang> {
    let mut b = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut b)) }.max(0) as usize;
    let mut v: Vec<Lang> = b[..n].iter().filter_map(|h| say(h.0 as isize).map(|(name, short)| Lang { id: h.0 as isize, name, short })).collect();
    let twice: Vec<bool> = v.iter().map(|a| v.iter().filter(|b| b.name == a.name).count() > 1).collect();
    for (l, _) in v.iter_mut().zip(twice).filter(|x| x.1) {
        l.name = keys(l.id).unwrap_or(std::mem::take(&mut l.name));
    }
    v
}
/// Can they be changed by us? Those with a window of their own for choosing signs are better left to Windows.
pub fn ours(all: &[Lang]) -> bool {
    // Chinese, Japanese, Korean.
    all.len() > 1 && !all.iter().any(|l| matches!(word(l.id) & 0x3ff, 0x04 | 0x11 | 0x12))
}
/// Whoever is being written to.
fn writing() -> isize {
    unsafe {
        let front = GetForegroundWindow();
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut i);
        id(if i.hwndFocus.is_invalid() { front } else { i.hwndFocus })
    }
}
/// The one in use where the user is writing; `None` if that cannot be told.
pub fn now() -> Option<isize> {
    let l = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(hwnd(writing()), None)) }.0 as isize;
    (l != 0).then_some(l)
}
/// Write in this one from now on.
pub fn set(l: &Lang) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(writing())), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(l.id));
    }
}
/// The next one after what is in use, or the one before.
pub fn next(all: &[Lang], now: Option<isize>, back: bool) -> Option<&Lang> {
    let i = all.iter().position(|l| Some(l.id) == now).unwrap_or(0) as isize;
    all.get((i + if back { -1 } else { 1 }).rem_euclid(all.len().max(1) as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_there_is() {
        let v = all();
        assert!(!v.is_empty() && v.iter().all(|l| !l.name.is_empty() && l.short.len() >= 2));
        assert_eq!(say(0x0415_0415), Some(("Polski".into(), "PL".into())));
        assert!(keys(0x0409_0409).is_some_and(|k| k.contains("US")));
    }
    #[test]
    fn round_and_round() {
        let l = |id: isize| Lang { id, name: String::new(), short: String::new() };
        let v = [l(0x409), l(0x415), l(0x407)];
        assert_eq!([(0x409, false), (0x407, false), (0x409, true)].map(|(n, b)| next(&v, Some(n), b).unwrap().id), [0x415, 0x409, 0x407]);
        assert!(next(&[], None, false).is_none());
        assert!(ours(&v) && !ours(&v[..1]) && !ours(&[l(0x409), l(0x411)]));
    }
}
