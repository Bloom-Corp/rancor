//! What an agent's side and Rancor's side say to each other, one line of JSON each. The agent's side does nothing that Rancor
//! has not said yes to: it holds the rules, the list of what was done, and the key that stops everything.
use crate::hands::{Risk, Way};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "lowercase")]
pub enum Asked {
    /// Who it is, and the folder it works in.
    Hello {
        name: String,
        folder: String,
        pid: u32,
    },
    /// May this program be looked at, or used? `say` is what for, in the words the user will read.
    May {
        app: String,
        exe: String,
        name: String,
        window: isize,
        touch: bool,
        risk: Option<Risk>,
        say: String,
        /// All of it, so that a yes to one thing is no yes to another that reads the same.
        #[serde(default)]
        whole: String,
    },
    /// Which of these are open to it already?
    Ways {
        apps: Vec<(String, String)>,
    },
    /// It has this screen in the room.
    Room {
        screen: u32,
    },
    /// Done, or not.
    Did {
        name: String,
        say: String,
        ok: bool,
    },
    /// Something in plain words: "quiet until 3".
    Wish {
        text: String,
    },
    Files {
        what: Files,
    },
    /// Our own assistant has shown the user a plan with these programs in it, and they have said yes. `files`: it is about files too.
    Agreed {
        apps: Vec<(String, String)>,
        files: bool,
    },
    /// The agent does not want the answer any more to what this program of its asks.
    Never {
        pid: u32,
    },
    /// Take the last thing back that was done with files or with the settings.
    Undo,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Files {
    Move { paths: Vec<String>, to: String },
    Copy { paths: Vec<String>, to: String },
    Rename { path: String, name: String },
    Folder { to: String, name: String },
    Bin { paths: Vec<String> },
    Zip { paths: Vec<String>, to: String },
}
impl Files {
    pub fn paths(&self) -> Vec<&str> {
        match self {
            Files::Move { paths, .. } | Files::Copy { paths, .. } | Files::Bin { paths } | Files::Zip { paths, .. } => paths.iter().map(|p| p.as_str()).collect(),
            Files::Rename { path, .. } => vec![path],
            Files::Folder { .. } => vec![],
        }
    }
    fn to(&self) -> Option<&str> {
        match self {
            Files::Move { to, .. } | Files::Copy { to, .. } | Files::Folder { to, .. } | Files::Zip { to, .. } => Some(to),
            _ => None,
        }
    }
    /// `Err`: why this is not going to happen, whoever asks.
    pub fn sound(&self) -> Result<(), String> {
        let all = self.paths();
        if all.is_empty() && !matches!(self, Files::Folder { .. }) {
            return Err("no files".into());
        }
        if all.len() > 2000 {
            return Err("too many files at once".into());
        }
        for p in all.iter().copied().chain(self.to()) {
            whole(p)?;
        }
        for p in &all {
            if vital(p) {
                return Err(format!("{p} is needed by the computer, or is private. It stays where it is"));
            }
        }
        if let Some(to) = self.to().filter(|to| guarded(to)) {
            return Err(format!("nothing is put into {to} by agents: what lies there starts by itself, or belongs to Windows"));
        }
        // A new name can make something private, or something that starts by itself, as well as a new place can.
        let new = match self {
            Files::Rename { path, name } => path.rsplit_once('\\').map(|(d, _)| format!("{d}\\{name}")),
            Files::Folder { to, name } => Some(format!("{}\\{name}", to.trim_end_matches('\\'))),
            _ => None,
        };
        if new.is_some_and(|p| guarded(&p)) {
            return Err("that name is taken by the computer".into());
        }
        if let Files::Rename { name, .. } | Files::Folder { name, .. } = self {
            if name.trim().is_empty() || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.starts_with("..") || name.ends_with([' ', '.']) || name.contains(char::is_control) {
                return Err(format!("\"{name}\" is no name for a file"));
            }
        }
        Ok(())
    }
    /// The same with every path as `real` has it. The second one says whether it is a place to put things into.
    pub fn led(self, real: impl Fn(&str, bool) -> String) -> Files {
        let all = |v: Vec<String>| v.iter().map(|p| real(p, false)).collect::<Vec<_>>();
        match self {
            Files::Move { paths, to } => Files::Move { paths: all(paths), to: real(&to, true) },
            Files::Copy { paths, to } => Files::Copy { paths: all(paths), to: real(&to, true) },
            Files::Zip { paths, to } => Files::Zip { paths: all(paths), to: real(&to, true) },
            Files::Bin { paths } => Files::Bin { paths: all(paths) },
            Files::Rename { path, name } => Files::Rename { path: real(&path, false), name },
            Files::Folder { to, name } => Files::Folder { to: real(&to, true), name },
        }
    }
}
/// A path from the letter of a disk on, with nothing in it that leads elsewhere.
fn whole(p: &str) -> Result<(), String> {
    let b = p.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    // Windows forgives a point or a space at the end of a name, and two strokes in a row, so one place has many spellings.
    let odd = |x: &str| x.is_empty() || x.ends_with(['.', ' ']) || x.contains(char::is_control);
    if !drive || p.contains('/') || p.len() > 3 && p.strip_suffix('\\').unwrap_or(p).split('\\').any(odd) || p[2..].contains([':', '*', '?', '"', '<', '>', '|']) {
        return Err(format!("\"{p}\" is not a whole path such as C:\\Users\\me\\a.txt"));
    }
    Ok(())
}
/// Where keys are, what programs keep for themselves, and what starts by itself. `v` is in small letters.
fn private(v: &[&str]) -> bool {
    let secret = v.iter().any(|x| matches!(*x, ".ssh" | ".gnupg" | ".aws" | ".azure" | ".kube" | ".docker" | ".password-store" | ".rancor-keys" | "appdata" | "application data" | "local settings"));
    // T3 Code keeps projects there, beside its own things.
    let work = matches!(v, [_, "users", _, ".t3", "scratch" | "worktrees", _, ..]);
    // What begins with a point there is the settings of a program.
    secret || !work && matches!(v, [_, "users" | "documents and settings", _, x, ..] if x.starts_with('.') || x.starts_with("ntuser"))
}
/// Nothing is put here, though a file may be taken out of some of it.
fn guarded(p: &str) -> bool {
    let l = p.trim_end_matches('\\').to_lowercase();
    let v: Vec<&str> = l.split('\\').collect();
    let shell = v.windows(2).any(|w| w[0] == "documents" && matches!(w[1], "powershell" | "windowspowershell"));
    let home = matches!(v[..], [_, "users"] | [_, "users", _]);
    private(&v) || shell || home || system(&v) || v.contains(&".git")
}
fn system(v: &[&str]) -> bool {
    matches!(v, [_, "windows" | "program files" | "program files (x86)" | "programdata" | "documents and settings" | "recovery" | "$recycle.bin" | "system volume information" | "boot", ..])
}
/// Can an agent have this opened for it?
pub fn readable(p: &str) -> bool {
    whole(p).is_ok() && !private(&p.to_lowercase().split('\\').collect::<Vec<_>>())
}
/// A disk itself, Windows, or the folder of a person.
fn vital(p: &str) -> bool {
    let l = p.trim_end_matches('\\').to_lowercase();
    let v: Vec<&str> = l.split('\\').collect();
    let own = matches!(v[..], [_] | [_, "users"] | [_, "users", _] | [_, "users", _, "desktop" | "documents" | "downloads" | "pictures" | "music" | "videos"]);
    own || system(&v) || private(&v)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "lowercase")]
