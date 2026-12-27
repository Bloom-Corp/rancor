//! Alarms that ring although we are not running: Windows' own list of tasks starts us at the right
//! moment, and wakes the computer for it. Also the sounds, which Windows brings along.
use rancor_core::date::{self, Date};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows::core::*;
use windows::Win32::Media::Audio::*;

const FOLDER: &str = "Rancor";

fn tasks(args: &[&str]) -> bool {
    // Without a window of its own.
    Command::new("schtasks.exe").args(args).creation_flags(0x0800_0000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
fn name(id: u32) -> String {
    // A trial copy with a folder of its own does not touch the alarms of the real one.
    let own = if std::env::var_os("RANCOR_HOME").is_some() { "try " } else { "" };
    format!("{FOLDER}\\{own}alarm {id}")
}
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// `2026-12-25T07:00:00`.
fn stamp(at: i64) -> String {
    let s = at.rem_euclid(86400);
    format!("{}T{:02}:{:02}:{:02}", Date::of(at).key(), s / 3600, s / 60 % 60, s % 60)
}
fn xml(exe: &str, id: u32, at: i64, days: u8) -> String {
    let start = stamp(at);
    let trigger = if days == 0 {
        // Gone from the list a day after it has rung.
        format!("<TimeTrigger><StartBoundary>{start}</StartBoundary><EndBoundary>{}</EndBoundary><Enabled>true</Enabled></TimeTrigger>", stamp(at + date::Date::new(1970, 1, 2).at(0)))
    } else {
        const NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
        let days: String = NAMES.iter().enumerate().filter(|(i, _)| days & (1 << i) != 0).map(|(_, n)| format!("<{n}/>")).collect();
        format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByWeek><DaysOfWeek>{days}</DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek></CalendarTrigger>")
    };
    let (exe, words) = (escaped(exe), format!("--app clock ring:{id}"));
    let (exe, words) = match std::env::var("RANCOR_HOME") {
        // A trial copy finds its own folder again, and stays silent.
        Ok(home) => ("cmd.exe".into(), escaped(&format!("/c set \"RANCOR_HOME={home}\"&& set \"RANCOR_TEST=1\"&& start \"\" \"{exe}\" {words}"))),
        Err(_) => (exe, words),
    };
    let gone = if days == 0 { "<DeleteExpiredTaskAfter>PT0S</DeleteExpiredTaskAfter>" } else { "" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\"><Triggers>{trigger}</Triggers>\
         <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\
         <Settings>{gone}<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\
         <WakeToRun>true</WakeToRun><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>\
         <Actions Context=\"Author\"><Exec><Command>{exe}</Command><Arguments>{words}</Arguments></Exec></Actions></Task>"
    )
}
/// Ring at this local moment, or from then on on these days of the week. Blocks for a moment.
pub fn set(id: u32, at: i64, days: u8) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let text = xml(&exe.to_string_lossy(), id, at, days);
    let file = std::env::temp_dir().join(format!("rancor-alarm-{}-{id}.xml", std::process::id()));
    let bytes: Vec<u8> = std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(|u: u16| u.to_le_bytes()).collect();
    if std::fs::write(&file, bytes).is_err() {
        return false;
    }
    let ok = tasks(&["/create", "/f", "/tn", &name(id), "/xml", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(file);
    ok
}
pub fn forget(id: u32) {
    tasks(&["/delete", "/f", "/tn", &name(id)]);
}
/// All of them, when the program goes for good. Only Windows can say which there still are.
pub fn forget_all() {
    let Ok(out) = Command::new("schtasks.exe").args(["/query", "/fo", "csv", "/nh", "/tn", "\\Rancor\\"]).creation_flags(0x0800_0000).stdin(Stdio::null()).stderr(Stdio::null()).output() else {
        return;
    };
    for id in String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split('"').nth(1)?.strip_prefix("\\Rancor\\alarm ")?.parse().ok()) {
        forget(id);
    }
}

/// The files with sounds for alarms that are on this computer, and what to call them.
pub fn sounds() -> Vec<String> {
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("Media");
    let of = |kind: &str| (1..=10).map(|n| dir.join(format!("{kind}{n:02}.wav"))).filter(|p| p.exists()).map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
    let mut v = of("Alarm");
    v.extend(of("Ring"));
    v
}
/// Play a file once, or over and over. `None`: be quiet.
pub fn play(file: Option<&str>, over: bool) {
    // A trial makes no noise.
    let file = file.filter(|_| std::env::var_os("RANCOR_TEST").is_none());
    unsafe {
        let _ = match file {
            Some(f) => PlaySoundW(&HSTRING::from(f), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT | if over { SND_LOOP } else { SND_FLAGS(0) }),
            None => PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_windows_is_told() {
        let at = Date::new(2026, 12, 28).at(425);
        let once = xml("C:\\A & B\\rancor.exe", 3, at, 0);
        assert!(once.contains("<StartBoundary>2026-12-28T07:05:00<") && once.contains("<EndBoundary>2026-12-29T07:05:00<") && once.contains("A &amp; B") && once.contains("ring:3"));
        let week = xml("r", 3, at, 0b0100001);
        assert!(week.contains("<Monday/><Saturday/>") && !week.contains("EndBoundary"));
    }
}
