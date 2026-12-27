//! A process that can do almost nothing: Windows keeps it from the files of the user, the net, other programs and the
//! screen, and gives it little memory and little of the processor. All it has is a line in and a line out.
use std::ffi::c_void;
use std::fs::File;
use std::mem::size_of;
use std::os::windows::io::FromRawHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows::Win32::Security::{FreeSid, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::*;

/// Bytes for the whole process, and its share of all processors in hundredths of a percent.
const MEMORY: usize = 96 << 20;
const SHARE: u32 = 1500;

/// It ends when this is dropped.
pub struct Cage {
    job: HANDLE,
    process: HANDLE,
}
unsafe impl Send for Cage {}
unsafe impl Sync for Cage {}
impl Drop for Cage {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateJobObject(self.job, 0);
            let _ = CloseHandle(self.process);
            let _ = CloseHandle(self.job);
        }
    }
}
struct Own(HANDLE);
impl Drop for Own {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.0);
        }
    }
}

/// Windows wants to know the cage before something is put into it, and keeps an empty folder for it.
fn known(name: &str) -> Result<Sid> {
    let n = HSTRING::from(name);
    unsafe { CreateAppContainerProfile(&n, &n, &n, None).or_else(|_| DeriveAppContainerSidFromAppContainerName(&n)).map(Sid) }
}
/// Nothing of it stays behind.
pub fn forget(name: &str) {
    let _ = unsafe { DeleteAppContainerProfile(&HSTRING::from(name)) };
}

fn job() -> Result<HANDLE> {
    unsafe {
        let j = CreateJobObjectW(None, None)?;
        let set = |class, p: *const c_void, n: usize| SetInformationJobObject(j, class, p, n as u32);
        let mut l = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        l.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        l.BasicLimitInformation.ActiveProcessLimit = 1;
        l.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS.0;
        l.ProcessMemoryLimit = MEMORY;
        let r = set(JobObjectExtendedLimitInformation, &l as *const _ as _, size_of_val(&l)).and_then(|_| {
            // Not the clipboard, the desktop, windows of others, nor switching the computer off.
            let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: JOB_OBJECT_UILIMIT_HANDLES
                    | JOB_OBJECT_UILIMIT_READCLIPBOARD
                    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                    | JOB_OBJECT_UILIMIT_GLOBALATOMS
                    | JOB_OBJECT_UILIMIT_DESKTOP
                    | JOB_OBJECT_UILIMIT_EXITWINDOWS,
            };
            set(JobObjectBasicUIRestrictions, &ui as *const _ as _, size_of_val(&ui))
        });
        let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION { ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, ..Default::default() };
        cpu.Anonymous.CpuRate = SHARE;
        // Under some remote desktops this is not to be had; the priority is low in any case.
        let _ = set(JobObjectCpuRateControlInformation, &cpu as *const _ as _, size_of_val(&cpu));
        if let Err(e) = r {
            let _ = CloseHandle(j);
            return Err(e);
        }
        Ok(j)
    }
}

