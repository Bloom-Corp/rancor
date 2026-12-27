//! What goes on in the folders with code in them. Asked of git itself, which changes nothing for that.
use rancor_core::order::Order as _;
use rancor_core::repo::Repo;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

/// No more than this fits where it is shown.
const MOST: usize = 6;

fn is_repo(p: &Path) -> bool {
    p.join(".git").exists()
}
/// The folders themselves, or what is right inside them. Those worked in last come first.
pub fn find(folders: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    for f in folders.iter().map(Path::new) {
        if is_repo(f) {
            v.push(f.into());
        } else if let Ok(d) = std::fs::read_dir(f) {
            v.extend(d.flatten().take(400).map(|e| e.path()).filter(|p| is_repo(p)));
        }
    }
    let touched = |p: &PathBuf| ["index", "HEAD"].iter().filter_map(|f| p.join(".git").join(f).metadata().ok()?.modified().ok()).max().unwrap_or(SystemTime::UNIX_EPOCH);
    v.order_key(|p| std::cmp::Reverse(touched(p)));
    v.dedup();
    v.truncate(MOST);
    v
}
pub fn look(p: &Path) -> Option<Repo> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new(crate::runs::program("git")?)
        // Nothing that the folder itself brings along is run, and nothing is written into it.
        .args(["-c", "core.fsmonitor=false", "--no-optional-locks", "status", "--porcelain=v2", "--branch", "--ignore-submodules=all"])
        .current_dir(p)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| Repo::read(&p.to_string_lossy(), &String::from_utf8_lossy(&out.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_with_code() {
        let dir = std::env::temp_dir().join(format!("rancor-git-{}", std::process::id()));
        for d in ["code/a/.git", "code/b/.git", "code/letters", "alone/.git"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("code/b/.git/HEAD"), "ref: refs/heads/main").unwrap();
        let at = |s: &str| dir.join(s).to_string_lossy().into_owned();
        let v = find(&[at("code"), at("alone"), at("nowhere")]);
        assert_eq!(v.len(), 3);
        assert!(v[0].ends_with("b"), "worked in last");
        // There is nothing in it that git would know.
        assert_eq!(look(&dir.join("code/a")).map(|r| r.changed).unwrap_or(0), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
