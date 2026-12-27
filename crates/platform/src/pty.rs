//! Programs for a terminal: Windows' own console engine runs them and tells us in bytes what they show.
use crate::util::{reg_keys, reg_text};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Console::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::*;

/// A console that is closed once, by whoever is first.
struct Console(Mutex<Option<isize>>);
impl Console {
    fn close(&self) {
        if let Some(h) = self.0.lock().unwrap().take() {
            unsafe { ClosePseudoConsole(HPCON(h)) };
        }
    }
}
pub struct Pty {
    con: Arc<Console>,
    say: Sender<Vec<u8>>,
    pub id: u32,
}
struct Own(HANDLE);
unsafe impl Send for Own {}
impl Drop for Own {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// What the programs find in their surroundings, on top of what we have.
fn surroundings() -> Vec<u16> {
    let mut v: BTreeMap<String, String> = std::env::vars().filter(|(k, _)| !k.starts_with("RANCOR_")).collect();
    // Another terminal we were started from is none of their business.
    for k in ["WT_SESSION", "WT_PROFILE_ID", "TERM_PROGRAM_VERSION", "VSCODE_INJECTION", "NO_COLOR"] {
        v.remove(k);
    }
    v.insert("TERM_PROGRAM".into(), "Rancor".into());
    v.insert("COLORTERM".into(), "truecolor".into());
    let mut out: Vec<u16> = v.iter().filter(|(k, _)| !k.is_empty()).flat_map(|(k, v)| format!("{k}={v}\0").encode_utf16().collect::<Vec<_>>()).collect();
    out.push(0);
    out
}
impl Pty {
    /// Start a command in this folder. `heard` gets what it writes, and says what is to be answered; `over` gets how it ended.
    pub fn open(command: &str, folder: &str, (w, h): (usize, usize), mut heard: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static, over: impl FnOnce(u32) + Send + 'static) -> Result<Pty> {
        unsafe {
            let size = COORD { X: w.clamp(2, 4000) as i16, Y: h.clamp(1, 4000) as i16 };
            let (mut in_r, mut in_w, mut out_r, mut out_w) = (HANDLE::default(), HANDLE::default(), HANDLE::default(), HANDLE::default());
            CreatePipe(&mut in_r, &mut in_w, None, 0)?;
            let (in_r, in_w) = (Own(in_r), Own(in_w));
            CreatePipe(&mut out_r, &mut out_w, None, 1 << 16)?;
            let (out_r, out_w) = (Own(out_r), Own(out_w));
            // 2: we break lines again ourselves when the width changes. 4: it may ask for whole key strokes.
            let con = CreatePseudoConsole(size, in_r.0, out_w.0, 2 | 4).or_else(|_| CreatePseudoConsole(size, in_r.0, out_w.0, 0))?;
            let console = Arc::new(Console(Mutex::new(Some(con.0))));
            drop((in_r, out_w));

            let mut n = 0;
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut n);
            let mut list = vec![0usize; n.div_ceil(8)];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(list.as_mut_ptr() as *mut c_void);
            InitializeProcThreadAttributeList(Some(list), 1, None, &mut n)?;
            UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, Some(con.0 as *const c_void), size_of::<HPCON>(), None, None)?;
            let mut si = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            // Else it would take over what we ourselves write to.
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            let mut line: Vec<u16> = command.encode_utf16().chain([0]).collect();
            let env = surroundings();
            let folder = if Path::new(folder).is_dir() { HSTRING::from(folder) } else { HSTRING::from(std::env::var("USERPROFILE").unwrap_or("C:\\".into())) };
            // Whoever started us may have been told not to listen to Ctrl+C, and that is handed on.
            let _ = SetConsoleCtrlHandler(None, false);
            let mut p = PROCESS_INFORMATION::default();
            let r = CreateProcessW(
                None,
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                Some(env.as_ptr() as _),
                &folder,
                &si.StartupInfo,
                &mut p,
            );
            DeleteProcThreadAttributeList(list);
            if let Err(e) = r {
                console.close();
                return Err(e);
            }
            let _ = CloseHandle(p.hThread);

