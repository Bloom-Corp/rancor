//! Look for what a program left behind. `rancor_core::leftover` says which folders are its own.
use rancor_core::leftover::{judge, of_maker, Program, Sure};
use rancor_core::order::Order as _;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub path: String,
    pub size: u64,
    pub sure: Sure,
}

/// Where programs keep things: for this user, and for everybody.
fn roots() -> Vec<PathBuf> {
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
    let low = dir("USERPROFILE").map(|p| p.join(r"AppData\LocalLow"));
    let own = dir("LOCALAPPDATA").map(|p| p.join("Programs"));
    [dir("LOCALAPPDATA"), dir("APPDATA"), low, own, dir("ProgramData"), dir("ProgramFiles"), dir("ProgramFiles(x86)")].into_iter().flatten().collect()
}
/// Real folders only: what lies behind a link is somewhere else, and belongs there.
fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    const ELSEWHERE: u32 = 0x400;
    let real = |e: &std::fs::DirEntry| e.metadata().is_ok_and(|m| m.is_dir() && m.file_attributes() & ELSEWHERE == 0);
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(real).map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect()
}
pub fn find(gone: &Program, others: &[Program]) -> Vec<Left> {
    find_in(&roots(), gone, others)
}
fn find_in(roots: &[PathBuf], gone: &Program, others: &[Program]) -> Vec<Left> {
    let mut v: Vec<(PathBuf, Sure)> = vec![];
    for r in roots {
        for (name, path) in folders(r) {
            if let Some(s) = judge(gone, &name, false, others) {
                v.push((path, s));
            } else if of_maker(gone, &name) {
                v.extend(folders(&path).into_iter().filter_map(|(n, p)| Some((p, judge(gone, &n, true, others)?))));
            }
        }
    }
    // A cache can have a hundred thousand files, and nobody waits for the last of them.
    let until = Instant::now() + Duration::from_secs(8);
    let mut v: Vec<Left> = v.into_iter().map(|(p, sure)| Left { size: crate::system::weigh(&p, &|| Instant::now() < until).unwrap_or(0), path: p.to_string_lossy().into_owned(), sure }).collect();
    v.order_key(|l| (l.sure != Sure::Yes, std::cmp::Reverse(l.size)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_its_own_folders_are_found() {
        let dir = std::env::temp_dir().join(format!("rancor-left-{}", std::process::id()));
        for d in ["local/Harbour Notes/cache", "local/Harbour/Notes", "local/Harbour/Lamp", "local/Microsoft/Harbour Notes", "local/harbournotes-updater", "roaming/hnotes", "roaming/Other"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("local/Harbour Notes/cache/a.bin"), [0u8; 5000]).unwrap();
        // A link in there leads elsewhere.
        let link = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(dir.join("roaming").join("Harbour Notes")).arg(dir.join("roaming").join("Other")).output();
        assert!(link.is_ok_and(|o| o.status.success()));
        let gone = Program { name: "Harbour Notes 2.0".into(), maker: "Harbour".into(), stem: "hnotes".into() };
        let v = find_in(&[dir.join("local"), dir.join("roaming"), dir.join("nowhere")], &gone, &[]);
        let names: Vec<_> = v.iter().map(|l| (l.path[dir.to_string_lossy().len() + 1..].replace('\\', "/"), l.sure == Sure::Yes)).collect();
        assert_eq!((names[0].clone(), v[0].size), (("local/Harbour Notes".into(), true), 5000));
        let mut rest = names[1..].to_vec();
        rest.order();
        assert_eq!(rest, [("local/Harbour/Notes".into(), true), ("local/harbournotes-updater".into(), false), ("roaming/hnotes".into(), true)]);
        let _ = std::fs::remove_dir(dir.join("roaming").join("Harbour Notes"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
