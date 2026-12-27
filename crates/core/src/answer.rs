//! A new computer: the file that answers the questions of Windows' own setup, and what moves from one computer to another.
//! It never touches a disk by itself: which one Windows goes on is asked, and so are the name, the network and the PIN.
use serde::{Deserialize, Serialize};

/// Where it lies on the stick, and what the setup looks for by itself.
pub const FILE: &str = "autounattend.xml";
/// The folder with everything of ours on it.
pub const OURS: &str = "Rancor";

#[derive(Clone, Debug, PartialEq)]
pub struct Stick {
    /// The language of Windows and of the keyboard, such as `pl-PL`.
    pub language: String,
    /// The time zone as Windows calls it; empty to leave it to Windows.
    pub zone: String,
    /// Not ask for advertising, tips and what is typed.
    pub quiet: bool,
}

fn safe(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.into(),
        })
        .collect()
}
/// Does this look like a language? Everything else would stop the setup.
pub fn is_language(s: &str) -> bool {
    let mut p = s.split('-');
    let letters = |s: Option<&str>, n: std::ops::RangeInclusive<usize>| s.is_some_and(|s| n.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()));
    letters(p.next(), 2..=3) && letters(p.next(), 2..=4) && p.count() <= 1
}
/// What the first sign-in does: find Rancor on the disk or on the stick, and put it in place. It waits for nothing.
fn first() -> String {
    let get = format!("for %d in (C D E F G H I J K) do @if exist %d:\\{OURS}\\rancor.exe (%d:\\{OURS}\\rancor.exe --moved-in & exit /b)");
    format!("cmd.exe /c \"{get}\"")
}
/// The whole file.
pub fn xml(s: &Stick) -> String {
    let part = |name: &str, inner: &str| {
        // Setups for both kinds of processor read the same file and take what is theirs.
        ["amd64", "arm64"]
            .map(|a| {
                format!("    <component name=\"{name}\" processorArchitecture=\"{a}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n{inner}    </component>\n")
            })
            .concat()
    };
    let l = safe(&s.language);
    let tongue = if is_language(&s.language) { format!("      <InputLocale>{l}</InputLocale>\n      <SystemLocale>{l}</SystemLocale>\n      <UserLocale>{l}</UserLocale>\n") } else { String::new() };
    let zone = if s.zone.is_empty() { String::new() } else { format!("      <TimeZone>{}</TimeZone>\n", safe(&s.zone)) };
    let oobe = format!(
        "      <OOBE>\n        <HideEULAPage>true</HideEULAPage>\n        <ProtectYourPC>{}</ProtectYourPC>\n      </OOBE>\n{zone}      <FirstLogonCommands>\n        <SynchronousCommand wcm:action=\"add\">\n          <Order>1</Order>\n          <CommandLine>{}</CommandLine>\n          <Description>Rancor</Description>\n        </SynchronousCommand>\n      </FirstLogonCommands>\n",
        if s.quiet { 3 } else { 1 },
        safe(&first())
    );
    let mut parts = String::new();
    if !tongue.is_empty() {
        parts += &part("Microsoft-Windows-International-Core", &tongue);
    }
    parts += &part("Microsoft-Windows-Shell-Setup", &oobe);
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Made by Rancor. Without this file the stick is as Microsoft made it. -->\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n  <settings pass=\"oobeSystem\">\n{parts}  </settings>\n</unattend>\n")
}

/// The folder with everything for the other computer, inside the one that was chosen.
pub const BOX: &str = "Rancor move";
pub const LIST: &str = "move.json";
/// What is in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Move {
    /// How it is laid out, for later.
    pub rancor: u32,
    pub made: i64,
    /// The name of the computer it comes from.
    pub from: String,
    pub apps: Vec<Had>,
    /// The folders in it, by the names below.
    pub folders: Vec<String>,
}
/// A program, and what the installer of Windows knows it by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Had {
    pub id: String,
    pub name: String,
}
/// Whose folders can go along. In the files they always have these names, whatever language Windows speaks.
pub const FOLDERS: [&str; 6] = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"];
impl Move {
    pub fn read(text: &str) -> Option<Move> {
        let mut m: Move = serde_json::from_str(text).ok().filter(|m: &Move| m.rancor == 1)?;
        // Whatever the file says, nothing else is ever put anywhere or installed.
        m.folders.retain(|f| FOLDERS.contains(&f.as_str()));
        m.apps.retain(|a| is_id(&a.id));
        Some(m)
    }
}
/// The installer's names are words with points between them; those of the shop are twelve letters and digits.
pub fn is_id(s: &str) -> bool {
    (3..=128).contains(&s.len()) && !s.starts_with('-') && s.chars().all(|c| c.is_alphanumeric() || "._-+".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stick() -> Stick {
        Stick { language: "pl-PL".into(), zone: "Central European Standard Time".into(), quiet: true }
    }
    #[test]
    fn the_answers() {
        let x = xml(&stick());
        assert_eq!(x.matches("<component ").count(), 4);
        assert_eq!(x.matches("<component ").count(), x.matches("</component>").count());
        assert!(x.contains("<UserLocale>pl-PL</UserLocale>") && x.contains("<ProtectYourPC>3</ProtectYourPC>"));
        // The quotes and signs of the command are safe in it.
        assert!(x.contains("rancor.exe --moved-in &amp; exit /b)&quot;</CommandLine>"));
        // Nothing in it may ever erase a disk, sign somebody in, or hold a password.
        for w in ["Disk", "Password", "AutoLogon", "Partition", "ProductKey", "Bypass"] {
            assert!(!x.contains(w), "{w}");
        }
    }
    #[test]
    fn every_tag_is_closed() {
        let x = xml(&Stick { language: "<bad>".into(), zone: "a & b <c>".into(), quiet: false });
        assert!(!x.contains("International") && x.contains("a &amp; b &lt;c&gt;"));
        let mut open: Vec<&str> = vec![];
        for t in x.split('<').skip(1).filter(|t| !t.starts_with(['?', '!'])) {
            let name = t.split(['>', ' ']).next().unwrap();
            match name.strip_prefix('/') {
                Some(n) => assert_eq!(open.pop(), Some(n)),
                None => open.push(name),
            }
        }
        assert!(open.is_empty());
    }
    #[test]
    fn languages() {
        for l in ["pl-PL", "en-US", "sr-Latn-RS", "es-419"] {
            assert!(is_language(l), "{l}");
        }
        for l in ["", "pl", "../x-y", "pl-PL;x"] {
            assert!(!is_language(l), "{l}");
        }
    }
    #[test]
    fn a_box_brings_only_what_it_may() {
        let m = Move {
            rancor: 1,
            made: 5,
            from: "A".into(),
            apps: vec![Had { id: "Mozilla.Firefox".into(), name: "Firefox".into() }, Had { id: "--source x".into(), name: "bad".into() }],
            folders: vec!["Music".into(), "..\\Windows".into()],
        };
        let r = Move::read(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!((r.apps.len(), r.folders.as_slice()), (1, ["Music".to_string()].as_slice()));
        assert!(Move::read("{}").is_none() && Move::read("").is_none());
        assert!(is_id("Notepad++.Notepad++") && is_id("9NBLGGH4NNS1") && !is_id("a b.c") && !is_id("-x.y"));
    }
}
