//! To another computer: copying whole folders without ever writing over anything, and what goes on a stick with
//! Microsoft's own setup.
use rancor_core::answer::{FILE, OURS};
use std::ffi::c_void;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::*;

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum {
    pub files: u64,
    pub bytes: u64,
    /// Those that were there already, and those that lie only in the cloud or could not be read.
    pub same: u64,
    pub left: u64,
    pub stopped: bool,
    /// There is not enough room; how much is missing.
    pub short: u64,
}

/// So that names longer than 260 letters work too.
fn long(p: &Path) -> HSTRING {
    let s = p.to_string_lossy();
    HSTRING::from(if let Some(net) = s.strip_prefix(r"\\") { format!(r"\\?\UNC\{net}") } else { format!(r"\\?\{s}") })
}
struct One {
    from: PathBuf,
    to: PathBuf,
    size: u64,
}
/// Everything below a folder. Links are not followed: they would lead out of it, or round in circles.
fn below(from: &Path, to: &Path, out: &mut Vec<One>, left: &mut u64, go_on: &dyn Fn() -> bool) {
    let Ok(all) = std::fs::read_dir(PathBuf::from(long(from).to_string())) else {
        *left += 1;
        return;
    };
    for e in all.flatten() {
        let Ok(m) = e.metadata() else {
            *left += 1;
            continue;
        };
        let name = e.file_name();
        let (f, t) = (from.join(&name), to.join(&name));
        let a = m.file_attributes();
        // Only a note about a file that lies in the cloud: reading it would fetch it.
        let cloud = a & (FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0) != 0;
        if m.is_dir() {
            if a & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 || cloud {
                if !go_on() {
                    return;
                }
                below(&f, &t, out, left, go_on);
            }
        } else if cloud {
            *left += 1;
        } else if m.is_file() && !["desktop.ini", "thumbs.db"].iter().any(|n| name.eq_ignore_ascii_case(n)) {
            out.push(One { from: f, to: t, size: m.len() });
        }
    }
}
/// Where it goes: `None` if the same file is there already, another name if a different one is.
fn free(o: &One) -> Option<PathBuf> {
    let there = |p: &Path| std::fs::metadata(PathBuf::from(long(p).to_string()));
    let when = std::fs::metadata(PathBuf::from(long(&o.from).to_string())).ok()?.last_write_time();
    let same = |m: &std::fs::Metadata| m.is_file() && m.len() == o.size && m.last_write_time().abs_diff(when) <= 20_000_000;
    let stem = o.to.file_stem()?.to_string_lossy().into_owned();
    let end = o.to.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    let mut p = o.to.clone();
    for n in 2..1000 {
        match there(&p) {
            Err(_) => return Some(p),
            Ok(m) if same(&m) => return None,
            Ok(_) => p = o.to.with_file_name(format!("{stem} ({n}){end}")),
        }
    }
    None
}
struct Way<'a> {
    done: u64,
    all: u64,
    step: &'a dyn Fn(f32) -> bool,
}
unsafe extern "system" fn told(_: i64, now: i64, _: i64, _: i64, _: u32, _: LPPROGRESS_ROUTINE_CALLBACK_REASON, _: HANDLE, _: HANDLE, w: *const c_void) -> COPYPROGRESSROUTINE_PROGRESS {
    let w = unsafe { &*(w as *const Way) };
    if (w.step)(((w.done + now as u64) as f32 / w.all.max(1) as f32).min(1.0)) {
        PROGRESS_CONTINUE
    } else {
        PROGRESS_CANCEL
    }
}
/// Copy folders into others. `step` hears how much is done, 0–1, and says whether to go on.
pub fn copy(pairs: &[(PathBuf, PathBuf)], step: &dyn Fn(f32) -> bool) -> Sum {
    let (mut all, mut s) = (vec![], Sum::default());
    for (from, to) in pairs {
        below(from, to, &mut all, &mut s.left, &|| step(0.0));
    }
    if !step(0.0) {
        s.stopped = true;
        return s;
    }
    let mut w = Way { done: 0, all: 0, step };
    let mut go = vec![];
    for o in all {
        match free(&o) {
            Some(p) => {
                w.all += o.size;
                go.push(One { to: p, ..o });
            }
            None => s.same += 1,
        }
    }
    if let Some(room) = pairs.first().and_then(|p| crate::folder::free(&near(&p.1).to_string_lossy())) {
        // Some more, so that the disk is not full to the last byte.
        let wanted = w.all + 200 * 1024 * 1024;
        if room < wanted && !go.is_empty() {
            s.short = wanted - room;
            return s;
        }
    }
    for o in go {
        if let Some(d) = o.to.parent() {
            let _ = std::fs::create_dir_all(PathBuf::from(long(d).to_string()));
        }
        let r = unsafe { CopyFileExW(&long(&o.from), &long(&o.to), Some(told), Some(&w as *const _ as _), None, COPY_FILE_FAIL_IF_EXISTS) };
        w.done += o.size;
        if r.is_ok() {
            s.files += 1;
            s.bytes += o.size;
        } else {
            s.left += 1;
        }
        if !step((w.done as f32 / w.all.max(1) as f32).min(1.0)) {
            s.stopped = true;
            return s;
        }
    }
    s
}
/// The part of a path that is there.
fn near(p: &Path) -> &Path {
    p.ancestors().find(|a| a.is_dir()).unwrap_or(p)
}

