//! Small helpers shared by the other modules.
use rancor_core::color::Stark;
use rancor_core::order::Order as _;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
pub fn id(h: HWND) -> isize {
    h.0 as isize
}
/// Text of a fixed-size, zero-terminated buffer.
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}
/// Take over a string allocated by COM.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// `%LOCALAPPDATA%\Rancor`, or `RANCOR_HOME` for tests and portable use.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("RANCOR_HOME") {
        return p.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(rancor_core::APP)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// The same in milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
const EPOCH: i64 = 11_644_473_600;
/// Seconds of local time for a moment in UTC, daylight saving included.
pub fn to_local(utc: i64) -> i64 {
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if FileTimeToSystemTime(&ft, &mut s).is_err() || SystemTimeToTzSpecificLocalTime(None, &s, &mut l).is_err() || SystemTimeToFileTime(&l, &mut out).is_err() {
            return utc;
        }
        ((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
    }
}
pub fn local_now() -> i64 {
    to_local(now())
}

pub fn reg_u32(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn reg_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some(v)
    }
}
/// The names of the keys under a key.
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No key has a longer name.
            let (mut b, mut n) = ([0u16; 256], 256);
            while RegEnumKeyExW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 256;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
/// The names of the values in a key.
pub fn reg_values(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            let (mut b, mut n) = (vec![0u16; 1024], 1024);
            while RegEnumValueW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 1024;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
pub fn reg_set_bytes(root: HKEY, path: &str, name: &str, value: &[u8]) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_BINARY.0, Some(value.as_ptr() as _), value.len() as u32).ok() }
}
/// With what stands for `%NAMES%` in it.
pub fn expand(s: &str) -> String {
    let mut b = vec![0u16; 4096];
    let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut b)) } as usize;
    if n == 0 || n > b.len() {
        s.into()
    } else {
        text(&b[..n])
    }
}
pub fn reg_text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let b = reg_bytes(root, path, name)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}
pub fn reg_set_text(root: HKEY, path: &str, name: &str, value: &str) -> Result<()> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() }
}
pub fn reg_set_u32(root: HKEY, path: &str, name: &str, value: u32) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const _ as _), 4).ok() }
}
pub fn reg_delete(root: HKEY, path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name));
    }
}

/// Removes a key and everything in it.
pub fn reg_delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
    }
}
/// The old eight-letter form of a path, which has no spaces; the path itself where there is none.
pub fn short_path(p: &std::path::Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    let long = p.to_string_lossy();
    if n == 0 || n >= b.len() || !long.contains(' ') {
        long.into_owned()
    } else {
        text(&b[..n])
    }
}

