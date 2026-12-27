//! The help inside the program: `help.txt` and `help-pl.txt`, with the same topics in the same order.
use crate::order::Order as _;
use std::sync::OnceLock;

#[derive(Debug, PartialEq)]
pub struct Topic {
    pub section: &'static str,
    pub title: &'static str,
    /// The page of the settings that belongs to it, by the name it has in the code.
    pub page: Option<&'static str>,
    pub text: Vec<&'static str>,
}

fn read(s: &'static str) -> Vec<Topic> {
    let mut out: Vec<Topic> = vec![];
    let mut section = "";
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(t) = l.strip_prefix("## ") {
            out.push(Topic { section, title: t.trim(), page: None, text: vec![] });
        } else if let Some(t) = l.strip_prefix("# ") {
            section = t.trim();
        } else if let Some(t) = out.last_mut() {
            match l.strip_prefix("~ ") {
                Some(p) => t.page = Some(p.trim()),
                None => t.text.push(l),
            }
        }
    }
    out
}
/// In the language of the program.
pub fn topics() -> &'static [Topic] {
    static ALL: [OnceLock<Vec<Topic>>; 2] = [const { OnceLock::new() }; 2];
    let pl = crate::i18n::polish();
    ALL[pl as usize].get_or_init(|| {
        let z: &[u8] = if pl { include_bytes!(concat!(env!("OUT_DIR"), "/help-pl.txt")) } else { include_bytes!(concat!(env!("OUT_DIR"), "/help.txt")) };
        read(crate::unpack_text(z))
    })
}
/// The topics that have to do with these words, the best first: every word is in the title or in the text.
pub fn find(wanted: &str) -> Vec<(usize, i32)> {
    let words: Vec<String> = wanted.to_lowercase().split_whitespace().filter(|w| w.chars().count() > 2).map(str::to_string).collect();
    let mut v: Vec<(usize, i32)> = vec![];
    for (i, t) in topics().iter().enumerate().filter(|_| !words.is_empty()) {
        let (title, text) = (t.title.to_lowercase(), t.text.join(" ").to_lowercase());
        let all: Option<i32> = words.iter().map(|w| if title.contains(w.as_str()) { Some(3) } else { text.contains(w.as_str()).then_some(1) }).sum();
        v.extend(all.map(|n| (i, n * 100 / words.len() as i32)));
    }
    v.order_key(|x| (-x.1, x.0));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    const EN: &str = include_str!("help.txt");
    const PL: &str = include_str!("help-pl.txt");
    #[test]
    fn both_languages_have_the_same_topics() {
        let (en, pl) = (read(EN), read(PL));
        assert!(en.len() >= 40);
        assert_eq!(en.iter().map(|t| t.page).collect::<Vec<_>>(), pl.iter().map(|t| t.page).collect::<Vec<_>>());
        let ends = |v: &[Topic]| v.windows(2).map(|w| w[0].section != w[1].section).collect::<Vec<_>>();
        assert_eq!(ends(&en), ends(&pl));
        for t in en.iter().chain(&pl) {
            assert!(!t.section.is_empty() && !t.text.is_empty() && t.text.len() <= 3, "{}", t.title);
            assert!(t.title.chars().count() <= 52, "{}", t.title);
            let n: usize = t.text.iter().map(|p| p.chars().count()).sum();
            assert!((40..=560).contains(&n), "{}: {n}", t.title);
        }
    }
    #[test]
    fn found_by_its_words() {
        crate::i18n::set_polish(false);
        let t = &topics()[3];
        assert_eq!(find(t.title)[0].0, 3);
        assert!(find("zzzzqq").is_empty() && find("a").is_empty());
    }
}