/// A stick with the setup of Windows on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stick {
    pub letter: char,
    pub label: String,
    /// Rancor is on it.
    pub ours: bool,
    /// Somebody else has put answers on it, and those stay.
    pub taken: bool,
}
fn root(letter: char) -> PathBuf {
    PathBuf::from(format!("{letter}:\\"))
}
/// Is there Microsoft's setup in this folder?
fn setup(at: &Path) -> bool {
    at.join(r"sources\boot.wim").is_file() && ["install.wim", "install.esd", "install.swm"].iter().any(|f| at.join("sources").join(f).is_file())
}
fn answers(at: &Path) -> (bool, bool) {
    let t = std::fs::read_to_string(at.join(FILE));
    let there = at.join(FILE).exists();
    let ours = t.is_ok_and(|t| t.contains("Made by Rancor"));
    (ours, there && !ours)
}
pub fn sticks() -> Vec<Stick> {
    crate::drives::all()
        .into_iter()
        .filter(|d| d.1 && setup(&root(d.0.letter)))
        .map(|(d, _)| {
            let (ours, taken) = answers(&root(d.letter));
            Stick { letter: d.letter, label: d.label, ours, taken }
        })
        .collect()
}
/// Put Rancor and the answers on it. Nothing that was there is changed.
pub fn put_on(letter: char, answer: &str) -> std::result::Result<(), String> {
    put_in(&root(letter), answer)
}
fn put_in(at: &Path, answer: &str) -> std::result::Result<(), String> {
    if !setup(at) || answers(at).1 {
        return Err(String::new());
    }
    let wrong = |e: std::io::Error| e.to_string();
    let exe = std::env::current_exe().map_err(wrong)?;
    std::fs::create_dir_all(at.join(OURS)).map_err(wrong)?;
    std::fs::copy(exe, at.join(OURS).join("rancor.exe")).map_err(wrong)?;
    std::fs::write(at.join(FILE), answer).map_err(wrong)
}
/// The stick is as Microsoft made it again.
pub fn take_off(letter: char) {
    take_out(&root(letter));
}
fn take_out(at: &Path) {
    if answers(at).0 {
        let _ = std::fs::remove_file(at.join(FILE));
        let _ = std::fs::remove_file(at.join(OURS).join("rancor.exe"));
        // Only if nothing else is in there.
        let _ = std::fs::remove_dir(at.join(OURS));
    }
}
/// A box from another computer on one of the disks, as the first start on a new one looks for it.
pub fn find_box() -> Option<PathBuf> {
    use rancor_core::answer::{BOX, LIST};
    crate::drives::all().into_iter().map(|d| root(d.0.letter).join(BOX)).find(|p| p.join(LIST).is_file())
}
/// The language and the time zone of this computer, for the new one.
pub fn here(quiet: bool) -> rancor_core::answer::Stick {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
    let mut b = [0u16; 85];
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    unsafe {
        GetUserDefaultLocaleName(&mut b);
        GetDynamicTimeZoneInformation(&mut z);
    }
    rancor_core::answer::Stick { language: crate::util::text(&b), zone: crate::util::text(&z.TimeZoneKeyName), quiet }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rancor-move-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn write(p: PathBuf, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }
    #[test]
    fn nothing_is_written_over() {
        let d = place("copy");
        let (a, b) = (d.join("a"), d.join("b"));
        write(a.join("one.txt"), "one");
        write(a.join("deep").join("ż ó.txt"), "two");
        write(a.join("desktop.ini"), "x");
        write(b.join("one.txt"), "mine");
        let pairs = [(a.clone(), b.clone())];
        let s = copy(&pairs, &|_| true);
        assert_eq!((s.files, s.same, s.left, s.stopped), (2, 0, 0, false));
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!((read(b.join("one.txt")), read(b.join("one (2).txt")), read(b.join("deep").join("ż ó.txt"))), ("mine".into(), "one".into(), "two".into()));
        assert!(!b.join("desktop.ini").exists());
        // Once more: everything is there already.
        let s = copy(&pairs, &|_| true);
        assert_eq!((s.files, s.same), (0, 2));
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn it_can_be_stopped() {
        let d = place("stop");
        for i in 0..5 {
            write(d.join("a").join(format!("{i}.txt")), "x");
        }
        let s = copy(&[(d.join("a"), d.join("b"))], &|v| v < 0.5);
        assert!(s.stopped && s.files < 5);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_very_long_name() {
        let d = place("long");
        let mut p = d.join("a");
        for _ in 0..6 {
            p = p.join("x".repeat(60));
        }
        std::fs::create_dir_all(PathBuf::from(long(&p).to_string())).unwrap();
        std::fs::write(PathBuf::from(long(&p.join("f.txt")).to_string()), "x").unwrap();
        assert_eq!(copy(&[(d.join("a"), d.join("b"))], &|_| true).files, 1);
        let _ = std::fs::remove_dir_all(PathBuf::from(long(&d).to_string()));
    }
    #[test]
    fn a_stick() {
        let d = place("stick");
        assert!(put_in(&d, "x").is_err());
        write(d.join(r"sources\boot.wim"), "");
        write(d.join(r"sources\install.esd"), "");
        let answer = rancor_core::answer::xml(&here(true));
        assert!(answer.contains("UserLocale") && answer.contains("TimeZone"));
        // Windows can read it.
        let x = windows::Data::Xml::Dom::XmlDocument::new().unwrap();
        x.LoadXml(&windows::core::HSTRING::from(&answer[answer.find("<!--").unwrap()..])).unwrap();
        assert_eq!(x.GetElementsByTagName(windows::core::h!("CommandLine")).unwrap().Length().unwrap(), 2);
        put_in(&d, &answer).unwrap();
        assert_eq!(answers(&d), (true, false));
        assert!(d.join(OURS).join("rancor.exe").exists());
        take_out(&d);
        assert!(!d.join(FILE).exists() && !d.join(OURS).exists() && setup(&d));
        // The answers of somebody else stay.
        write(d.join(FILE), "<unattend/>");
        assert!(put_in(&d, &answer).is_err());
        take_out(&d);
        assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), "<unattend/>");
        let _ = std::fs::remove_dir_all(d);
    }
}