/// Choices the user made in Windows that the shell follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub dark: bool,
    pub transparency: bool,
    pub animations: bool,
    pub h24: bool,
    pub polish: bool,
    /// A contrast theme is on.
    pub stark: Option<Stark>,
}
fn stark() -> Option<Stark> {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    // To try it without changing anything in Windows: the colours of its themes "Night sky" and "Desert".
    if let Some(v) = std::env::var_os("RANCOR_TEST").and(std::env::var_os("RANCOR_CONTRAST")) {
        return Some(match v == "light" {
            true => Stark { back: 0xfffaef, text: 0x3d3d3d, mark: 0x903909, on_mark: 0xfff5e3, off: 0x676767 },
            false => Stark { back: 0x000000, text: 0xffffff, mark: 0xd6b4fd, on_mark: 0x2b2b2b, off: 0xa6a6a6 },
        });
    }
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as _), Default::default()) }.ok()?;
    // Windows has them the other way round: blue, green, red.
    let c = |n| (unsafe { GetSysColor(n) }).swap_bytes() >> 8;
    h.dwFlags.contains(HCF_HIGHCONTRASTON).then(|| Stark { back: c(COLOR_WINDOW), text: c(COLOR_WINDOWTEXT), mark: c(COLOR_HIGHLIGHT), on_mark: c(COLOR_HIGHLIGHTTEXT), off: c(COLOR_GRAYTEXT) })
}
/// The language Windows speaks, in two letters.
pub fn tongue() -> String {
    let mut lang = [0u16; 85];
    unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut lang) };
    let t = text(&lang).split('-').next().unwrap_or("").to_lowercase();
    if t.is_empty() {
        "en".into()
    } else {
        t
    }
}
pub fn system_look() -> SystemLook {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    unsafe {
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut _ as _), Default::default());
        let mut lang = [0u16; 85];
        windows::Win32::Globalization::GetUserDefaultLocaleName(&mut lang);
        let h24 = reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sShortTime").is_none_or(|f| f.contains('H'));
        let stark = stark();
        SystemLook {
            stark,
            dark: reg_u32(HKEY_CURRENT_USER, P, "SystemUsesLightTheme") != Some(1),
            transparency: stark.is_none() && reg_u32(HKEY_CURRENT_USER, P, "EnableTransparency") != Some(0),
            animations: anim.as_bool(),
            h24,
            polish: windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x15 || text(&lang).starts_with("pl"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: isize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = i.monitorInfo.rcMonitor;
                out.push(Monitor {
                    id: m.0 as isize,
                    name: text(&i.szDevice),
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    scale: dx as f32 / 96.0,
                    primary: i.monitorInfo.dwFlags & 1 != 0,
                });
            }
            true.into()
        }
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.order_key(|m| (!m.primary, m.x, m.y));
    v
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// Put the pointer there.
pub fn point((x, y): (i32, i32)) {
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}
/// A console in this folder.
pub fn terminal(dir: &str) {
    let d = dir.trim_end_matches('\\').to_string();
    thread("open", move || {
        if !run("wt.exe", &format!("-d \"{d}\\.\""), false) {
            run("powershell.exe", &format!("-NoExit -Command \"Set-Location -LiteralPath '{}\\'\"", d.replace('\'', "''")), false);
        }
    });
}
/// Whether a key was pressed since this was last asked, whoever has the keyboard.
pub fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) != 0 }
}
/// Is it down at this moment?
pub fn holds(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
/// Text in the old code of this computer's language.
pub fn old_text(b: &[u8]) -> String {
    use windows::Win32::Globalization::*;
    if b.is_empty() {
        return String::new();
    }
    unsafe {
        let mut v = vec![0u16; MultiByteToWideChar(CP_ACP, Default::default(), b, None) as usize];
        MultiByteToWideChar(CP_ACP, Default::default(), b, Some(&mut v));
        String::from_utf16_lossy(&v)
    }
}
/// The other way round. `None`: it has no sign for one of the letters.
pub fn to_old(s: &str) -> Option<Vec<u8>> {
    use windows::Win32::Globalization::*;
    if s.is_empty() {
        return Some(vec![]);
    }
    unsafe {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut v = vec![0u8; WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, None, None, None) as usize];
        let mut lost = BOOL(0);
        WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, Some(&mut v), None, Some(&mut lost));
        (!lost.as_bool()).then_some(v)
    }
}
/// Write a file so that the old one is whole until the new one is, and who may read it stays as it was.
pub fn write_over(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
    let beside = path.with_file_name(format!("~{}.{}.tmp", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let whole = path.exists()
        && std::fs::File::create(&beside).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all())).is_ok()
        && unsafe { ReplaceFileW(&HSTRING::from(path), &HSTRING::from(beside.as_path()), None, REPLACE_FILE_FLAGS(0), None, None) }.is_ok();
    if whole {
        return Ok(());
    }
    let _ = std::fs::remove_file(&beside);
    // A new file, or a place where only this very file may be written.
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}
pub fn monitor_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// The screen that has most of this window.
pub fn monitor_of(h: isize) -> isize {
    unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST).0 as isize }
}
/// Does a program here open links that start like this?
pub fn has_scheme(name: &str) -> bool {
    use windows::Win32::System::Registry::HKEY_CLASSES_ROOT;
    reg_text(HKEY_CLASSES_ROOT, name, "URL Protocol").is_some()
}
/// Open anything the shell can open: a path, a link, `ms-settings:` pages.
pub fn open(target: &str) -> bool {
    run(target, "", false)
}
pub fn run(target: &str, args: &str, admin: bool) -> bool {
    let dir = std::path::Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    unsafe {
        let r = ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}
/// Open a file with the program that changes such files.
pub fn edit(path: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("edit"), &HSTRING::from(path), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Is there anything in the recycle bin? May take a while with many disks.
pub fn bin_full() -> bool {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut i) }.is_ok() && i.i64NumItems > 0
}
/// Delete what is in it for good. Whoever calls this has asked already.
pub fn empty_bin() {
    let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
}
/// The same after Windows has asked, over `win`.
pub fn ask_empty_bin(win: isize) {
    let _ = unsafe { SHEmptyRecycleBinW(Some(hwnd(win)), PCWSTR::null(), SHERB_NOSOUND) };
}
/// Where a path leads once short names, links and other spellings are gone. `last`: also when the last part of it is a link;
/// otherwise that one stays what it is, so that it can be moved without what it points to.
pub fn real(p: &str, last: bool) -> String {
    let path = std::path::Path::new(p);
    if !last {
        return match (path.parent(), path.file_name()) {
            (Some(d), Some(f)) => {
                let d = real(&d.to_string_lossy(), true);
                // A short name of its own is spelled out as well.
                let f =
                    std::fs::canonicalize(path).ok().filter(|_| !path.is_symlink() && f.to_string_lossy().contains('~')).and_then(|c| Some(c.file_name()?.to_os_string())).unwrap_or(f.to_os_string());
                format!("{}\\{}", d.trim_end_matches('\\'), f.to_string_lossy())
            }
            _ => p.into(),
        };
    }
    // What is not there yet hangs on something that is.
    for (i, a) in path.ancestors().enumerate() {
        let Ok(c) = std::fs::canonicalize(a) else { continue };
        let c = c.to_string_lossy().into_owned();
        let Some(c) = c.strip_prefix(r"\\?\").filter(|c| !c.starts_with("UNC\\")) else { return p.into() };
        let mut rest: Vec<String> = path.ancestors().take(i).filter_map(|x| Some(x.file_name()?.to_string_lossy().into_owned())).collect();
        rest.reverse();
        return std::iter::once(c.trim_end_matches('\\').to_string()).chain(rest).collect::<Vec<_>>().join("\\") + if i == 0 && c.ends_with('\\') { "\\" } else { "" };
    }
    p.into()
}

/// Show a file selected in its folder.
pub fn reveal(path: &str) {
    run("explorer.exe", &format!("/select,\"{path}\""), false);
}

/// Ask Windows for the right to bring a window forward. It is granted to whoever sent the last input.
pub fn earn_foreground() {
    unsafe {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
    }
}

pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        f();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

/// This thread steps back for everything else.
pub fn gently() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}
/// Like `thread`, for what must be alone in its place: dialogs, and what Explorer says about its windows. Elsewhere they
/// answer with nothing at all.
pub fn thread_alone(name: &str, f: impl FnOnce() + Send + 'static) {
    thread(name, move || unsafe {
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        f();
    });
}

