//! Which programs wait for others to connect: the servers somebody forgot to stop.
use crate::util;
use rancor_core::order::Order as _;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub port: u16,
    pub pid: u32,
    pub exe: String,
    /// Only this computer can reach it.
    pub here: bool,
}

/// The rows of a table that Windows wrote: how many there are comes first.
fn rows<T: Copy>(family: u32) -> Vec<T> {
    let mut size = 0u32;
    let mut buf: Vec<u32> = vec![];
    // Something may start listening between the two questions, so there is some room to spare.
    for _ in 0..4 {
        let p = (!buf.is_empty()).then_some(buf.as_mut_ptr() as *mut _);
        let r = unsafe { GetExtendedTcpTable(p, &mut size, false, family, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if r == 0 && !buf.is_empty() {
            let max = (buf.len() * 4 - 4) / size_of::<T>();
            let n = (buf[0] as usize).min(max);
            let first = buf[1..].as_ptr() as *const T;
            return (0..n).map(|i| unsafe { first.add(i).read_unaligned() }).collect();
        }
        if r != 0 && r != 122 {
            break;
        }
        buf = vec![0; size as usize / 4 + 64];
        size = buf.len() as u32 * 4;
    }
    vec![]
}
fn all() -> Vec<(u16, u32, bool)> {
    // The number stands there the way it travels, with the large half first.
    let port = |p: u32| (p as u16).swap_bytes();
    let mut v: Vec<(u16, u32, bool)> = rows::<MIB_TCPROW_OWNER_PID>(AF_INET.0 as u32).iter().map(|r| (port(r.dwLocalPort), r.dwOwningPid, r.dwLocalAddr as u8 == 127)).collect();
    let mut one = [0u8; 16];
    one[15] = 1;
    v.extend(rows::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0 as u32).iter().map(|r| (port(r.dwLocalPort), r.dwOwningPid, r.ucLocalAddr == one)));
    v
}
/// Those of the user's own programs. What belongs to Windows stays out of it.
pub fn open() -> Vec<Port> {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
    let mut paths = std::collections::HashMap::new();
    let mut v: Vec<Port> = vec![];
    for (port, pid, here) in all() {
        if pid == std::process::id() {
            continue;
        }
        let Some(exe) = paths.entry(pid).or_insert_with(|| util::process_path(pid).filter(|p| !p.to_lowercase().starts_with(&windows))) else { continue };
        match v.iter_mut().find(|p| (p.port, p.pid) == (port, pid)) {
            // Once for each kind of address.
            Some(p) => p.here &= here,
            None => v.push(Port { port, pid, exe: exe.clone(), here }),
        }
    }
    v.order_by(|a, b| (!tool(&a.exe), a.port).cmp(&(!tool(&b.exe), b.port)));
    v
}
/// Is this what somebody runs their own server with? Those come first.
fn tool(exe: &str) -> bool {
    let stem = util::file_stem(exe).to_lowercase();
    ["node", "bun", "deno", "java", "javaw", "ruby", "php", "dotnet", "nginx", "caddy", "postgres", "mysqld", "redis-server", "mongod", "ollama"].contains(&stem.as_str())
        || stem.starts_with("python")
        || ["\\target\\debug\\", "\\target\\release\\", "\\go-build", "\\node_modules\\", "\\.venv\\"].iter().any(|d| exe.to_lowercase().contains(d))
}
/// End the program that waits there, if it is still the same one.
pub fn stop(port: u16, pid: u32) -> bool {
    all().iter().any(|a| (a.0, a.1) == (port, pid)) && crate::wins::end_task(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whoever_listens_is_found() {
        let a = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = a.local_addr().unwrap().port();
        let mine = |v: &(u16, u32, bool)| v.0 == port && v.1 == std::process::id();
        let found = all();
        let me = found.iter().find(|v| mine(v)).expect("it listens");
        assert!(me.2, "nobody else can reach it");
        // Our own are not on the list of what can be stopped.
        assert!(!open().iter().any(|p| p.port == port));
        drop(a);
        assert!(!all().iter().any(mine));
        assert!(!stop(port, std::process::id()), "it does not listen any more, so nothing ends");
    }
    #[test]
    fn servers_of_ones_own() {
        assert!(tool(r"C:\Program Files\nodejs\node.exe") && tool(r"C:\Python312\python3.12.exe") && tool(r"C:\code\boat\target\debug\boat.exe"));
        assert!(!tool(r"C:\Program Files (x86)\Steam\steam.exe"));
    }
}
