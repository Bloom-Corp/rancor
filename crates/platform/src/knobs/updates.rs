//! The updates of Windows: which wait, which came, and when they may.
use crate::helper::{ask, Job};
use crate::util::*;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::UpdateAgent::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updates {
    /// `None`: Windows was not asked yet, or did not answer.
    pub waiting: Option<Vec<Update>>,
    pub came: Vec<(String, i64, bool)>,
    pub restart: bool,
    pub when: When,
}
/// What is known at once. The rest takes Windows up to a minute.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct When {
    /// Until when nothing comes, in seconds since 1970.
    pub paused: Option<i64>,
    /// Between these hours the computer does not restart by itself.
    pub hours: (u32, u32),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub title: String,
    pub size: u64,
    pub here: bool,
    /// It is only a driver or something one can do without.
    pub extra: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    /// Ask again.
    Look,
    /// For so many days; 0: go on.
    Pause(u32),
    Hours(u32, u32),
}
const SET: &str = r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings";

fn paused() -> Option<i64> {
    let t = reg_text(HKEY_LOCAL_MACHINE, SET, "PauseUpdatesExpiryTime")?;
    rancor_core::date::iso(&t).filter(|t| *t > now())
}
pub fn when() -> When {
    let hour = |n: &str, or| reg_u32(HKEY_LOCAL_MACHINE, SET, n).filter(|h| *h < 24).unwrap_or(or);
    When { paused: paused(), hours: (hour("ActiveHoursStart", 8), hour("ActiveHoursEnd", 17)) }
}
pub fn look() -> Updates {
    let found = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        found()
    };
    let (waiting, came, restart) = found.unwrap_or_default();
    Updates { waiting, came, restart, when: when() }
}
type Found = (Option<Vec<Update>>, Vec<(String, i64, bool)>, bool);
unsafe fn found() -> Result<Found> {
    let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL)?;
    session.SetClientApplicationID(&BSTR::from("Rancor"))?;
    let s = session.CreateUpdateSearcher()?;
    let mut came = vec![];
    let n = s.GetTotalHistoryCount()?.min(20);
    if n > 0 {
        let h = s.QueryHistory(0, n)?;
        for i in 0..h.Count()? {
            let e = h.get_Item(i)?;
            // Days since the end of 1899.
            let t = ((e.Date()? - 25569.0) * 86400.0) as i64;
            came.push((e.Title()?.to_string(), t, e.ResultCode()? == orcSucceeded || e.ResultCode()? == orcSucceededWithErrors));
        }
    }
    let info: ISystemInformation = CoCreateInstance(&SystemInformation, None, CLSCTX_ALL)?;
    let restart = info.RebootRequired()?.as_bool();
    let search = || -> Result<Vec<Update>> {
        let r = s.Search(&BSTR::from("IsInstalled=0 and IsHidden=0"))?.Updates()?;
        (0..r.Count()?)
            .map(|i| {
                let u = r.get_Item(i)?;
                let size = u.MaxDownloadSize()?;
                let size = size.Anonymous2.Anonymous.Lo32 as u64 | (size.Anonymous2.Anonymous.Mid32 as u64) << 32;
                let driver = u.Type()? == utDriver;
                Ok(Update { title: u.Title()?.to_string(), size, here: u.IsDownloaded()?.as_bool(), extra: driver || !u.AutoSelectOnWebSites()?.as_bool() })
            })
            .collect()
    };
    Ok((search().ok(), came, restart))
}
pub fn change(d: &Do) -> bool {
    match d {
        Do::Look => true,
        Do::Pause(days) => ask(&[Job::Pause(*days)]),
        Do::Hours(a, b) => ask(&[Job::Hours(*a, *b)]),
    }
}
/// For the helper: the same values the settings of Windows write.
pub(crate) fn pause(days: u32) -> bool {
    const ALL: [(&str, bool); 6] = [
        ("PauseUpdatesStartTime", false),
        ("PauseUpdatesExpiryTime", true),
        ("PauseFeatureUpdatesStartTime", false),
        ("PauseFeatureUpdatesEndTime", true),
        ("PauseQualityUpdatesStartTime", false),
        ("PauseQualityUpdatesEndTime", true),
    ];
    if days == 0 {
        ALL.iter().for_each(|v| reg_delete(HKEY_LOCAL_MACHINE, SET, v.0));
        return true;
    }
    let from = now();
    // Windows allows five weeks at once.
    let to = from + days.min(35) as i64 * 86400;
    ALL.iter().all(|(n, end)| reg_set_text(HKEY_LOCAL_MACHINE, SET, n, &rancor_core::date::to_iso(if *end { to } else { from })).is_ok())
}
pub(crate) fn hours(a: u32, b: u32) -> bool {
    a < 24 && b < 24 && a != b && reg_set_u32(HKEY_LOCAL_MACHINE, SET, "ActiveHoursStart", a).is_ok() && reg_set_u32(HKEY_LOCAL_MACHINE, SET, "ActiveHoursEnd", b).is_ok()
}
