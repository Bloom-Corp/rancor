//! What a program leaves behind when it is uninstalled: folders with its settings and its cache. Nothing says to whom a
//! folder belongs, only its name does. So those that others use too are never offered, and where the name is only similar
//! the user decides.
use crate::search::fold;

/// A program, gone or still there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub name: String,
    pub maker: String,
    /// The name of its file, without the ending.
    pub stem: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    Yes,
    /// It looks like it. Not ticked before the user does it.
    Maybe,
}

/// Letters and digits only, without what stands in brackets and without versions: `7-Zip 24.08 (x64)` → `7zip`.
pub fn key(name: &str) -> String {
    let (mut s, mut deep) = (String::new(), 0);
    for c in name.chars() {
        match c {
            '(' | '[' => deep += 1,
            ')' | ']' if deep > 0 => deep -= 1,
            c if deep == 0 => s.extend(fold(c).to_lowercase()),
            _ => {}
        }
    }
    let version = |w: &str| {
        let v = w.trim_start_matches('v');
        v.contains('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.') || ["x64", "x86", "64-bit", "32-bit", "version"].contains(&w)
    };
    s.split_whitespace().filter(|w| !version(w)).flat_map(str::chars).filter(|c| c.is_alphanumeric()).collect()
}

/// Folders that belong to Windows, to drivers or to everybody. They stay, whatever a program is called.
const EVERYBODY: &[&str] = &[
    "microsoft",
    "windows",
    "windowsapps",
    "packages",
    "packagecache",
    "programs",
    "temp",
    "tmp",
    "cache",
    "caches",
    "data",
    "logs",
    "crashdumps",
    "connecteddevicesplatform",
    "commonfiles",
    "publishers",
    "d3dscache",
    "elevateddiagnostics",
    "virtualstore",
    "history",
    "applicationdata",
    "comms",
    "peerdistrepub",
    "placeholdertilelogofolder",
    "startmenu",
    "desktop",
    "documents",
    "templates",
    "ssh",
    "regid",
    "softwaredistribution",
    "usoprivate",
    "usoshared",
    "nvidia",
    "nvidiacorporation",
    "intel",
    "amd",
    "ati",
    "realtek",
    "dell",
    "hp",
    "lenovo",
    "asus",
    "acer",
    "msi",
    "google",
    "mozilla",
    "adobe",
    "apple",
    "applecomputer",
    "oracle",
    "java",
    "python",
    "npm",
    "npmcache",
    "nuget",
    "yarn",
    "pip",
    "node",
    "git",
    "docker",
    "jetbrains",
    "unity",
    "unrealengine",
    "electron",
    "chromium",
    "squirreltemp",
    "rancor",
    "games",
    "savedgames",
    "mygames",
    "backup",
    "backups",
    "users",
    "public",
    "default",
    "local",
    "roaming",
    "locallow",
    "programdata",
];
/// Names of files that say nothing about whose they are.
const ANYBODY: &[&str] = &[
    "app",
    "apps",
    "main",
    "launcher",
    "update",
    "updater",
    "setup",
    "install",
    "installer",
    "uninstall",
    "uninstaller",
    "unins000",
    "client",
    "start",
    "run",
    "helper",
    "service",
    "player",
    "manager",
    "editor",
    "studio",
    "desktop",
    "viewer",
    "tool",
    "tools",
];