pub enum Told {
    Yes,
    No {
        why: String,
    },
    /// The user has not answered yet.
    Wait,
    Ways {
        ways: Vec<Way>,
    },
    Text {
        text: String,
    },
}

/// What the user has said about one program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// Its id, and what it is called.
    pub app: String,
    pub name: String,
    pub way: Way,
    /// Nothing is asked before something is sent, bought or deleted there.
    pub free: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hands {
    /// Agents may come along at all.
    pub on: bool,
    pub apps: Vec<Rule>,
    /// They may change the sound, the brightness, the profile and such.
    pub computer: bool,
    /// There is a room for them in the Linux part of Windows, and they may work in it.
    pub room: bool,
    /// Folders that are open in the room.
    pub folders: Vec<String>,
}
impl Default for Hands {
    fn default() -> Self {
        Hands { on: false, apps: vec![], computer: true, room: true, folders: vec![] }
    }
}
/// The files of the computer, among the programs.
pub const FILES: &str = "files";
/// The room, and a folder of Windows that is to be opened in it: this and its path.
pub const ROOM: &str = "room";
pub const FOLDER: &str = "folder:";
/// Can this folder be opened in the room at all?
pub fn shared(p: &str) -> Result<(), String> {
    whole(p)?;
    // The folder of a person has everything of theirs in it.
    if vital(p) {
        return Err(format!("{p} stays closed. Choose the folder of the project itself"));
    }
    Ok(())
}

