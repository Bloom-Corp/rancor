//! Starting what somebody has typed, as the window behind Win+R does, with the same list of what was typed before.
use crate::files::Hit;
use crate::util::{expand, reg_set_text, reg_text};
use rancor_core::order::Order as _;
use rancor_core::run::{recent as in_order, remember as put, split, unfinished};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU";
const PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

/// With names filled in, and `~` for the folder of the user.
pub fn full(line: &str) -> String {
    let line = expand(line.trim());
    match line.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with('\\')) {
        Some(r) => std::env::var("USERPROFILE").unwrap_or_default() + r,
        None => line,
    }
}
/// The program that starts when this word is typed.
pub fn program(word: &str) -> Option<String> {
    if word.is_empty() || word.contains(['\\', '/', ':', '"', '*', '?']) {
        return None;
    }
    let mut b = [0u16; 1024];
    let n = unsafe { SearchPathW(None, &HSTRING::from(word), w!(".exe"), Some(&mut b), None) } as usize;
    if n > 0 && n < b.len() {
        let p = String::from_utf16_lossy(&b[..n]);
        // The folder we were started from is looked through too, and folders have names like programs.
        let kinds = ["exe", "com", "bat", "cmd", "msc", "cpl"];
        return Path::new(&p).extension().is_some_and(|e| kinds.contains(&e.to_string_lossy().to_lowercase().as_str())).then_some(p).filter(|p| Path::new(p).is_file());
    }
    let name = if word.contains('.') { word.to_string() } else { format!("{word}.exe") };
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &format!(r"{PATHS}\{name}"), "")).map(|p| p.trim_matches('"').to_string()).filter(|p| Path::new(p).is_file())
}
/// Does it have windows, or does it only write into a console and go?
pub fn windowed(path: &str) -> bool {
    use std::io::Read;
    let low = path.to_lowercase();
    if !low.ends_with(".exe") {
        return low.ends_with(".msc") || low.ends_with(".cpl");
    }
    let mut b = vec![];
    if std::fs::File::open(path).and_then(|f| f.take(1024).read_to_end(&mut b)).is_err() {
        return false;
    }
    let at = b.get(60..64).map_or(0, |v| u32::from_le_bytes(v.try_into().unwrap()) as usize);
    // The subsystem in the optional header; 2 is for programs with windows.
    b.get(at + 24 + 68).copied() == Some(2)
}
/// `Err(true)`: the user has thought better of it when Windows asked.
pub fn run(line: &str, admin: bool) -> std::result::Result<(), bool> {
    let line = full(line);
    let (what, args) = split(&line, |p| Path::new(p).exists());
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let (what, args, home) = (HSTRING::from(what), HSTRING::from(args), HSTRING::from(home));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: if admin { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(what.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(home.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut i) }.map_err(|e| e.code() == ERROR_CANCELLED.to_hresult())
}

fn one(c: char) -> Option<String> {
    reg_text(HKEY_CURRENT_USER, LIST, &c.to_string())
}
fn order() -> String {
    reg_text(HKEY_CURRENT_USER, LIST, "MRUList").unwrap_or_default()
}
/// What was started this way, the last first.
pub fn recent() -> Vec<String> {
    in_order(&order(), one)
}
pub fn remember(line: &str) {
    let (at, all) = put(&order(), one, line);
    if reg_set_text(HKEY_CURRENT_USER, LIST, &at.to_string(), &format!("{line}\\1")).is_ok() {
        let _ = reg_set_text(HKEY_CURRENT_USER, LIST, "MRUList", &all);
    }
}

/// Files and folders that begin the way this path ends.
pub fn complete(line: &str, max: usize) -> Vec<Hit> {
    let line = full(line);
    let Some((dir, start)) = unfinished(&line) else { return vec![] };
    let low = start.to_lowercase();
    let Ok(all) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<Hit> = all
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // What is hidden has to be asked for by its name.
            use std::os::windows::fs::MetadataExt;
            let hidden = || e.metadata().is_ok_and(|m| m.file_attributes() & 6 != 0);
            (name.to_lowercase().starts_with(&low) && (low.len() > 1 || !hidden())).then(|| Hit { folder: e.path().is_dir(), path: format!("{dir}{name}"), name })
        })
        .collect();
    v.order_key(|h| (!h.folder, h.name.to_lowercase()));
    v.truncate(max);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_are_found_by_name() {
        let is = |w: &str, end: &str| program(w).is_some_and(|p| p.to_lowercase().ends_with(end));
        assert!(is("cmd", r"system32\cmd.exe") && is("regedit", "regedit.exe") && is("devmgmt.msc", "devmgmt.msc"));
        assert!(windowed(&program("regedit").unwrap()) && !windowed(&program("cmd").unwrap()) && !windowed(&program("where").unwrap()));
        for w in ["zzqqx", "", "system32", r"..\cmd", "win.ini"] {
            assert_eq!(program(w), None, "{w}");
        }
    }
    #[test]
    fn a_path_is_finished() {
        let win = std::env::var("SystemRoot").unwrap();
        let v = complete(r"%SystemRoot%\Syst", 50);
        assert!(v.iter().any(|h| h.folder && h.path.eq_ignore_ascii_case(&format!(r"{win}\System32"))));
        assert!(complete("cmd", 9).is_empty() && complete(r"C:\not here\x", 9).is_empty());
        assert_eq!(full("~"), std::env::var("USERPROFILE").unwrap());
    }
    #[test]
    fn what_is_not_there_does_not_start() {
        assert_eq!(run("zzqqx-not-there", false), Err(false));
    }
}
