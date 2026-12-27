//! Language, how numbers and times are written, the country and the time zone.
use crate::helper::{ask, Job};
use crate::util::*;
use rancor_core::order::Order as _;
use windows::core::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    /// The language Windows speaks, and that of numbers and dates.
    pub speaks: String,
    pub writes: String,
    pub country: String,
    /// All there are: the letters and the name.
    pub countries: Vec<(String, String)>,
    /// 24 hours.
    pub long_day: bool,
    /// 0 is Monday.
    pub first_day: u32,
    pub metric: bool,
    /// How a date is written, and in which ways it can be: the pattern and what comes of it today.
    pub date: String,
    pub dates: Vec<(String, String)>,
    pub zone: String,
    /// What Windows calls it, and what it says there.
    pub zones: Vec<(String, String)>,
    /// The clock is set over the internet; the zone by the place.
    pub by_net: bool,
    pub by_place: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    LongDay(bool),
    FirstDay(u32),
    Metric(bool),
    Date(String),
    Country(String),
    Zone(String),
    ByNet(bool),
    ByPlace(bool),
    /// Set the clock now.
    Sync,
}
const ZONES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones";

/// `None`: the user's own way of writing.
fn locale(name: PCWSTR, what: u32) -> String {
    let mut b = [0u16; 256];
    unsafe { GetLocaleInfoEx(name, what, Some(&mut b)) };
    text(&b)
}
fn own(what: u32) -> String {
    let mut b = [0u16; 256];
    unsafe { GetLocaleInfoW(LOCALE_USER_DEFAULT, what, Some(&mut b)) };
    text(&b)
}
fn geo(code: &str, what: SYSGEOTYPE) -> String {
    let mut b = [0u16; 128];
    unsafe { GetGeoInfoEx(&HSTRING::from(code), what, Some(&mut b)) };
    text(&b)
}
unsafe extern "system" fn each_country(code: PCWSTR, to: LPARAM) -> BOOL {
    let v = &mut *(to.0 as *mut Vec<(String, String)>);
    let code = code.to_string().unwrap_or_default();
    let name = if geo(&code, GEO_FRIENDLYNAME).is_empty() { String::new() } else { crate::library::land(&code) };
    if !name.is_empty() {
        v.push((code, name));
    }
    true.into()
}
unsafe extern "system" fn each_date(pattern: PCWSTR, _: u32, to: LPARAM) -> BOOL {
    let v = &mut *(to.0 as *mut Vec<(String, String)>);
    let p = pattern.to_string().unwrap_or_default();
    if !v.iter().any(|x| x.0 == p) {
        v.push((p.clone(), today(&p)));
    }
    true.into()
}
fn today(pattern: &str) -> String {
    let mut b = [0u16; 80];
    unsafe { GetDateFormatEx(PCWSTR::null(), Default::default(), None, &HSTRING::from(pattern), Some(&mut b), None) };
    text(&b)
}
use windows::Win32::Foundation::LPARAM;