/// What the user has to be asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// May it have this program?
    Program,
    /// May it do this one thing?
    Thing(Risk),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Yes,
    No(String),
    Ask(Question),
}
impl Hands {
    pub fn rule(&self, app: &str) -> Option<&Rule> {
        self.apps.iter().find(|r| r.app.eq_ignore_ascii_case(app))
    }
    /// `given`: the programs this agent was allowed until it leaves, and whether for more than looking.
    pub fn way(&self, app: &str, exe: &str, given: &HashSet<String>) -> Way {
        if crate::hands::closed(exe) || crate::hands::closed(app) {
            return Way::Never;
        }
        match self.rule(app).map(|r| r.way) {
            Some(Way::Never) => Way::Never,
            _ if given.contains(app) => Way::Use,
            w => w.unwrap_or_default(),
        }
    }
    pub fn may(&self, app: &str, exe: &str, name: &str, touch: bool, risk: Option<Risk>, given: &HashSet<String>) -> Verdict {
        match self.way(app, exe, given) {
            Way::Never => Verdict::No(format!("{name} is closed to agents. Do not try to get there in another way; tell the user what you need instead")),
            Way::Ask => Verdict::Ask(Question::Program),
            Way::Look if touch => Verdict::Ask(Question::Program),
            Way::Look => Verdict::Yes,
            Way::Use => match risk {
                Some(r) if touch && !self.rule(app).is_some_and(|x| x.free) => Verdict::Ask(Question::Thing(r)),
                _ => Verdict::Yes,
            },
        }
    }
    pub fn learn(&mut self, app: &str, name: &str, way: Way) {
        match self.apps.iter_mut().find(|r| r.app.eq_ignore_ascii_case(app)) {
            Some(r) => r.way = way,
            None => self.apps.push(Rule { app: app.into(), name: name.into(), way, free: false }),
        }
    }
}