            let (say, words) = channel::<Vec<u8>>();
            crate::util::thread("type", move || {
                let to = in_w;
                while let Ok(b) = words.recv() {
                    if WriteFile(to.0, Some(&b), None, None).is_err() {
                        return;
                    }
                }
            });
            let back = say.clone();
            crate::util::thread("listen", move || {
                let from = out_r;
                let mut b = vec![0u8; 1 << 16];
                loop {
                    let mut n = 0;
                    if ReadFile(from.0, Some(&mut b), Some(&mut n), None).is_err() || n == 0 {
                        return;
                    }
                    let answer = heard(&b[..n as usize]);
                    if !answer.is_empty() {
                        let _ = back.send(answer);
                    }
                }
            });
            let (process, c) = (p.hProcess.0 as isize, console.clone());
            crate::util::thread("console", move || {
                let h = HANDLE(process as _);
                WaitForSingleObject(h, INFINITE);
                let mut code = 0;
                let _ = GetExitCodeProcess(h, &mut code);
                // Its last words come before this returns.
                c.close();
                let _ = CloseHandle(h);
                over(code);
            });
            Ok(Pty { con: console, say, id: p.dwProcessId })
        }
    }
    pub fn write(&self, b: impl Into<Vec<u8>>) {
        let b = b.into();
        if !b.is_empty() {
            let _ = self.say.send(b);
        }
    }
    pub fn resize(&self, w: usize, h: usize) {
        if let Some(c) = *self.con.0.lock().unwrap() {
            unsafe {
                let _ = ResizePseudoConsole(HPCON(c), COORD { X: w.clamp(2, 4000) as i16, Y: h.clamp(1, 4000) as i16 });
            }
        }
    }
    /// Is something else running in it than command lines? What Linux runs cannot be seen from here.
    pub fn busy(&self) -> bool {
        let v = crate::procs::below(self.id);
        let own = v.iter().find(|p| p.0 == self.id).map(|p| p.1.clone()).unwrap_or_default();
        v.iter().any(|p| p.1 != own && !["conhost.exe", "openconsole.exe", "wsl.exe", "wslhost.exe"].contains(&p.1.as_str()))
    }
}
impl Drop for Pty {
    fn drop(&mut self) {
        // It waits for what is still being said, so that is done elsewhere.
        let c = self.con.clone();
        crate::util::thread("console", move || c.close());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shell {
    pub name: String,
    pub command: String,
    pub linux: bool,
}
/// The command lines on this computer, the best one first.
pub fn shells() -> Vec<Shell> {
    let mut v: Vec<Shell> = vec![];
    let mut add = |name: &str, command: String, linux| v.push(Shell { name: name.into(), command, linux });
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let in_path = |n: &str| std::env::split_paths(&var("PATH")).map(|d| d.join(n)).find(|p| p.exists());
    let seven = PathBuf::from(var("ProgramFiles")).join("PowerShell\\7\\pwsh.exe");
    if let Some(p) = Some(seven).filter(|p| p.exists()).or_else(|| in_path("pwsh.exe")) {
        add("PowerShell", format!("\"{}\" -NoLogo", p.display()), false);
    }
    let sys = PathBuf::from(var("SystemRoot")).join("System32");
    add("Windows PowerShell", format!("\"{}\" -NoLogo", sys.join("WindowsPowerShell\\v1.0\\powershell.exe").display()), false);
    add("Command Prompt", format!("\"{}\"", sys.join("cmd.exe").display()), false);
    let git = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|k| reg_text(k, r"SOFTWARE\GitForWindows", "InstallPath"));
    if let Some(p) = git.map(|g| PathBuf::from(g).join("bin\\bash.exe")).filter(|p| p.exists()) {
        add("Git Bash", format!("\"{}\" --login -i", p.display()), false);
    }
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    for k in reg_keys(HKEY_CURRENT_USER, LXSS) {
        if let Some(n) = reg_text(HKEY_CURRENT_USER, &format!("{LXSS}\\{k}"), "DistributionName") {
            // Those are engines of other programs, not places to work in.
            if !n.starts_with("docker-desktop") && !n.starts_with("podman-") && !n.contains('"') {
                let of = if n.contains(' ') { format!("\"{n}\"") } else { n.clone() };
                if n == "rancor-room" {
                    // Without the questions a new Linux asks; the room is set up already.
                    add("Room", format!("wsl.exe -d {of} --cd ~ --exec bash -l"), true);
                } else {
                    add(&n, format!("wsl.exe -d {of} --cd ~"), true);
                }
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use rancor_vt::Term;
    use std::time::Duration;
    #[test]
    fn a_command_speaks_and_ends() {
        let t = Arc::new(Mutex::new(Term::new(80, 24)));
        let (tx, rx) = channel();
        let (a, sys) = (t.clone(), std::env::var("SystemRoot").unwrap());
        let p = Pty::open(
            &format!("{sys}\\System32\\cmd.exe /d /q /k prompt $"),
            "C:\\",
            (80, 24),
            move |b| {
                let mut t = a.lock().unwrap();
                t.feed(b);
                std::mem::take(&mut t.answer)
            },
            move |c| _ = tx.send(c),
        )
        .unwrap();
        p.write("echo out-%RANDOM:~0,0%-end\r");
        let seen = |s: &str| {
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                !t.lock().unwrap().find(s).is_empty()
            })
        };
        assert!(seen("out--end"));
        p.resize(40, 10);
        t.lock().unwrap().resize(40, 10);
        p.write("exit 7\r");
        assert_eq!(rx.recv_timeout(Duration::from_secs(8)), Ok(7));
    }
    /// Keys in the words of Windows' console: they arrive as keys, and Ctrl+C stops what runs.
    #[test]
    fn keys_arrive() {
        let t = Arc::new(Mutex::new(Term::new(80, 24)));
        let (a, sys) = (t.clone(), std::env::var("SystemRoot").unwrap());
        let p = Pty::open(
            &format!("{sys}\\System32\\cmd.exe /d /q /k prompt $G"),
            "C:\\",
            (80, 24),
            move |b| {
                let mut t = a.lock().unwrap();
                t.feed(b);
                std::mem::take(&mut t.answer)
            },
            |_| {},
        )
        .unwrap();
        let seen = |s: &str| {
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                !t.lock().unwrap().find(s).is_empty()
            })
        };
        let press = |k: u16, mods: u8| {
            let (scan, extended, text, plain) = crate::keys::meaning(k, mods & 1 != 0);
            let b = t.lock().unwrap().key(&rancor_vt::Press { key: k, scan, extended, mods, text, plain, ..Default::default() });
            assert!(!b.is_empty());
            p.write(b);
        };
        assert!(seen(">") && t.lock().unwrap().mode.keys);
        // Left twice, a letter in between, Enter.
        p.write("echo one-tw");
        press(0x25, 0);
        press(0x25, 0);
        p.write("X");
        press(0x0D, 0);
        assert!(seen("one-Xtw"), "{:?}", t.lock().unwrap().text((0, 0), (23, 80)));
        p.write("ping -n 60 127.0.0.1\r");
        assert!(seen("TTL="));
        press(0x43, 4);
        assert!(seen("^C") || seen("Control-C"), "{:?}", t.lock().unwrap().text((0, 0), (23, 80)));
        p.write("echo still-%RANDOM:~0,0%-here\r");
        assert!(seen("still--here"));
        p.write("exit\r");
    }
    #[test]
    fn there_is_always_one() {
        let v = shells();
        assert!(v.len() >= 2 && v.iter().any(|s| s.name == "Command Prompt"));
    }
}