/// The same for work with files that the shell does. It can be waited for.
pub fn shell_thread(name: &str, f: impl FnOnce() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
    let run = move || unsafe {
        let ole = windows::Win32::System::Ole::OleInitialize(None);
        f();
        if ole.is_ok() {
            windows::Win32::System::Ole::OleUninitialize();
        }
    };
    std::thread::Builder::new().name(name.into()).spawn(run).ok()
}
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// SHA-256 in small hexadecimal letters; empty if Windows cannot say.
pub fn sha256(b: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut sum = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut sum) }.is_ok();
    sum.iter().filter(|_| ok).map(|b| format!("{b:02x}")).collect()
}
/// Locked so that only this account on this computer can open it again.
pub fn sealed(b: &[u8]) -> Option<Vec<u8>> {
    dpapi(b, true)
}
pub fn opened(b: &[u8]) -> Option<Vec<u8>> {
    dpapi(b, false)
}
fn dpapi(b: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    unsafe {
        let from = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
        let mut to = CRYPT_INTEGER_BLOB::default();
        if lock {
            CryptProtectData(&from, w!("Rancor"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        }
        let v = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData as _)));
        Some(v)
    }
}
pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Seconds since the last key press or mouse move.
pub fn idle_seconds() -> u32 {
    idle_ms() / 1000
}
pub fn idle_ms() -> u32 {
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime)
    }
}

pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) && n > 0 {
            return text(&b);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

pub mod session {
    //! Lock, sleep, sign out, restart, shut down.
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Power::*;
    use windows::Win32::System::Shutdown::*;
    use windows::Win32::System::Threading::*;

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }
    pub fn sign_out() {
        unsafe {
            let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    fn allow() -> Result<()> {
        unsafe {
            let mut t = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
            let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid)?;
            p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let r = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
            let _ = CloseHandle(t);
            r
        }
    }
    pub fn sleep() {
        let _ = allow();
        std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) });
    }
    pub fn restart() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    pub fn shut_down() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

/// Hand memory that was freed, but kept at hand by the heaps, back to the system.
pub fn give_back() {
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemServices::*;
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_place_has_one_name() {
        let d = std::env::temp_dir().join(format!("rancor real {}", std::process::id()));
        std::fs::create_dir_all(d.join("Some Long Folder")).unwrap();
        let d = std::path::PathBuf::from(super::real(&d.to_string_lossy(), true));
        let s = |p: &str| d.join(p).to_string_lossy().into_owned();
        std::fs::write(s("Some Long Folder\\a.txt"), "a").unwrap();
        assert_eq!(super::real(&s("some long folder\\A.TXT"), true), s("Some Long Folder\\a.txt"));
        assert_eq!(super::real(&s("some long folder\\new\\b.txt"), true), s("Some Long Folder\\new\\b.txt"), "what is not there yet");
        assert_eq!(super::real(&s("some long folder.\\a.txt"), true), s("Some Long Folder\\a.txt"));
        // A link is followed to where things go, but is a thing of its own when it is moved.
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &s("link"), &s("Some Long Folder")]).output().is_ok_and(|o| o.status.success());
        if made {
            assert_eq!(super::real(&s("link\\a.txt"), false), s("Some Long Folder\\a.txt"));
            assert_eq!(super::real(&s("link"), true), s("Some Long Folder"));
            assert_eq!(super::real(&s("link"), false), s("link"));
            std::fs::remove_dir(s("link")).unwrap();
        }
        assert_eq!(super::real(r"C:\Documents and Settings\nobody here\x", true).to_lowercase(), r"c:\users\nobody here\x");
        assert_eq!(super::real(r"C:\", true), r"C:\");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn sums() {
        assert_eq!(super::sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
