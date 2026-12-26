//! Disks that come and go: sticks, cards, disks on a cable.
use crate::stats::Disk;
use crate::util::text;
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::IO::DeviceIoControl;

const REMOVABLE: u32 = 2;
const FIXED: u32 = 3;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// Without any rights it can still be asked what it is.
fn device(path: &str, rights: u32) -> Option<Handle> {
    unsafe { CreateFileW(&HSTRING::from(path), rights, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) }.ok().map(Handle)
}
fn ask<I, O: Default>(h: &Handle, what: u32, i: Option<&I>) -> Option<O> {
    let (mut o, mut n) = (O::default(), 0);
    unsafe { DeviceIoControl(h.0, what, i.map(|i| i as *const I as _), size_of::<I>() as u32 * i.is_some() as u32, Some(&mut o as *mut O as _), size_of::<O>() as u32, Some(&mut n), None) }
        .ok()
        .map(|_| o)
}
/// The number Windows gives to the whole device a volume is on.
fn number(h: &Handle) -> Option<u32> {
    ask::<(), STORAGE_DEVICE_NUMBER>(h, IOCTL_STORAGE_GET_DEVICE_NUMBER, None).map(|n| n.DeviceNumber)
}
fn on_a_cable(h: &Handle) -> bool {
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    ask::<_, STORAGE_DEVICE_DESCRIPTOR>(h, IOCTL_STORAGE_QUERY_PROPERTY, Some(&q)).is_some_and(|d| [BusTypeUsb, BusType1394, BusTypeSd, BusTypeMmc].contains(&d.BusType))
}

/// This drive, if there is anything in it; and whether it can be taken out.
pub fn look(letter: char) -> Option<(Disk, bool)> {
    unsafe {
        let root = HSTRING::from(format!("{letter}:\\"));
        let kind = GetDriveTypeW(&root);
        if !matches!(kind, REMOVABLE | FIXED) {
            return None;
        }
        // Windows would ask for a card to be put into an empty slot.
        let mut was = THREAD_ERROR_MODE::default();
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut was));
        let (mut free, mut total) = (0u64, 0u64);
        let there = GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).is_ok() && total > 0;
        let mut b = [0u16; 64];
        let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
        let _ = SetThreadErrorMode(was, None);
        there.then(|| (Disk { letter, label: text(&b), free, total }, kind == REMOVABLE || device(&format!(r"\\.\{letter}:"), 0).is_some_and(|h| on_a_cable(&h))))
    }
}
/// All of them, and which can be taken out.
pub fn all() -> Vec<(Disk, bool)> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32).filter(|i| mask & (1 << i) != 0).filter_map(|i| look((b'A' + i as u8) as char)).collect()
}

/// The device with this number, as the tree of devices knows it, and what it is plugged into.
fn plugged(number_of: u32) -> Option<(u32, u32)> {
    unsafe {
        let all = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_DISK), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let mut found = None;
        for i in 0.. {
            let mut d = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(all, None, &GUID_DEVINTERFACE_DISK, i, &mut d).is_err() {
                break;
            }
            let mut n = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(all, &d, None, 0, Some(&mut n), None);
            if n < 8 {
                continue;
            }
            // Of four byte units, so that it lies as the structure wants it.
            let mut b = vec![0u32; (n as usize).div_ceil(4)];
            let p = b.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*p).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut who = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(all, &d, Some(p), n, None, Some(&mut who)).is_err() {
                continue;
            }
            let path = PCWSTR(&raw const (*p).DevicePath as *const u16).to_string().unwrap_or_default();
            if device(&path, 0).and_then(|h| number(&h)) == Some(number_of) {
                let mut up = 0;
                found = (CM_Get_Parent(&mut up, who.DevInst, 0) == CR_SUCCESS).then_some((who.DevInst, up));
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(all);
        found
    }
}
/// Everything is written and it can be pulled out; or who still needs it, as far as Windows says. Takes a moment.
pub fn eject(letter: char) -> std::result::Result<(), String> {
    let not = || Err(String::new());
    let volume = format!(r"\\.\{letter}:");
    let Some(n) = device(&volume, 0).and_then(|h| number(&h)) else { return not() };
    let Some((_, up)) = plugged(n) else { return not() };
    if let Some(h) = device(&volume, (GENERIC_READ | GENERIC_WRITE).0) {
        unsafe {
            let _ = FlushFileBuffers(h.0);
        }
    }
    let mut who = String::new();
    // It often takes a second try, when somebody has only had a look.
    for t in 0..3 {
        if t > 0 {
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        let (mut veto, mut b) = (PNP_VETO_TYPE::default(), [0u16; 260]);
        if unsafe { CM_Request_Device_EjectW(up, Some(&mut veto), Some(&mut b), 0) } == CR_SUCCESS && veto == PNP_VetoTypeUnknown {
            return Ok(());
        }
        who = text(&b);
    }
    // A card in a slot that stays: only the card goes.
    if let Some(h) = device(&volume, (GENERIC_READ | GENERIC_WRITE).0).filter(|_| unsafe { GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) } == REMOVABLE) {
        let go = |what| unsafe { DeviceIoControl(h.0, what, None, 0, None, 0, None, None) }.is_ok();
        if go(FSCTL_LOCK_VOLUME) && go(FSCTL_DISMOUNT_VOLUME) && go(IOCTL_STORAGE_EJECT_MEDIA) {
            return Ok(());
        }
    }
    Err(who)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_disk_of_windows_stays() {
        let own = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        let d = all().into_iter().find(|d| d.0.letter == own).unwrap();
        assert!(d.0.total > d.0.free && !d.1);
        // The way to the device is found; nothing is asked of it.
        let n = number(&device(&format!(r"\\.\{own}:"), 0).unwrap()).unwrap();
        assert!(plugged(n).is_some_and(|(a, b)| a != 0 && b != 0 && a != b));
        assert!(plugged(4711).is_none());
    }
}
