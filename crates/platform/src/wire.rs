//! The line between the program an agent talks to and the Rancor that runs: a pipe only this user can open, one line there and
//! one line back. And a flag that both sides see at once, for the key that stops everything.
use crate::util::{data_dir, process_path, sha256, thread};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;

/// Another copy with a folder of its own has a line of its own.
fn mark() -> String {
    let s = sha256(data_dir().to_string_lossy().to_lowercase().as_bytes());
    s.get(..16).unwrap_or("0").into()
}
/// `to`: another line than the one of the running Rancor, by its own word.
fn name(to: &str) -> String {
    format!(r"\\.\pipe\rancor-hands-{}{to}", mark())
}
/// Programs out of the same folder. An update gives the one that runs another name there.
fn ours(pid: u32) -> bool {
    let dir = |pid| process_path(pid).and_then(|p| p.rsplit_once('\\').map(|p| p.0.to_lowercase()));
    let me = dir(std::process::id());
    me.is_some() && dir(pid) == me
}

pub struct Line {
    r: BufReader<File>,
    w: File,
}
impl Line {
    /// To the Rancor that runs, if it listens.
    pub fn call() -> Option<Line> {
        Line::to("")
    }
    pub fn to(whom: &str) -> Option<Line> {
        for _ in 0..40 {
            match std::fs::OpenOptions::new().read(true).write(true).open(name(whom)) {
                Ok(f) => {
                    let mut who = 0;
                    unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut who) }.ok()?;
                    return ours(who).then(|| Some(Line { r: BufReader::new(f.try_clone().ok()?), w: f }))?;
                }
                // Somebody else is just being let in.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(Duration::from_millis(25)),
                Err(_) => return None,
            }
        }
        None
    }
    /// `None`: it is gone.
    pub fn ask(&mut self, line: &str) -> Option<String> {
        self.w.write_all(format!("{line}\n").as_bytes()).ok()?;
        let mut a = String::new();
        (self.r.read_line(&mut a).ok()? > 0).then(|| a.trim_end().to_string())
    }
}

/// Listens for as long as it is there. Lines that are open then stay so, and get their answers.
pub struct Ear(Arc<AtomicBool>, String);
impl Drop for Ear {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
        // It waits for a caller, so here is one.
        let _ = std::fs::OpenOptions::new().read(true).write(true).open(name(&self.1));
    }
}
/// `hear` gets the number of the caller and what it says, or `None` once it has gone. It may take its time: every caller has
/// a thread. The last one tells it whether the caller still waits.
pub fn listen(hear: impl Fn(u64, Option<&str>, &dyn Fn() -> bool) -> String + Send + Sync + 'static) -> Ear {
    listen_as("", hear)
}
pub fn listen_as(whom: &str, hear: impl Fn(u64, Option<&str>, &dyn Fn() -> bool) -> String + Send + Sync + 'static) -> Ear {
    static COUNT: AtomicU64 = AtomicU64::new(1);
    let off = Arc::new(AtomicBool::new(false));
    let (stop, hear) = (off.clone(), Arc::new(hear));
    let line = name(whom);
    thread("hands", move || {
        let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
        while !stop.load(SeqCst) {
            let p = unsafe { CreateNamedPipeW(&HSTRING::from(&line), PIPE_ACCESS_DUPLEX | first, PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, None) };
            if p.is_invalid() {
                // Another copy that is about to end still has it.
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            first = FILE_FLAGS_AND_ATTRIBUTES(0);
            // Closed again on every way out from here.
            let f = unsafe { File::from_raw_handle(p.0) };
            let there = unsafe { ConnectNamedPipe(p, None) }.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            let mut who = 0;
            if !there || stop.load(SeqCst) || unsafe { GetNamedPipeClientProcessId(p, &mut who) }.is_err() || !ours(who) {
                continue;
            }
            let (n, hear) = (COUNT.fetch_add(1, SeqCst), hear.clone());
            thread("agent", move || {
                let Ok(mut w) = f.try_clone() else { return };
                let end = HANDLE(w.as_raw_handle());
                let there = || unsafe { PeekNamedPipe(end, None, 0, None, None, None) }.is_ok();
                for l in BufReader::new(f).lines() {
                    let Ok(l) = l else { break };
                    if w.write_all(format!("{}\n", hear(n, Some(&l), &there)).as_bytes()).is_err() {
                        break;
                    }
                }
                hear(n, None, &|| false);
            });
        }
    });
    Ear(off, whom.into())
}

/// Up while agents have to keep their hands still.
pub struct Halt(HANDLE);
unsafe impl Send for Halt {}
unsafe impl Sync for Halt {}
impl Halt {
    pub fn new() -> Halt {
        Halt(unsafe { CreateEventW(None, true, false, &HSTRING::from(format!(r"Local\rancor-halt-{}", mark()))) }.unwrap_or_default())
    }
    pub fn set(&self, on: bool) {
        unsafe {
            let _ = if on { SetEvent(self.0) } else { ResetEvent(self.0) };
        }
    }
    pub fn is_up(&self) -> bool {
        self.wait(0)
    }
    /// Sleep for so long, unless it goes up.
    pub fn wait(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}
impl Default for Halt {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for Halt {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    #[test]
    fn a_line_goes_there_and_back() {
        // A line of its own, or the tests would call the Rancor that runs here.
        std::env::set_var("RANCOR_HOME", std::env::temp_dir().join(format!("rancor-wire-{}", std::process::id())));
        let (gone, left) = channel();
        let ear = listen(move |n, l, there| match l {
            Some("wait") => {
                while there() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                String::new()
            }
            Some(l) => format!("{n} {}", l.to_uppercase()),
            None => {
                let _ = gone.send(n);
                String::new()
            }
        });
        let call = || (0..100).find_map(|_| Line::call().or_else(|| (std::thread::sleep(Duration::from_millis(20)), None).1)).unwrap();
        let (mut a, mut b) = (call(), call());
        let one = a.ask("zażółć").unwrap();
        let two = b.ask("b").unwrap();
        assert!(one.ends_with(" ZAŻÓŁĆ") && two.ends_with(" B") && one[..1] != two[..1], "{one} {two}");
        // One that goes while it is waiting for an answer.
        assert!(a.w.write_all(b"wait\n").is_ok());
        std::thread::sleep(Duration::from_millis(50));
        drop(a);
        assert!(one.starts_with(&left.recv_timeout(Duration::from_secs(5)).unwrap().to_string()));
        assert!(b.ask("still").is_some());
        drop(ear);
        std::thread::sleep(Duration::from_millis(200));
        assert!(b.ask("still").is_some(), "who is there may stay");
        assert!(Line::call().is_none());
        let (h, k) = (Halt::new(), Halt::new());
        assert!(!k.is_up());
        h.set(true);
        assert!(k.is_up());
        h.set(false);
        assert!(!k.wait(5));
    }
}