/// Start `exe` in a cage of this name. What is written into the first file it reads, what it writes comes out of the second.
pub fn start(exe: &str, args: &str, name: &str) -> Result<(Cage, File, File)> {
    unsafe {
        let sid = known(name)?;
        let job = Own(job()?);
        let give = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: true.into(), ..Default::default() };
        let (mut in_r, mut in_w, mut out_r, mut out_w) = (HANDLE::default(), HANDLE::default(), HANDLE::default(), HANDLE::default());
        CreatePipe(&mut in_r, &mut in_w, Some(&give), 1 << 16)?;
        let (in_r, in_w) = (Own(in_r), Own(in_w));
        CreatePipe(&mut out_r, &mut out_w, Some(&give), 1 << 16)?;
        let (out_r, out_w) = (Own(out_r), Own(out_w));
        // Only the two ends that are meant for it go along.
        for h in [&in_w, &out_r] {
            SetHandleInformation(h.0, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))?;
        }
        let theirs = [in_r.0, out_w.0];
        let able = SECURITY_CAPABILITIES { AppContainerSid: sid.0, ..Default::default() };
        // 1: no process may be started from it.
        let alone = 1u32;
        // No code that was not in a file, no library that is not from Microsoft, no hooks, no fonts of others, no
        // pictures from the net or from places that anybody can write to.
        let strict: u64 = 1 << 32 | 1 << 36 | 1 << 44 | 1 << 48 | 1 << 52 | 1 << 56;
        // Not even what Windows leaves open for all apps of the store.
        let all: [(u32, *const c_void, usize); 5] = [
            (PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &able as *const _ as _, size_of_val(&able)),
            (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, theirs.as_ptr() as _, size_of_val(&theirs)),
            (PROC_THREAD_ATTRIBUTE_JOB_LIST, &job.0 as *const _ as _, size_of::<HANDLE>()),
            (PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &alone as *const _ as _, 4),
            (PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &strict as *const _ as _, 8),
        ];
        let mut n = 0;
        let _ = InitializeProcThreadAttributeList(None, all.len() as u32, None, &mut n);
        let mut room = vec![0usize; n.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr() as *mut c_void);
        InitializeProcThreadAttributeList(Some(list), all.len() as u32, None, &mut n)?;
        let mut r = Ok(());
        for (what, p, len) in all {
            r = r.and_then(|_| UpdateProcThreadAttribute(list, 0, what as usize, Some(p), len, None, None));
        }
        let mut p = PROCESS_INFORMATION::default();
        let r = r.and_then(|_| {
            let mut si = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            (si.StartupInfo.hStdInput, si.StartupInfo.hStdOutput) = (in_r.0, out_w.0);
            let mut line: Vec<u16> = format!("\"{exe}\" {args}").encode_utf16().chain([0]).collect();
            // What is in the surroundings of the user, keys of theirs perhaps, stays here.
            let win = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
            // Windows itself puts the empty folder of the cage in the place of these three.
            let env: Vec<u16> = format!("LOCALAPPDATA={win}\0PATH={win}\\System32\0SystemRoot={win}\0TEMP={win}\0TMP={win}\0\0").encode_utf16().collect();
            CreateProcessW(
                &HSTRING::from(exe),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS,
                Some(env.as_ptr() as _),
                &HSTRING::from(format!("{win}\\System32")),
                &si.StartupInfo,
                &mut p,
            )
        });
        DeleteProcThreadAttributeList(list);
        r?;
        let _ = CloseHandle(p.hThread);
        let file = |h: Own| {
            let f = File::from_raw_handle(h.0 .0);
            std::mem::forget(h);
            f
        };
        let cage = Cage { job: job.0, process: p.hProcess };
        std::mem::forget(job);
        Ok((cage, file(in_w), file(out_r)))
    }
}
impl Cage {
    /// How it ended, if it has.
    pub fn ended(&self) -> Option<u32> {
        unsafe {
            let mut code = 0;
            GetExitCodeProcess(self.process, &mut code).ok().filter(|_| code != STILL_ACTIVE.0 as u32).map(|_| code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// What a command says in the cage.
    fn says(command: &str) -> String {
        let cmd = format!("{}\\System32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let (_c, _in, mut out) = start(&cmd, &format!("/d /c {command}"), "Rancor.Test").unwrap();
        let mut s = vec![];
        out.read_to_end(&mut s).unwrap();
        String::from_utf8_lossy(&s).into_owned()
    }
    #[test]
    fn nothing_of_the_user_is_in_reach() {
        assert!(says("echo here").contains("here"));
        let f = std::env::temp_dir().join(format!("rancor-cage-{}.txt", std::process::id()));
        std::fs::write(&f, "a secret").unwrap();
        // The user can read it, the one in the cage cannot, nor write beside it, nor start something, nor see our surroundings.
        assert!(!says(&format!("type \"{}\"", f.display())).contains("secret"));
        assert!(!says(&format!("dir /b \"{}\"", std::env::var("USERPROFILE").unwrap())).contains("AppData"));
        let _ = says(&format!("echo x> \"{}.new\"", f.display()));
        assert!(!std::path::Path::new(&format!("{}.new", f.display())).exists());
        assert!(!says("where.exe cmd").to_lowercase().contains("cmd.exe\r"));
        assert!(!says("set").contains("USERPROFILE"));
        std::fs::remove_file(f).unwrap();
        forget("Rancor.Test");
    }
    #[test]
    fn no_way_into_the_net() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let curl = format!("{}\\System32\\curl.exe", std::env::var("SystemRoot").unwrap());
        let (c, _in, mut out) = start(&curl, &format!("-s -m 2 http://{}/", l.local_addr().unwrap()), "Rancor.Test3").unwrap();
        let mut s = vec![];
        out.read_to_end(&mut s).unwrap();
        // It ran, and nobody ever came.
        assert!(c.ended().is_none_or(|e| e != 0 && e < 1000), "{:?}", c.ended());
        assert!(l.accept().is_err());
        drop(c);
        forget("Rancor.Test3");
    }
    #[test]
    fn it_ends_with_us() {
        // It waits for more to sort for as long as nobody hangs up.
        let sort = format!("{}\\System32\\sort.exe", std::env::var("SystemRoot").unwrap());
        let (c, i, mut out) = start(&sort, "", "Rancor.Test2").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(c.ended(), None);
        // Nobody has hung up, and yet it is gone: this would never come back otherwise.
        drop(c);
        let mut s = vec![];
        out.read_to_end(&mut s).unwrap();
        assert!(s.is_empty());
        drop(i);
        forget("Rancor.Test2");
    }
}
