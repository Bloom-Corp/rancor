//! What is typed to start something: a program with what it is told, a folder, a place in Windows.

/// Does this say where something is, instead of looking for it?
pub fn is_place(q: &str) -> bool {
    let q = q.trim().trim_start_matches('"');
    let low = q.to_lowercase();
    let b = q.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b.len() == 2 || matches!(b[2], b'\\' | b'/'));
    let named = q.strip_prefix('%').is_some_and(|r| r.find('%').is_some_and(|i| i > 0));
    drive || named || q.starts_with(r"\\") || q == "~" || q.starts_with(r"~\") || ["shell:", "ms-settings:", "control:"].iter().any(|s| low.starts_with(s) && low.len() > s.len())
}

/// The program and what it is told. Paths with spaces in them are often typed without quotes, so the longest beginning
/// that is `there` counts as the program.
pub fn split(line: &str, there: impl Fn(&str) -> bool) -> (String, String) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (a, b) = rest.split_once('"').unwrap_or((rest, ""));
        return (a.trim().into(), b.trim().into());
    }
    if there(line) {
        return (line.into(), String::new());
    }
    let gaps: Vec<usize> = line.match_indices(' ').map(|g| g.0).collect();
    if line.contains('\\') {
        if let Some(i) = gaps.iter().rev().find(|i| there(line[..**i].trim_end())) {
            return (line[..*i].trim_end().into(), line[*i..].trim().into());
        }
    }
    match gaps.first() {
        // An address of Windows may have spaces in it.
        Some(i) if !line.to_lowercase().starts_with("shell:") => (line[..*i].into(), line[*i..].trim().into()),
        _ => (line.into(), String::new()),
    }
}

/// The folder in which somebody is typing a name, and the name as far as it goes.
pub fn unfinished(path: &str) -> Option<(&str, &str)> {
    let path = path.trim_start().trim_start_matches('"');
    let i = path.rfind(['\\', '/'])?;
    // Asking a computer that is not there takes half a minute.
    (!path.starts_with(r"\\")).then(|| (&path[..=i], &path[i + 1..]))
}

/// The list Windows keeps of what was run: letters in their order, each with a line that ends with a one after a backslash.
pub fn recent(order: &str, get: impl Fn(char) -> Option<String>) -> Vec<String> {
    order.chars().filter_map(get).map(|l| l.strip_suffix("\\1").map(String::from).unwrap_or(l)).filter(|l| !l.trim().is_empty()).collect()
}
/// Where a new line goes, and the order after that.
pub fn remember(order: &str, get: impl Fn(char) -> Option<String>, line: &str) -> (char, String) {
    let same = |c: &char| get(*c).is_some_and(|l| l.strip_suffix("\\1").unwrap_or(&l).eq_ignore_ascii_case(line));
    let free = || ('a'..='z').find(|c| !order.contains(*c));
    let at = order.chars().find(same).or_else(free).or(order.chars().last()).unwrap_or('a');
    (at, std::iter::once(at).chain(order.chars().filter(|c| *c != at)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_and_words() {
        for q in [r"C:\", "c:", r"\\nas\films", "%temp%", r"%appdata%\Code", "shell:startup", "ms-settings:about", r"~\Documents", r#""C:\My Files""#] {
            assert!(is_place(q), "{q}");
        }
        for q in ["notepad", "c", "50%", "50% of 20", "shell:", "a:b", "timer 10", "yt x", "%%", "10:30"] {
            assert!(!is_place(q), "{q}");
        }
    }
    #[test]
    fn a_program_and_what_it_is_told() {
        let there = |p: &str| [r"C:\Program Files\Ed\ed.exe", r"C:\My Notes"].contains(&p);
        let s = |l: &str| split(l, there);
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(s("notepad a b.txt"), two("notepad", "a b.txt"));
        assert_eq!(s(r"C:\Program Files\Ed\ed.exe -n x"), two(r"C:\Program Files\Ed\ed.exe", "-n x"));
        assert_eq!(s(r#""C:\Program Files\Ed\ed.exe" -n"#), two(r"C:\Program Files\Ed\ed.exe", "-n"));
        assert_eq!(s(r"C:\My Notes"), two(r"C:\My Notes", ""));
        assert_eq!(s("shell:My Pictures"), two("shell:My Pictures", ""));
        assert_eq!(s("  cmd "), two("cmd", ""));
    }
    #[test]
    fn what_a_name_begins_with() {
        assert_eq!(unfinished(r"C:\Us"), Some((r"C:\", "Us")));
        assert_eq!(unfinished(r"C:\Users\"), Some((r"C:\Users\", "")));
        assert_eq!(unfinished("cmd"), None);
        assert_eq!(unfinished(r"\\nas\fil"), None);
    }
    #[test]
    fn the_last_one_comes_first() {
        let v = [('a', "cmd\\1"), ('b', "regedit\\1"), ('c', "\\1")];
        let get = |c: char| v.iter().find(|x| x.0 == c).map(|x| x.1.to_string());
        assert_eq!(recent("bac", get), ["regedit", "cmd"]);
        assert_eq!(remember("bac", get, "CMD"), ('a', "abc".into()));
        assert_eq!(remember("bac", get, "winver"), ('d', "dbac".into()));
        assert_eq!(remember("", get, "winver"), ('a', "a".into()));
        let full: String = ('a'..='z').collect();
        assert_eq!(remember(&full, |_| None, "x").0, 'z');
    }
}