pub fn look() -> Region {
    let speaks = unsafe {
        let (mut n, mut len) = (0, 256);
        let mut b = [0u16; 256];
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(PWSTR(b.as_mut_ptr())), &mut len);
        locale(PCWSTR(b.as_ptr()), LOCALE_SLOCALIZEDLANGUAGENAME)
    };
    let mut code = [0u16; 16];
    unsafe { GetUserDefaultGeoName(&mut code) };
    let (mut countries, mut dates) = (vec![], vec![]);
    let date = own(LOCALE_SSHORTDATE);
    unsafe {
        let _ = EnumSystemGeoNames(GEOCLASS_NATION.0 as u32, Some(each_country), LPARAM(&mut countries as *mut _ as isize));
        dates.push((date.clone(), today(&date)));
        let _ = EnumDateFormatsExEx(Some(each_date), PCWSTR::null(), DATE_SHORTDATE, LPARAM(&mut dates as *mut _ as isize));
    }
    countries.order_key(|c: &(String, String)| c.1.to_lowercase());
    dates.truncate(12);
    let mut zones: Vec<(String, String)> = reg_keys(HKEY_LOCAL_MACHINE, ZONES)
        .into_iter()
        .filter_map(|k| {
            let says = reg_text(HKEY_LOCAL_MACHINE, &format!(r"{ZONES}\{k}"), "Display")?;
            Some((k, says))
        })
        .collect();
    zones.order_key(|z| z.1.clone());
    Region {
        speaks,
        writes: own(LOCALE_SLOCALIZEDDISPLAYNAME),
        country: crate::library::land(&text(&code)),
        countries,
        long_day: own(LOCALE_STIMEFORMAT).contains('H'),
        first_day: own(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(0),
        metric: own(LOCALE_IMEASURE) == "0",
        date,
        dates,
        zone: zone(),
        zones,
        by_net: reg_text(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\W32Time\Parameters", "Type").is_some_and(|t| t != "NoSync"),
        by_place: reg_u32(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\tzautoupdate", "Start") == Some(3),
    }
}
/// The name of the zone the clock runs by.
fn zone() -> String {
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    unsafe { GetDynamicTimeZoneInformation(&mut z) };
    text(&z.TimeZoneKeyName)
}
pub fn change(d: &Do) -> bool {
    let set = |what: u32, to: &str| unsafe { SetLocaleInfoW(LOCALE_USER_DEFAULT, what, &HSTRING::from(to)) }.is_ok();
    let ok = match d {
        Do::LongDay(on) => {
            let (long, short) = if *on { ("HH:mm:ss", "HH:mm") } else { ("h:mm:ss tt", "h:mm tt") };
            set(LOCALE_STIMEFORMAT, long) && set(LOCALE_SSHORTTIME, short)
        }
        Do::FirstDay(n) => set(LOCALE_IFIRSTDAYOFWEEK, &n.to_string()),
        Do::Metric(on) => set(LOCALE_IMEASURE, if *on { "0" } else { "1" }),
        Do::Date(p) => set(LOCALE_SSHORTDATE, p),
        Do::Country(c) => unsafe { SetUserGeoName(&HSTRING::from(c)) }.is_ok(),
        Do::Zone(z) => return super::quiet("tzutil.exe", &["/s", z]),
        Do::ByNet(on) => return ask(&[Job::ByNet(*on)]),
        Do::ByPlace(on) => return ask(&[Job::ByPlace(*on)]),
        Do::Sync => return ask(&[Job::Sync]),
    };
    crate::system::tell("intl");
    ok
}
/// For the helper: these need an administrator.
pub(crate) fn by_net(on: bool) -> bool {
    let ok = reg_set_text(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\W32Time\Parameters", "Type", if on { "NTP" } else { "NoSync" }).is_ok();
    if on {
        sync();
    }
    ok
}
pub(crate) fn by_place(on: bool) -> bool {
    reg_set_u32(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\tzautoupdate", "Start", if on { 3 } else { 4 }).is_ok()
}
pub(crate) fn sync() -> bool {
    // It is there already when it runs.
    super::quiet("net.exe", &["start", "w32time"]);
    super::quiet("w32tm.exe", &["/config", "/update"]) & super::quiet("w32tm.exe", &["/resync", "/force"])
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_is_found() {
        let r = super::look();
        assert!(r.countries.len() > 200 && r.countries.iter().any(|c| c.0 == "PL"), "{}", r.countries.len());
        assert!(r.zones.len() > 100 && r.zones.iter().any(|z| z.0 == r.zone), "{}", r.zone);
        assert!(!r.speaks.is_empty() && !r.writes.is_empty() && !r.country.is_empty());
        assert!(r.dates.iter().any(|d| d.0 == r.date && d.1.contains(|c: char| c.is_ascii_digit())));
    }
}
