//! What a second screen shows: the same, more, or nothing.
use rancor_core::order::Order as _;
use windows::Win32::Devices::Display::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Own,
    Same,
    More,
    Other,
}
impl Way {
    pub const ALL: [Way; 4] = [Way::Own, Way::Same, Way::More, Way::Other];
}

fn ask(what: QUERY_DISPLAY_CONFIG_FLAGS, topology: Option<&mut DISPLAYCONFIG_TOPOLOGY_ID>) -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        if GetDisplayConfigBufferSizes(what, &mut n, &mut m).is_err() {
            return vec![];
        }
        let (mut p, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize]);
        if QueryDisplayConfig(what, &mut n, p.as_mut_ptr(), &mut m, modes.as_mut_ptr(), topology.map(|t| t as *mut _)).is_err() {
            return vec![];
        }
        p.truncate(n as usize);
        p
    }
}
/// How many screens are connected, whether or not they show anything.
pub fn screens() -> usize {
    let mut v: Vec<(u32, i32, u32)> =
        ask(QDC_ALL_PATHS, None).iter().filter(|p| p.targetInfo.targetAvailable.as_bool()).map(|p| (p.targetInfo.adapterId.LowPart, p.targetInfo.adapterId.HighPart, p.targetInfo.id)).collect();
    v.order();
    v.dedup();
    v.len()
}
pub fn now() -> Option<Way> {
    let mut t = DISPLAYCONFIG_TOPOLOGY_ID::default();
    ask(QDC_DATABASE_CURRENT, Some(&mut t));
    match t {
        DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Way::Own),
        DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Way::Same),
        DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Way::More),
        DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Way::Other),
        _ => None,
    }
}
/// Takes a second or two, while the screens go dark.
pub fn set(w: Way) -> bool {
    let to = match w {
        Way::Own => SDC_TOPOLOGY_INTERNAL,
        Way::Same => SDC_TOPOLOGY_CLONE,
        Way::More => SDC_TOPOLOGY_EXTEND,
        Way::Other => SDC_TOPOLOGY_EXTERNAL,
    };
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | to) == 0 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn there_is_one() {
        assert!(super::screens() >= 1);
        let _ = super::now();
    }
}
