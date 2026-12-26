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
    unsafe { look(h) }.unwrap_or_default()
}
unsafe fn look(h: isize) -> windows::core::Result<Vec<String>> {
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
            let Ok(chosen) = view.cast::<IFolderView2>()?.GetSelection(false) else { return Ok(vec![]) };
            let n = chosen.GetCount()?.min(2000);
            return Ok((0..n).filter_map(|i| chosen.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take)).collect());
        }
        Ok(vec![])
    }
}
