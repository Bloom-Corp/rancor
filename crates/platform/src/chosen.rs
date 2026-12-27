//! What is chosen in a window of Explorer.
use crate::util::{hwnd, id, take};
use windows::core::Interface;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

/// Is this one of its windows?
pub fn explorer(h: isize) -> bool {
    let mut b = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd(h), &mut b) }.max(0) as usize;
    matches!(String::from_utf16_lossy(&b[..n]).as_str(), "CabinetWClass" | "ExploreWClass")
}
/// Every file and folder that is chosen there. May take a moment, and wants `util::thread_alone`.
pub fn files(h: isize) -> Vec<String> {
    let read = || unsafe {
        let Some((_, view)) = tab(h)? else { return Ok(vec![]) };
        let Ok(chosen) = view.cast::<IFolderView2>()?.GetSelection(false) else { return Ok(vec![]) };
        let n = chosen.GetCount()?.min(2000);
        windows::core::Result::Ok((0..n).filter_map(|i| chosen.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take)).collect())
    };
    read().unwrap_or_default()
}
/// The folder it shows; nothing for places that are none, such as the bin. Wants the same.
pub fn folder(h: isize) -> Option<String> {
    unsafe {
        let url = tab(h).ok()??.0.LocationURL().ok()?;
        let (mut b, mut n) = ([0u16; 2048], 2048u32);
        PathCreateFromUrlW(&windows::core::HSTRING::from(url.to_string()), windows::core::PWSTR(b.as_mut_ptr()), &mut n, 0).ok()?;
        Some(crate::util::text(&b)).filter(|p| p.contains(":\\") || p.starts_with("\\\\"))
    }
}
/// The tab of this window that is to be seen.
unsafe fn tab(h: isize) -> windows::core::Result<Option<(IWebBrowser2, IShellView)>> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        for i in 0..all.Count()? {
            // The tabs of a window are all in here, with the same window. The one that is to be seen has a view that is.
            let Ok(d) = all.Item(&VARIANT::from(i)) else { continue };
            let Ok(w) = d.cast::<IWebBrowser2>() else { continue };
            if w.HWND().map(|x| x.0) != Ok(id(hwnd(h))) {
                continue;
            }
            let sp: windows::Win32::System::Com::IServiceProvider = w.cast()?;
            let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            if !view.GetWindow().is_ok_and(|v| windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(v).as_bool()) {
                continue;
            }
            return Ok(Some((w, view)));
        }
        Ok(None)
    }
}
