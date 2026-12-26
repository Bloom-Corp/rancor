//! What git says about a folder with code in it.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repo {
    pub path: String,
    pub name: String,
    pub branch: String,
    /// What the others do not have yet, and what we do not.
    pub ahead: u32,
    pub behind: u32,
    /// Files that differ from what was kept last.
    pub changed: u32,
}

impl Repo {
    /// From `git status --porcelain=v2 --branch`.
    pub fn read(path: &str, said: &str) -> Repo {
        let name = path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path);
        let mut r = Repo { path: path.into(), name: name.into(), ..Default::default() };
        for l in said.lines() {
            if let Some(b) = l.strip_prefix("# branch.head ") {
                // Between branches it says so in brackets.
                r.branch = if b.starts_with('(') { String::new() } else { b.trim().into() };
            } else if let Some(n) = l.strip_prefix("# branch.ab ") {
                for w in n.split_whitespace() {
                    let v = w[1..].parse().unwrap_or(0);
                    match w.as_bytes()[0] {
                        b'+' => r.ahead = v,
                        b'-' => r.behind = v,
                        _ => {}
                    }
                }
            } else if matches!(l.split(' ').next(), Some("1" | "2" | "u" | "?")) {
                r.changed += 1;
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_git_says() {
        let said = "# branch.oid 6f1ed002ab\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -13\n1 .M N... 100644 100644 100644 a b src/a file.rs\n2 R. N... 100644 100644 100644 a b R100 new.rs\told.rs\nu UU N... 1 2 3 4 a b c x.rs\n? notes.txt\n! target/\n";
        let r = Repo::read(r"C:\code\boat\", said);
        assert_eq!((r.name.as_str(), r.branch.as_str(), r.ahead, r.behind, r.changed), ("boat", "main", 2, 13, 4));
        let r = Repo::read("C:/code/new", "# branch.oid (initial)\n# branch.head (detached)\n");
        assert_eq!((r.name.as_str(), r.branch.as_str(), r.changed), ("new", "", 0));
        assert_eq!(Repo::read("x", "").changed, 0);
    }
}
