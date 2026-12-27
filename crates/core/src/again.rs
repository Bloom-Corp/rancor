//! What was open when Windows ended, to open it again; and whether to start at all after signing in.
use crate::tiling::Seat;
use serde::{Deserialize, Serialize};

/// One window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Open {
    pub seat: Seat,
    /// The program, for those that Windows knows by no name.
    pub exe: String,
    /// What the program itself wants to be started with after a restart. Browsers come back with their pages that way.
    pub args: String,
    /// The folder it shows.
    pub place: String,
    pub away: bool,
}
/// All of them, front to back, and in which session of Windows it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub signed: u64,
    /// When Windows was started, in seconds. The clock may have been set since, so it is only about right.
    pub booted: i64,
    pub list: Vec<Open>,
}
impl Session {
    /// Is it still the one in which this was written?
    pub fn is(&self, signed: u64, booted: i64) -> bool {
        self.signed == signed && (self.booted - booted).abs() < 600
    }
}

/// Is this a program to start by itself? Games are not, and neither is what somebody ran once to install something.
pub fn worth(exe: &str) -> bool {
    let e = exe.to_lowercase().replace('/', "\\");
    let name = e.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe");
    let once = ["setup", "install", "unins", "update", "msiexec"];
    let play = ["\\steamapps\\", "\\epic games\\", "\\gog galaxy\\games\\", "\\xboxgames\\", "\\riot games\\"];
    let system = ["taskmgr", "regedit", "mmc", "consent", "applicationframehost", "systemsettings"];
    !e.is_empty()
        && !e.contains("\\temp\\")
        && !e.contains("\\downloads\\")
        && !once.iter().any(|w| name.contains(w))
        && !play.iter().any(|p| e.contains(p) && !name.contains("launcher"))
        && !system.contains(&name)
}

/// One thing to be started.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// An app by its id.
    App(String),
    /// A program with what it asked for.
    Program(String, String),
    /// A folder, in Explorer or in ours.
    Folder(String, bool),
}
/// What has to be started for the windows that are not there. `there` says for each of them whether it is.
/// An app is started once, whatever number of windows it had; folders each.
pub fn starts(list: &[Open], there: &[bool], files: &str, explorer: &str) -> Vec<Start> {
    let mut v: Vec<Start> = vec![];
    // The last one first, so that the one that was in front comes last.
    for (o, _) in list.iter().zip(there).filter(|x| !x.1).rev() {
        let id = &o.seat.app;
        let ours = id == files;
        let s = if ours || id.eq_ignore_ascii_case(explorer) {
            if o.place.is_empty() {
                continue;
            }
            Start::Folder(o.place.clone(), ours)
        } else if !o.args.is_empty() && !o.exe.is_empty() {
            Start::Program(o.exe.clone(), o.args.clone())
        } else {
            Start::App(id.clone())
        };
        // Of a browser with three windows only one is started, and it brings the others along.
        let same = |a: &Start| match (a, &s) {
            (Start::Program(a, _), Start::Program(b, _)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        };
        if !v.iter().any(same) {
            v.push(s);
        }
    }
    v
}

/// What the program wrote down so that Windows starts it again: its own path is often in front of it.
pub fn arguments(line: &str, exe: &str) -> String {
    let l = line.trim();
    let rest = if let Some(r) = l.strip_prefix('"') {
        r.split_once('"').filter(|(p, _)| p.eq_ignore_ascii_case(exe)).map(|(_, r)| r)
    } else {
        l.get(..exe.len()).filter(|p| p.eq_ignore_ascii_case(exe)).map(|_| &l[exe.len()..])
    };
    rest.unwrap_or(l).trim().to_string()
}

/// How often it was started after signing in without getting through the first seconds.
pub const TRIES: u32 = 2;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    On,
    /// Shift was held.
    Held,
    /// It has failed too often.
    Failed,
}
pub fn go(shift: bool, failed: u32) -> Go {
    match (shift, failed >= TRIES) {
        (true, _) => Go::Held,
        (_, true) => Go::Failed,
        _ => Go::On,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open(app: &str, exe: &str, args: &str, place: &str) -> Open {
        Open { seat: Seat { app: app.into(), ..Default::default() }, exe: exe.into(), args: args.into(), place: place.into(), away: false }
    }
    #[test]
    fn sessions() {
        let s = Session { signed: 77, booted: 1000, list: vec![] };
        assert!(s.is(77, 1100));
        assert!(!s.is(78, 1000));
        assert!(!s.is(77, 90_000));
    }
    #[test]
    fn what_is_worth_starting() {
        for e in [r"C:\Program Files\Mozilla Firefox\firefox.exe", r"C:\Windows\notepad.exe", r"D:\Epic Games\Launcher\EpicGamesLauncher.exe"] {
            assert!(worth(e), "{e}");
        }
        for e in ["", r"C:\Users\a\AppData\Local\Temp\x.exe", r"C:\Users\a\Downloads\tool.exe", r"C:\x\VLC-Setup.exe", r"D:\Steam\steamapps\common\Game\game.exe", r"C:\Windows\System32\Taskmgr.exe"] {
            assert!(!worth(e), "{e}");
        }
    }
    #[test]
    fn each_app_once_and_the_front_one_last() {
        let list = [
            open("Code", "", "", ""),
            open("Browser", r"C:\b.exe", "--restore", ""),
            open("Browser", r"C:\B.exe", "--restore", ""),
            open("Files", "", "", r"C:\a"),
            open("Files", "", "", r"C:\b"),
            open("Files", "", "", ""),
            open("Notes", "", "", ""),
        ];
        let v = starts(&list, &[false, false, false, false, false, false, true], "Files", "Explorer");
        assert_eq!(v, [Start::Folder(r"C:\b".into(), true), Start::Folder(r"C:\a".into(), true), Start::Program(r"C:\B.exe".into(), "--restore".into()), Start::App("Code".into())]);
    }
    #[test]
    fn a_line_without_its_program() {
        assert_eq!(arguments(r#""C:\a b\x.exe" --go 1"#, r"c:\a b\X.exe"), "--go 1");
        assert_eq!(arguments(r"C:\x.exe --go", r"C:\x.exe"), "--go");
        assert_eq!(arguments("--restore-last-session", r"C:\x.exe"), "--restore-last-session");
        assert_eq!(arguments(r#""some text" -a"#, r"C:\x.exe"), r#""some text" -a"#);
        assert_eq!(arguments("ż", r"C:\x.exe"), "ż");
    }
    #[test]
    fn whether_to_start() {
        assert_eq!([go(false, 0), go(false, 1), go(false, 2), go(true, 0), go(true, 9)], [Go::On, Go::On, Go::Failed, Go::Held, Go::Held]);
    }
}