/// Is the folder of a maker worth a look inside, for the one of this program?
pub fn of_maker(gone: &Program, folder: &str) -> bool {
    let (f, m) = (key(folder), key(&gone.maker));
    // `Mozilla Corporation` keeps things under `Mozilla`.
    !f.is_empty() && f.len() > 2 && !matches!(f.as_str(), "microsoft" | "windows" | "packages") && (m == f || m.starts_with(&f))
}
/// Does this folder belong to a program that is gone? `parent`: it lies in the folder of its maker. `others` are those still there.
pub fn judge(gone: &Program, folder: &str, parent: bool, others: &[Program]) -> Option<Sure> {
    let f = key(folder);
    if f.chars().count() < 3 || !parent && EVERYBODY.contains(&f.as_str()) || parent && ANYBODY.contains(&f.as_str()) {
        return None;
    }
    let (name, maker, stem) = (key(&gone.name), key(&gone.maker), key(&gone.stem));
    // What another program may need is not offered at all.
    let used = |o: &Program| {
        let (n, m, s) = (key(&o.name), key(&o.maker), key(&o.stem));
        n == f || s == f && !ANYBODY.contains(&s.as_str()) || !parent && (m == f || !m.is_empty() && m.starts_with(&f)) || !m.is_empty() && format!("{m}{n}") == f
    };
    if others.iter().any(used) {
        return None;
    }
    let own = !stem.is_empty() && stem == f && stem.len() > 3 && !ANYBODY.contains(&stem.as_str());
    if f == name || own || !maker.is_empty() && (f == format!("{maker}{name}") || name.strip_prefix(&maker).is_some_and(|n| n == f && n.len() > 3 && parent)) {
        return Some(Sure::Yes);
    }
    // The maker may have more programs, also such as were never on a list.
    if !parent && of_maker(gone, folder) {
        return None;
    }
    // `notes-updater`, `com.example.notes`
    let alike =
        name.len() > 4 && (f.starts_with(&name) || folder.contains('.') && folder.split('.').any(|w| key(w) == name)) || f.len() > 4 && !parent && name.starts_with(&f) && name.len() < f.len() * 2;
    alike.then_some(Sure::Maybe)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(name: &str, maker: &str, stem: &str) -> Program {
        Program { name: name.into(), maker: maker.into(), stem: stem.into() }
    }
    #[test]
    fn its_own_folders() {
        let g = p("Harbour Notes 4.2 (x64)", "Harbour", "hnotes");
        let j = |f: &str, parent| judge(&g, f, parent, &[]);
        assert_eq!(j("Harbour Notes", false), Some(Sure::Yes));
        assert_eq!(j("harbour-notes", false), Some(Sure::Yes));
        assert_eq!(j("hnotes", false), Some(Sure::Yes));
        assert_eq!(j("Notes", true), Some(Sure::Yes), "in the folder of its maker");
        assert_eq!(j("Notes", false), None, "that could be anybody's");
        assert_eq!(j("harbour-notes-updater", false), Some(Sure::Maybe));
        assert_eq!(j("com.harbournotes.app", false), Some(Sure::Maybe));
        assert_eq!(j("Harbour", false), None, "the maker may have more programs");
        assert!(of_maker(&g, "Harbour") && !of_maker(&g, "Lighthouse"));
    }
    #[test]
    fn what_everybody_uses_stays() {
        for (g, f) in [
            (p("Microsoft Edge", "Microsoft Corporation", "msedge"), "Microsoft"),
            (p("Git", "The Git Development Community", "git"), "Git"),
            (p("Python 3.12", "Python Software Foundation", "python"), "Python"),
            (p("Temp", "", "temp"), "Temp"),
            (p("NVIDIA App", "NVIDIA Corporation", "nvidia"), "NVIDIA Corporation"),
            (p("Google Chrome", "Google LLC", "chrome"), "Google"),
            (p("Up", "", "up"), "Up"),
            (p("Steam", "Valve", "launcher"), "Launcher"),
        ] {
            assert_eq!(judge(&g, f, false, &[]), None, "{f}");
        }
        assert!(!of_maker(&p("Edge", "Microsoft Corporation", ""), "Microsoft"));
        // But what lies in there is its own.
        assert!(of_maker(&p("Google Chrome", "Google LLC", "chrome"), "Google"));
        assert_eq!(judge(&p("Google Chrome", "Google LLC", "chrome"), "Chrome", true, &[]), Some(Sure::Yes));
    }
    #[test]
    fn what_another_program_uses_stays() {
        let g = p("Lamp", "Harbour", "lamp");
        assert_eq!(judge(&g, "Lamp", false, &[]), Some(Sure::Yes));
        assert_eq!(judge(&g, "Lamp", false, &[p("Lamp Pro", "Lamp", "lamppro")]), None, "it is the maker of another one");
        assert_eq!(judge(&g, "lamp", false, &[p("Something", "", "lamp")]), None, "another one has the same file");
        assert_eq!(judge(&p("Visual Studio Code", "Microsoft Corporation", "Code"), "Code", false, &[]), Some(Sure::Yes));
        assert_eq!(judge(&p("Visual Studio Code", "Microsoft Corporation", "Code"), "Visual Studio", false, &[p("Visual Studio", "Microsoft Corporation", "devenv")]), None);
    }
    #[test]
    fn names_without_what_changes() {
        assert_eq!([key("7-Zip 24.08 (x64)"), key("Notepad++ v8.6"), key("Łódź 2")], ["7zip", "notepad", "lodz2"]);
        assert_eq!(judge(&p("", "", ""), "Whatever", false, &[]), None);
    }
}
