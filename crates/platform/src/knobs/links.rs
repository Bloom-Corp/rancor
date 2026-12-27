//! VPN, proxy, hotspot, known networks, and the addresses of this computer.
use crate::util::*;
use rancor_core::order::Order as _;
use windows::core::*;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationStatus, TetheringOperationalState};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::Networking::WinSock::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// Its name, and whether it is connected.
    pub vpns: Vec<(String, bool)>,
    pub proxy: Proxy,
    pub hotspot: Option<Hotspot>,
    /// Networks this computer joins by itself.
    pub known: Vec<String>,
    pub ip: Vec<String>,
    pub router: String,
    pub dns: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proxy {
    pub on: bool,
    pub server: String,
    /// A script that says which one to use.
    pub script: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hotspot {
    pub on: bool,
    pub name: String,
    pub password: String,
    pub guests: u32,
}
#[derive(Clone, Debug)]
pub enum Do {
    Vpn(String, bool),
    Proxy(bool),
    /// Where it is, `host:port`.
    Server(String),
    Script(String),
    Hotspot(bool),
    Forget(String),
}
const INTERNET: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
link!("wininet.dll" "system" fn InternetSetOptionW(h: *const core::ffi::c_void, what: u32, v: *const core::ffi::c_void, n: u32) -> BOOL);

pub fn look() -> Links {
    let (ip, router, dns) = addresses();
    Links { vpns: vpns(), proxy: proxy(), hotspot: hotspot().ok(), known: crate::net::known(), ip, router, dns }
}
pub fn change(d: &Do) -> bool {
    match d {
        // It knows the name and password that were kept with it.
        Do::Vpn(name, true) => super::quiet("rasdial.exe", &[name]),
        Do::Vpn(name, false) => super::quiet("rasdial.exe", &[name, "/disconnect"]),
        Do::Proxy(on) => set(|| reg_set_u32(HKEY_CURRENT_USER, INTERNET, "ProxyEnable", *on as u32)),
        Do::Server(s) => set(|| {
            reg_set_text(HKEY_CURRENT_USER, INTERNET, "ProxyServer", s.trim())?;
            reg_set_u32(HKEY_CURRENT_USER, INTERNET, "ProxyEnable", !s.trim().is_empty() as u32)
        }),
        Do::Script(s) if s.trim().is_empty() => set(|| {
            reg_delete(HKEY_CURRENT_USER, INTERNET, "AutoConfigURL");
            Ok(())
        }),
        Do::Script(s) => set(|| reg_set_text(HKEY_CURRENT_USER, INTERNET, "AutoConfigURL", s.trim())),
        Do::Hotspot(on) => share(*on).unwrap_or(false),
        Do::Forget(name) => crate::net::forget(name),
    }
}
/// Write it down, and tell the programs that are online.
fn set(f: impl FnOnce() -> Result<()>) -> bool {
    let ok = f().is_ok();
    unsafe {
        // It has changed; read it again.
        let _ = InternetSetOptionW(std::ptr::null(), 39, std::ptr::null(), 0);
        let _ = InternetSetOptionW(std::ptr::null(), 37, std::ptr::null(), 0);
    }
    ok
}
fn proxy() -> Proxy {
    let t = |n| reg_text(HKEY_CURRENT_USER, INTERNET, n).unwrap_or_default();
    Proxy { on: reg_u32(HKEY_CURRENT_USER, INTERNET, "ProxyEnable") == Some(1), server: t("ProxyServer"), script: t("AutoConfigURL") }
}
fn vpns() -> Vec<(String, bool)> {
    unsafe {
        let one = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
        let mut all = vec![one; 64];
        let (mut size, mut n) = (size_of_val(&all[..]) as u32, 0);
        if RasEnumEntriesW(None, None, Some(all.as_mut_ptr()), &mut size, &mut n) != 0 {
            return vec![];
        }
        let one = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
        let mut on = vec![one; 16];
        let (mut size, mut m) = (size_of_val(&on[..]) as u32, 0);
        if RasEnumConnectionsW(Some(on.as_mut_ptr()), &mut size, &mut m) != 0 {
            m = 0;
        }
        let on: Vec<String> = on[..m as usize].iter().map(|c| text(&{ c.szEntryName })).collect();
        all[..n as usize].iter().map(|e| text(&{ e.szEntryName })).map(|n| (n.clone(), on.contains(&n))).collect()
    }
}
fn manager() -> Result<NetworkOperatorTetheringManager> {
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&NetworkInformation::GetInternetConnectionProfile()?)
}
fn hotspot() -> Result<Hotspot> {
    let m = manager()?;
    let a = m.GetCurrentAccessPointConfiguration()?;
    Ok(Hotspot { on: m.TetheringOperationalState()? == TetheringOperationalState::On, name: a.Ssid()?.to_string(), password: a.Passphrase()?.to_string(), guests: m.ClientCount()? })
}
fn share(on: bool) -> Result<bool> {
    let m = manager()?;
    let r = if on { m.StartTetheringAsync()? } else { m.StopTetheringAsync()? }.join()?;
    Ok(r.Status()? == TetheringOperationStatus::Success)
}
fn say(a: &SOCKET_ADDRESS) -> Option<String> {
    unsafe {
        let s = a.lpSockaddr.as_ref()?;
        match s.sa_family {
            AF_INET => Some(std::net::Ipv4Addr::from((*(a.lpSockaddr as *const SOCKADDR_IN)).sin_addr.S_un.S_addr.to_ne_bytes()).to_string()),
            AF_INET6 => {
                let ip = std::net::Ipv6Addr::from((*(a.lpSockaddr as *const SOCKADDR_IN6)).sin6_addr.u.Byte);
                // Those that only reach the next room say nothing to anybody.
                (ip.segments()[0] & 0xffc0 != 0xfe80 && ip.segments()[0] != 0xfec0).then(|| ip.to_string())
            }
            _ => None,
        }
    }
}
/// Of the connection that leads out.
fn addresses() -> (Vec<String>, String, Vec<String>) {
    unsafe {
        let mut b = vec![0u64; 8192];
        let mut n = size_of_val(&b[..]) as u32;
        if GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(b.as_mut_ptr() as _), &mut n) != 0 {
            return Default::default();
        }
        let mut best: Option<&IP_ADAPTER_ADDRESSES_LH> = None;
        let mut p = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() && best.is_none_or(|b| a.Ipv4Metric < b.Ipv4Metric) {
                best = Some(a);
            }
            p = a.Next;
        }
        let Some(a) = best else { return Default::default() };
        let (mut ip, mut dns, mut router) = (vec![], vec![], String::new());
        let mut x = a.FirstUnicastAddress;
        while let Some(u) = x.as_ref() {
            ip.extend(say(&u.Address));
            x = u.Next;
        }
        let mut x = a.FirstDnsServerAddress;
        while let Some(u) = x.as_ref() {
            dns.extend(say(&u.Address));
            x = u.Next;
        }
        let mut x = a.FirstGatewayAddress;
        while let Some(u) = x.as_ref() {
            if router.is_empty() {
                router = say(&u.Address).unwrap_or_default();
            }
            x = u.Next;
        }
        ip.order_key(|s| s.contains(':'));
        ip.truncate(2);
        (ip, router, dns)
    }
}
