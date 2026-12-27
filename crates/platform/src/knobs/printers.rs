//! Printers: which there are, which is used, and what waits in front of them.
use crate::util::*;
use rancor_core::order::Order as _;
use windows::core::*;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printers {
    pub all: Vec<Printer>,
    /// Windows takes the one that was used last.
    pub by_itself: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printer {
    pub name: String,
    pub main: bool,
    /// So many papers wait.
    pub jobs: u32,
    pub offline: bool,
    pub paused: bool,
    /// Paper, ink or something else is missing.
    pub trouble: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    Main(String),
    ByItself(bool),
    Queue(String),
    How(String),
    Test(String),
    Remove(String),
}
const WINDOWS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Windows";

pub fn look() -> Printers {
    Printers { all: all().unwrap_or_default(), by_itself: reg_u32(HKEY_CURRENT_USER, WINDOWS, "LegacyDefaultPrinterMode") != Some(1) }
}
fn all() -> Result<Vec<Printer>> {
    unsafe {
        let what = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut n, mut count) = (0, 0);
        let _ = EnumPrintersW(what, None, 2, None, &mut n, &mut count);
        let mut b = vec![0u64; n as usize / 8 + 1];
        let bytes = std::slice::from_raw_parts_mut(b.as_mut_ptr() as *mut u8, n as usize);
        EnumPrintersW(what, None, 2, Some(bytes), &mut n, &mut count)?;
        let mut d = [0u16; 512];
        let mut len = 512;
        let main = if GetDefaultPrinterW(Some(PWSTR(d.as_mut_ptr())), &mut len).as_bool() { text(&d) } else { String::new() };
        let all = std::slice::from_raw_parts(b.as_ptr() as *const PRINTER_INFO_2W, count as usize);
        let mut v: Vec<Printer> = all
            .iter()
            .map(|p| {
                let name = p.pPrinterName.to_string().unwrap_or_default();
                let is = |s: u32| p.Status & s != 0;
                Printer {
                    main: name == main,
                    name,
                    jobs: p.cJobs,
                    offline: p.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 || is(PRINTER_STATUS_OFFLINE),
                    paused: is(PRINTER_STATUS_PAUSED),
                    trouble: is(PRINTER_STATUS_ERROR | PRINTER_STATUS_PAPER_JAM | PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_NO_TONER | PRINTER_STATUS_DOOR_OPEN),
                }
            })
            .collect();
        v.order_key(|p| (!p.main, p.name.to_lowercase()));
        Ok(v)
    }
}
pub fn change(d: &Do) -> bool {
    // The windows of the driver; Windows shows them.
    let ui = |how: &str, n: &str| run("rundll32.exe", &format!("printui.dll,PrintUIEntry {how} /n \"{}\"", n.replace('"', "")), false);
    match d {
        Do::Main(n) => {
            // Else Windows takes another one with the next paper.
            let _ = reg_set_u32(HKEY_CURRENT_USER, WINDOWS, "LegacyDefaultPrinterMode", 1);
            unsafe { SetDefaultPrinterW(&HSTRING::from(n)).as_bool() }
        }
        Do::ByItself(on) => reg_set_u32(HKEY_CURRENT_USER, WINDOWS, "LegacyDefaultPrinterMode", !*on as u32).is_ok(),
        Do::Queue(n) => ui("/o", n),
        Do::How(n) => ui("/e", n),
        Do::Test(n) => ui("/k", n),
        Do::Remove(n) => unsafe {
            let mut h = PRINTER_HANDLE::default();
            let how = PRINTER_DEFAULTSW { DesiredAccess: PRINTER_ALL_ACCESS, ..Default::default() };
            let ok = OpenPrinterW(&HSTRING::from(n), &mut h, Some(&how)).is_ok();
            let ok = ok && DeletePrinter(h).is_ok();
            let _ = ClosePrinter(h);
            ok
        },
    }
}