/// One thing an agent has done, as it is kept in a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deed {
    pub at: i64,
    pub agent: String,
    pub app: String,
    pub say: String,
    pub ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn given(a: &[&str]) -> HashSet<String> {
        a.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn nothing_is_open_by_itself() {
        let h = Hands::default();
        assert!(!h.on);
        assert_eq!(h.may("notepad", "notepad.exe", "Notepad", false, None, &given(&[])), Verdict::Ask(Question::Program));
        assert_eq!(h.may("notepad", "notepad.exe", "Notepad", true, None, &given(&["notepad"])), Verdict::Yes);
        assert_eq!(h.may("notepad", "notepad.exe", "Notepad", true, Some(Risk::Send), &given(&["notepad"])), Verdict::Ask(Question::Thing(Risk::Send)));
    }
    #[test]
    fn what_the_user_said_counts() {
        let mut h = Hands::default();
        h.learn("a", "A", Way::Look);
        assert_eq!(h.may("A", "a.exe", "A", false, None, &given(&[])), Verdict::Yes);
        assert_eq!(h.may("a", "a.exe", "A", true, None, &given(&[])), Verdict::Ask(Question::Program));
        h.learn("a", "A", Way::Never);
        assert_eq!(h.apps.len(), 1);
        assert!(matches!(h.may("a", "a.exe", "A", false, None, &given(&["a"])), Verdict::No(_)), "never is never");
        h.learn("a", "A", Way::Use);
        h.apps[0].free = true;
        assert_eq!(h.may("a", "a.exe", "A", true, Some(Risk::Delete), &given(&[])), Verdict::Yes);
    }
    #[test]
    fn doors_that_stay_shut() {
        let mut h = Hands::default();
        h.learn("x", "Bitwarden", Way::Use);
        assert!(matches!(h.may("x", r"C:\p\Bitwarden.exe", "Bitwarden", false, None, &given(&["x"])), Verdict::No(_)));
    }
    #[test]
    fn only_whole_paths_and_nothing_vital() {
        let bin = |p: &str| Files::Bin { paths: vec![p.into()] }.sound();
        assert!(bin(r"C:\Users\me\Documents\a.txt").is_ok() && bin(r"D:\x").is_ok());
        for p in [
            "a.txt",
            r"C:\",
            r"C:\Windows\System32",
            r"C:\Users\me",
            r"C:\Users\me\Documents",
            r"C:\Users\me\AppData\Local\x",
            r"C:\Users\me\.ssh\id",
            r"C:\Program Files\x",
            r"C:\Users\me\a\..\..\b",
            r"\\server\x",
            r"C:/Users/me/x",
            r"C:\a:b",
            "C:\\a\\*",
            r"C:\Users\me.\.ssh",
            r"C:\Users\me\\.ssh",
            r"C:\Users\me \x",
            r"C:\Documents and Settings\me\x",
            r"C:\Users\me\.aws\credentials",
            r"C:\Users\me\.claude\x",
            r"D:\backup\.ssh",
        ] {
            assert!(bin(p).is_err(), "{p}");
        }
        assert!(Files::Move { paths: vec![r"C:\Users\me\Desktop\a".into()], to: r"C:\Users\me\Documents".into() }.sound().is_ok(), "into them is fine");
        let into = |to: &str| Files::Copy { paths: vec![r"D:\a.txt".into()], to: to.into() }.sound();
        assert!(into(r"D:\").is_ok() && into(r"C:\Users\me\Desktop").is_ok() && into(r"C:\code\x").is_ok());
        for p in [
            r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup",
            r"C:\Users\me\.ssh",
            r"C:\Users\me",
            r"C:\Windows",
            r"C:\code\.git\hooks",
            r"C:\Users\me\Documents\PowerShell",
        ] {
            assert!(into(p).is_err(), "{p}");
        }
        assert!(Files::Rename { path: r"C:\Users\me\x".into(), name: ".ssh".into() }.sound().is_err());
        assert!(Files::Folder { to: r"C:\code\x".into(), name: ".git".into() }.sound().is_err());
        assert!(readable(r"C:\Users\me\a.txt") && !readable(r"C:\Users\me\.ssh\id"));
        assert!(shared(r"C:\Users\me\code").is_ok() && shared(r"C:\Users\me").is_err() && shared(r"C:\Users\me\.config").is_err());
        assert!(shared(r"C:\Users\me\.t3\scratch\x").is_ok() && shared(r"C:\Users\me\.t3\userdata\x").is_err() && shared(r"C:\Users\me\.t3\scratch\x\.ssh").is_err());
        let f = Files::Move { paths: vec!["a".into()], to: "b".into() }.led(|p, to| format!("{p}{to}"));
        assert_eq!(f, Files::Move { paths: vec!["afalse".into()], to: "btrue".into() });
        assert!(Files::Rename { path: r"C:\a\b".into(), name: r"..\c".into() }.sound().is_err());
        assert!(Files::Bin { paths: vec![] }.sound().is_err());
    }
    #[test]
    fn it_arrives_as_it_was_sent() {
        let a = Asked::May { app: "a".into(), exe: "b".into(), name: "c".into(), window: 5, touch: true, risk: Some(Risk::Buy), say: "d\ne".into(), whole: String::new() };
        let s = serde_json::to_string(&a).unwrap();
        assert!(!s.contains('\n'));
        assert_eq!(serde_json::from_str::<Asked>(&s).unwrap(), a);
        let t = Told::Ways { ways: vec![Way::Never, Way::Use] };
        assert_eq!(serde_json::from_str::<Told>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
        assert_eq!(serde_json::from_str::<Asked>(&serde_json::to_string(&Asked::Undo).unwrap()).unwrap(), Asked::Undo);
    }
}
