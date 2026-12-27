//! Which programs may use the camera, the microphone, the place and so on, and when they last did.
use crate::util::*;
use rancor_core::order::Order as _;
use windows::core::Result;
use windows::Win32::System::Registry::*;

const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Camera,
    Microphone,
    Place,
    Contacts,
    Calendar,
    Alerts,
    Pictures,
    Documents,
    Account,
}
impl What {
    pub const ALL: [What; 9] = [What::Camera, What::Microphone, What::Place, What::Contacts, What::Calendar, What::Alerts, What::Pictures, What::Documents, What::Account];
    fn key(self) -> &'static str {
        match self {
            What::Camera => "webcam",
            What::Microphone => "microphone",
            What::Place => "location",
            What::Contacts => "contacts",
            What::Calendar => "appointments",
            What::Alerts => "userNotificationListener",
            What::Pictures => "picturesLibrary",
            What::Documents => "documentsLibrary",
            What::Account => "userAccountInformation",
        }
    }
    /// The page of Windows about it.
    pub fn page(self) -> &'static str {
        match self {
            What::Camera => "privacy-webcam",
            What::Microphone => "privacy-microphone",
            What::Place => "privacy-location",
            What::Contacts => "privacy-contacts",
            What::Calendar => "privacy-calendar",
            What::Alerts => "privacy-notifications",
            What::Pictures => "privacy-pictures",
            What::Documents => "privacy-documents",
            What::Account => "privacy-accountinfo",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Right {
    pub what: What,
    /// For this user at all.
    pub on: bool,
    /// An administrator switched it off for everybody.
    pub barred: bool,
    /// For programs that do not come from the Store. Windows has one switch for all of them.
    pub desktop: Option<bool>,
    pub apps: Vec<App>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// The family of an app from the Store, or the file of a program.
    pub id: String,
    pub file: bool,
    pub on: bool,
    /// When it was last used, in seconds since 1970; `Some(0)`: it is right now.
    pub last: Option<i64>,
}
#[derive(Clone, Debug)]
pub enum Do {
    All(What, bool),
    Desktop(What, bool),
    App(What, String, bool),
}
fn allows(path: &str) -> Option<bool> {
    reg_text(HKEY_CURRENT_USER, path, "Value").map(|v| v == "Allow")
}
/// From when it was last stopped, and whether it has.
fn last(start: Option<u64>, stop: Option<u64>) -> Option<i64> {
    match (start.unwrap_or(0), stop.unwrap_or(0)) {
        (0, _) => None,
        (_, 0) => Some(0),
        (_, t) => Some((t / 10_000_000) as i64 - 11_644_473_600),
    }
}
pub fn look() -> Vec<Right> {
    What::ALL
        .into_iter()
        .filter_map(|what| {
            let p = format!(r"{STORE}\{}", what.key());
            let on = allows(&p)?;
            let time = |k: &str, n: &str| reg_bytes(HKEY_CURRENT_USER, k, n).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes);
            let used = |k: &str| last(time(k, "LastUsedTimeStart"), time(k, "LastUsedTimeStop"));
            let mut apps: Vec<App> = reg_keys(HKEY_CURRENT_USER, &p)
                .into_iter()
                .filter(|k| k != "NonPackaged" && !k.starts_with("windows.immersivecontrolpanel"))
                .filter_map(|k| {
                    let path = format!(r"{p}\{k}");
                    Some(App { on: allows(&path)?, last: used(&path), id: k, file: false })
                })
                .collect();
            let desk = format!(r"{p}\NonPackaged");
            let desktop = allows(&desk);
            apps.extend(reg_keys(HKEY_CURRENT_USER, &desk).into_iter().filter_map(|k| {
                let last = used(&format!(r"{desk}\{k}"))?;
                Some(App { on: desktop != Some(false), last: Some(last), id: k.replace('#', "\\"), file: true })
            }));
            apps.order_key(|a| (a.file, std::cmp::Reverse(if a.last == Some(0) { i64::MAX } else { a.last.unwrap_or(-1) }), a.id.to_lowercase()));
            Some(Right { what, on, barred: reg_text(HKEY_LOCAL_MACHINE, &p, "Value").is_some_and(|v| v == "Deny"), desktop, apps })
        })
        .collect()
}
pub fn change(d: &Do) -> bool {
    let set = |path: String, on: bool| -> Result<()> { reg_set_text(HKEY_CURRENT_USER, &path, "Value", if on { "Allow" } else { "Deny" }) };
    match d {
        Do::All(w, on) => set(format!(r"{STORE}\{}", w.key()), *on),
        Do::Desktop(w, on) => set(format!(r"{STORE}\{}\NonPackaged", w.key()), *on),
        Do::App(w, id, on) if !id.contains('\\') => set(format!(r"{STORE}\{}\{id}", w.key()), *on),
        _ => return false,
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn when_it_was_used() {
        assert_eq!(super::last(None, None), None);
        assert_eq!(super::last(Some(5), Some(0)), Some(0));
        assert_eq!(super::last(Some(5), Some(134_000_000_000_000_000)), Some(1_755_526_400));
    }
    #[test]
    fn windows_has_them() {
        // Somebody who has never seen the desktop, as on a build server, does not have them yet.
        let there = super::reg_keys(super::HKEY_CURRENT_USER, super::STORE);
        let v = super::look();
        for w in super::What::ALL {
            let known = there.iter().any(|k| k == w.key()) && super::allows(&format!(r"{}\{}", super::STORE, w.key())).is_some();
            assert_eq!(v.iter().any(|r| r.what == w), known, "{w:?} {there:?}");
        }
    }
}
