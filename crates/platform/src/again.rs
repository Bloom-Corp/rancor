//! Opening again what was open before Windows ended: noting it while it is there, and starting it later.
use crate::util::{hwnd, reg_delete, reg_set_u32, reg_u32};
use crate::{arrange, chosen, wins};
use rancor_core::again::{arguments, worth, Open, Start};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Recovery::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Which sign-in this is, and when Windows was started.
pub fn session() -> (u64, i64) {
    let read = || unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t)?;
        let (mut s, mut n) = (TOKEN_STATISTICS::default(), 0);
        let r = GetTokenInformation(t, TokenStatistics, Some(&mut s as *mut _ as _), size_of::<TOKEN_STATISTICS>() as u32, &mut n);
        let _ = CloseHandle(t);
        r.map(|_| (s.AuthenticationId.HighPart as u64) << 32 | s.AuthenticationId.LowPart as u64)
    };
    let up = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    (read().unwrap_or(0), crate::util::now() - up as i64)
}

const PLACE: PCWSTR = w!("RancorPlace");
/// Our own windows say which folder they show. Others can read it without asking them.
pub fn show_place(h: isize, dir: &str) {
    unsafe {
        let old = RemovePropW(hwnd(h), PLACE).map_or(0, |a| a.0 as usize as u16);
        if old != 0 {
            GlobalDeleteAtom(old);
        }
        // Longer ones do not fit into the list Windows keeps.
        if !dir.is_empty() && dir.encode_utf16().count() < 255 {
            let a = GlobalAddAtomW(&HSTRING::from(dir));
            if a != 0 {
                let _ = SetPropW(hwnd(h), PLACE, Some(HANDLE(a as usize as _)));
            }
        }
    }
}
pub fn place(h: isize) -> Option<String> {
    unsafe {
        let a = GetPropW(hwnd(h), PLACE).0 as usize as u16;
        let mut b = [0u16; 256];
        let n = if a == 0 { 0 } else { GlobalGetAtomNameW(a, &mut b) };
        (n > 0).then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// What a program has told Windows it wants to be started with after a restart.
fn wish(pid: u32, exe: &str) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) else { return String::new() };
        let (mut b, mut n, mut f) = (vec![0u16; 2048], 2048u32, REGISTER_APPLICATION_RESTART_FLAGS::default());
        let ok = GetApplicationRestartSettings(p, Some(PWSTR(b.as_mut_ptr())), &mut n, Some(&mut f.0)).is_ok();
        let _ = CloseHandle(p);
        if !ok || f.contains(RESTART_NO_REBOOT) {
            return String::new();
        }
        arguments(&crate::util::text(&b), exe)
    }
}

/// A window as the shell knows it: itself, the id of its app, its program, its process.
pub struct Seen {
    pub win: isize,
    pub app: String,
    pub exe: String,
    pub pid: u32,
    pub away: bool,
}
/// Write down what is open. Asks Explorer, so it wants `util::thread_alone`.
pub fn note(all: &[Seen]) -> Vec<Open> {
    let packaged = |e: &str| e.to_lowercase().contains("\\windowsapps\\");
    all.iter()
        .filter(|w| w.exe.is_empty() || worth(&w.exe))
        // One that runs as administrator would ask before it starts.
        .filter(|w| !wins::elevated(w.pid))
        .filter_map(|w| {
            let place = place(w.win).or_else(|| chosen::explorer(w.win).then(|| chosen::folder(w.win)).flatten()).unwrap_or_default();
            let args = if packaged(&w.exe) { String::new() } else { wish(w.pid, &w.exe) };
            Some(Open { seat: arrange::seat(w.win, &w.app)?, exe: w.exe.clone(), args, place, away: w.away })
        })
        .collect()
}
/// Start one of them. Folders of ours are for whoever calls.
pub fn start(s: &Start) -> bool {
    match s {
        Start::App(id) => crate::apps::launch(id, false),
        Start::Program(exe, args) => std::path::Path::new(exe).is_file() && crate::util::run(exe, args, false),
        Start::Folder(p, _) => std::path::Path::new(p).is_dir() && crate::util::open(p),
    }
}

/// Programs that start with Windows have to wait for some seconds after the sign-in. Without that they come at once.
const SERIAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
const DELAY: [&str; 2] = ["StartupDelayInMSec", "WaitForIdleState"];
fn before() -> std::path::PathBuf {
    crate::util::data_dir().join("delay.txt")
}
pub fn at_once(on: bool) {
    let note = before();
    if on == note.exists() {
        return;
    }
    if on {
        let old = DELAY.map(|n| reg_u32(HKEY_CURRENT_USER, SERIAL, n).map_or("-".into(), |v| v.to_string())).join(" ");
        if rancor_core::store::write_atomic(&note, old.as_bytes()).is_ok() {
            for n in DELAY {
                let _ = reg_set_u32(HKEY_CURRENT_USER, SERIAL, n, 0);
            }
        }
    } else {
        let old = std::fs::read_to_string(&note).unwrap_or_default();
        for (n, v) in DELAY.iter().zip(old.split(' ').chain(["-", "-"])) {
            match v.trim().parse() {
                Ok(v) => _ = reg_set_u32(HKEY_CURRENT_USER, SERIAL, n, v),
                Err(_) => reg_delete(HKEY_CURRENT_USER, SERIAL, n),
            }
        }
        let _ = std::fs::remove_file(note);
    }
}
/// Is Windows on its way out?
pub fn ending() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}
/// Windows tells us before the others that it ends, so that everything is still open.
pub fn hear_first() {
    let _ = unsafe { SetProcessShutdownParameters(0x3FF, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_session() {
        let (a, b) = (session(), session());
        assert!(a.0 != 0 && a.0 == b.0 && (a.1 - b.1).abs() < 3);
        assert!(!ending());
    }
    #[test]
    fn a_window_says_its_folder() {
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("Static"), None, Default::default(), 0, 0, 10, 10, Some(HWND_MESSAGE), None, None, None).unwrap();
            let id = crate::util::id(h);
            assert_eq!(place(id), None);
            show_place(id, r"C:\Zdjęcia");
            assert_eq!(place(id).as_deref(), Some(r"C:\Zdjęcia"));
            show_place(id, &"x".repeat(400));
            assert_eq!(place(id), None);
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn what_a_program_wishes() {
        unsafe {
            RegisterApplicationRestart(w!("--again 1"), REGISTER_APPLICATION_RESTART_FLAGS(0)).unwrap();
            assert_eq!(wish(std::process::id(), "x"), "--again 1");
            RegisterApplicationRestart(w!("--again 1"), RESTART_NO_REBOOT).unwrap();
            assert_eq!(wish(std::process::id(), "x"), "");
            let _ = UnregisterApplicationRestart();
        }
    }
}
