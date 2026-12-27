//! Files on their way, each over a line of its own, with the same certificates as the one that announced it.
use super::{print, tls, Event, Out, Pipe, Shared};
use crate::util::thread;
use rancor_core::link::{Packet, FILES};
use rancor_core::share::{again, name};
use serde_json::json;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Every file that moves has a number, and can be stopped by it.
#[derive(Clone, Default)]
pub struct Stops(Arc<Mutex<HashMap<u32, Arc<AtomicBool>>>>);
static NEXT: AtomicU32 = AtomicU32::new(1);
impl Stops {
    fn begin(&self) -> (u32, Arc<AtomicBool>) {
        let (n, s) = (NEXT.fetch_add(1, SeqCst), Arc::new(AtomicBool::new(false)));
        self.0.lock().unwrap().insert(n, s.clone());
        (n, s)
    }
    fn over(&self, n: u32) {
        self.0.lock().unwrap().remove(&n);
    }
    pub fn stop(&self, n: u32) {
        if let Some(s) = self.0.lock().unwrap().get(&n) {
            s.store(true, SeqCst);
        }
    }
}
/// Says how far it is, but not at every step.
struct Told<'a> {
    s: &'a Shared,
    n: u32,
    id: &'a str,
    comes: bool,
    name: &'a str,
    size: u64,
    last: Option<Instant>,
}
impl Told<'_> {
    fn at(&mut self, done: u64) {
        if self.last.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
            self.last = Some(Instant::now());
            (self.s.post)(Event::Load(self.n, self.id.into(), self.comes, self.name.into(), self.size, done));
        }
    }
}

