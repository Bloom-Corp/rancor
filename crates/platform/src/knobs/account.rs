//! Who sits here, and what is asked before the computer opens.
use crate::util::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::Security::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub name: String,
    pub login: String,
    /// The address of the Microsoft account it belongs to.
    pub microsoft: String,
    pub admin: bool,
    /// Windows asks again after being away for so many seconds; `None`: never.
    pub asks: Option<u32>,
    /// It locks when the paired phone is gone.
    pub walks: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    Asks(Option<u32>),
    Walks(bool),
}
const DESKTOP: &str = r"Control Panel\Desktop";
const LOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

pub fn look() -> Account {
    unsafe {
        let mut b = [0u16; 256];
        let mut n = 256;
        let name = if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) { text(&b) } else { String::new() };
        let login = std::env::var("USERNAME").unwrap_or_default();
        Account {
            name: if name.is_empty() { login.clone() } else { name },
            login,
            microsoft: reg_keys(HKEY_CURRENT_USER, r"Software\Microsoft\IdentityCRL\UserExtendedProperties").into_iter().next().unwrap_or_default(),
            admin: admin().unwrap_or(false),
            asks: Some(reg_u32(HKEY_CURRENT_USER, DESKTOP, "DelayLockInterval").unwrap_or(0)).filter(|s| *s != u32::MAX),
            walks: reg_u32(HKEY_CURRENT_USER, LOGON, "EnableGoodbye") == Some(1),
        }
    }
}
/// Whether the user is one, also when this program does not run as one.
unsafe fn admin() -> Result<bool> {
    let mut sid = [0u64; 16];
    let mut n = size_of_val(&sid) as u32;
    let sid_p = PSID(sid.as_mut_ptr() as _);
    CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(sid_p), &mut n)?;
    let mut t = HANDLE::default();
    windows::Win32::System::Threading::OpenProcessToken(windows::Win32::System::Threading::GetCurrentProcess(), TOKEN_QUERY, &mut t)?;
    let mut n = 0;
    let _ = GetTokenInformation(t, TokenGroups, None, 0, &mut n);
    let mut b = vec![0u64; n as usize / 8 + 1];
    let r = GetTokenInformation(t, TokenGroups, Some(b.as_mut_ptr() as _), n, &mut n);
    let _ = CloseHandle(t);
    r?;
    let g = &*(b.as_ptr() as *const TOKEN_GROUPS);
    let all = std::slice::from_raw_parts(g.Groups.as_ptr(), g.GroupCount as usize);
    Ok(all.iter().any(|g| EqualSid(g.Sid, sid_p).is_ok()))
}
pub fn change(d: &Do) -> bool {
    match d {
        Do::Asks(s) => reg_set_u32(HKEY_CURRENT_USER, DESKTOP, "DelayLockInterval", s.unwrap_or(u32::MAX)).is_ok(),
        Do::Walks(on) => reg_set_u32(HKEY_CURRENT_USER, LOGON, "EnableGoodbye", *on as u32).is_ok(),
    }
}