/// The line on which somebody we know gives us something.
fn reach(s: &Shared, der: &[u8], ip: Ipv4Addr, port: u16) -> Result<(tls::Reader, tls::Writer)> {
    let sock = TcpStream::connect_timeout(&SocketAddr::from((ip, port)), Duration::from_secs(8))?;
    let (r, w, who) = tls::open(sock, &s.own, false)?;
    if print(&who).is_none() || print(&who) != print(der) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    r.patience(Some(Duration::from_secs(60)))?;
    Ok((r, w))
}
/// A picture, or something else that fits in the hand.
pub fn small(s: &Shared, der: &[u8], ip: Ipv4Addr, port: u16, size: u64) -> Result<Vec<u8>> {
    let (r, _w) = reach(s, der, ip, port)?;
    let mut v = vec![];
    r.take(size).read_to_end(&mut v)?;
    if v.len() as u64 == size {
        Ok(v)
    } else {
        Err(ErrorKind::UnexpectedEof.into())
    }
}
/// A name nobody has yet, and the file that is written until it is complete.
fn place(dir: &Path, called: &str) -> Result<(PathBuf, PathBuf, File)> {
    std::fs::create_dir_all(dir)?;
    for n in 0..500 {
        let to = dir.join(if n == 0 { called.to_string() } else { again(called, n) });
        let part = PathBuf::from(format!("{}.part", to.display()));
        if to.exists() {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(f) => return Ok((to, part, f)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}
pub(super) fn fetch(s: &Arc<Shared>, id: &str, der: &[u8], ip: Ipv4Addr, p: Packet, size: Option<u64>, port: u16) {
    let (s, id, der) = (s.clone(), id.to_string(), der.to_vec());
    let (n, stop) = s.stops.begin();
    thread("link file", move || {
        let called = Some(name(p.text("filename"))).filter(|n| !n.is_empty()).unwrap_or_else(|| "file".into());
        let mut told = Told { s: &s, n, id: &id, comes: true, name: &called, size: size.unwrap_or(0), last: None };
        told.at(0);
        let work = || -> Result<PathBuf> {
            let (mut r, _w) = reach(&s, &der, ip, port)?;
            let (to, part, mut f) = place(&s.dir, &called)?;
            let mut go = || -> Result<()> {
                let (mut done, mut b) = (0u64, vec![0u8; 64 << 10]);
                while size.is_none_or(|n| done < n) {
                    if stop.load(SeqCst) || s.stop.load(SeqCst) {
                        return Err(ErrorKind::Interrupted.into());
                    }
                    let most = size.map_or(b.len(), |n| (n - done).min(b.len() as u64) as usize);
                    let k = r.read(&mut b[..most])?;
                    if k == 0 {
                        // All of it, or the line broke.
                        return if size.is_none() { Ok(()) } else { Err(ErrorKind::UnexpectedEof.into()) };
                    }
                    f.write_all(&b[..k])?;
                    done += k as u64;
                    told.at(done);
                }
                Ok(())
            };
            let r = go();
            if let Some(ms) = p.number("lastModified").filter(|m| *m > 0.0 && *m < 1e14) {
                let _ = f.set_modified(UNIX_EPOCH + Duration::from_millis(ms as u64));
            }
            drop(f);
            if let Err(e) = r.and_then(|_| std::fs::rename(&part, &to)) {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
            Ok(to)
        };
        let mut work = work;
        let to = work().ok().map(|p| p.to_string_lossy().into_owned());
        s.stops.over(n);
        (s.post)(Event::Came(n, id.clone(), to));
    });
}

/// Somebody has a minute to fetch it.
fn wait(l: &TcpListener, end: Instant, stop: &AtomicBool) -> Result<TcpStream> {
    l.set_nonblocking(true)?;
    loop {
        match l.accept() {
            Ok((c, _)) => {
                c.set_nonblocking(false)?;
                return Ok(c);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if stop.load(SeqCst) {
            return Err(ErrorKind::Interrupted.into());
        }
        if Instant::now() > end {
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
pub(super) fn send(s: &Arc<Shared>, id: &str, der: &[u8], out: Pipe, all: Vec<String>) {
    let (s, id, der) = (s.clone(), id.to_string(), der.to_vec());
    let (n, stop) = s.stops.begin();
    thread("link file", move || {
        let files: Vec<(String, u64, Option<SystemTime>)> = all.into_iter().filter_map(|p| std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m.len(), m.modified().ok()))).collect();
        let total: u64 = files.iter().map(|f| f.1).sum();
        let mut before = 0;
        let mut good = 0;
        for (path, size, at) in &files {
            let called = path.rsplit(['\\', '/']).next().unwrap_or("file");
            let mut told = Told { s: &s, n, id: &id, comes: false, name: called, size: total, last: None };
            told.at(before);
            let mut work = || -> Result<()> {
                let mut f = File::open(path)?;
                let l = FILES.rev().find_map(|p| TcpListener::bind((s.at, p)).ok()).ok_or(ErrorKind::AddrInUse)?;
                let ms = at.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
                let mut p = Packet::new("kdeconnect.share.request", json!({ "filename": called, "lastModified": ms, "numberOfFiles": files.len(), "totalPayloadSize": total }));
                p.load = Some((Some(*size), l.local_addr()?.port()));
                let _ = out.send(Out::Packet(p));
                // Who it is shows the certificate, not the address: a computer with a cable and Wi-Fi has two of those.
                let end = Instant::now() + Duration::from_secs(40);
                let (_r, mut w) = loop {
                    match tls::open(wait(&l, end, &stop)?, &s.own, true) {
                        Ok((r, w, who)) if print(&who).is_some() && print(&who) == print(&der) => break (r, w),
                        _ => {}
                    }
                };
                let (mut left, mut b) = (*size, vec![0u8; 64 << 10]);
                while left > 0 {
                    if stop.load(SeqCst) || s.stop.load(SeqCst) {
                        return Err(ErrorKind::Interrupted.into());
                    }
                    let most = left.min(b.len() as u64) as usize;
                    let k = f.read(&mut b[..most])?;
                    if k == 0 {
                        // It has become shorter while it was read.
                        return Err(ErrorKind::UnexpectedEof.into());
                    }
                    w.write_all(&b[..k])?;
                    left -= k as u64;
                    told.at(before + size - left);
                }
                w.end();
                Ok(())
            };
            if work().is_err() {
                break;
            }
            good += 1;
            before += size;
        }
        s.stops.over(n);
        (s.post)(Event::Sent(n, id, good > 0 && good == files.len()));
    });
}
