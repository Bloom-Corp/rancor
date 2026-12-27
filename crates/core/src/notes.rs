//! Quick notes: plain text, the last one touched on top.
use crate::order::Order as _;
use crate::search;
use serde::{Deserialize, Serialize};

/// What a line of a list begins with: something to do, something done, a point.
pub const OPEN: char = '☐';
pub const DONE: char = '☑';
pub const POINT: char = '•';

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub text: String,
    /// When it was changed last, in local seconds.
    pub at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}
impl Note {
    /// Its first line that says something.
    pub fn title(&self) -> &str {
        self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
    }
    /// What comes after that, in one line.
    pub fn rest(&self) -> String {
        self.text.lines().map(str::trim).filter(|l| !l.is_empty()).skip(1).take(4).collect::<Vec<_>>().join(" ").chars().take(140).collect()
    }
    pub fn empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// A number for a new one that no other computer gives.
pub fn fresh() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // Some programs read numbers in JSON with 53 bits.
    std::hash::RandomState::new().build_hasher().finish() >> 12 | 1 << 40
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Notes(pub Vec<Note>);

impl Notes {
    /// Begin a new one, or go on with an empty one there is.
    pub fn add(&mut self, text: &str, now: i64) -> u64 {
        if let Some(n) = self.0.iter_mut().find(|n| n.empty()) {
            (n.text, n.at) = (text.into(), now);
            return n.id;
        }
        let id = fresh();
        self.0.push(Note { id, text: text.into(), at: now, pinned: false });
        id
    }
    pub fn get(&self, id: u64) -> Option<&Note> {
        self.0.iter().find(|n| n.id == id)
    }
    /// `false` when nothing was different.
    pub fn write(&mut self, id: u64, text: &str, now: i64) -> bool {
        match self.0.iter_mut().find(|n| n.id == id && n.text != text) {
            Some(n) => {
                (n.text, n.at) = (text.into(), now);
                true
            }
            None => false,
        }
    }
    pub fn pin(&mut self, id: u64) {
        self.0.iter_mut().filter(|n| n.id == id).for_each(|n| n.pinned ^= true);
    }
    pub fn remove(&mut self, id: u64) -> Option<Note> {
        self.0.iter().position(|n| n.id == id).map(|i| self.0.remove(i))
    }
    /// Those with nothing in them are not worth keeping.
    pub fn tidy(&mut self, but: Option<u64>) -> bool {
        let n = self.0.len();
        self.0.retain(|x| !x.empty() || Some(x.id) == but);
        n != self.0.len()
    }
    /// Which to show, pinned ones first; those with these words in them if there are any.
    pub fn list(&self, wanted: &str) -> Vec<u64> {
        let words: Vec<String> = wanted.split_whitespace().map(plain).collect();
        let mut v: Vec<&Note> = self
            .0
            .iter()
            .filter(|n| {
                words.is_empty() || {
                    let t = plain(&n.text);
                    words.iter().all(|w| t.contains(w))
                }
            })
            .collect();
        v.order_key(|n| (!n.pinned, std::cmp::Reverse((n.at, n.id))));
        v.into_iter().map(|n| n.id).collect()
    }
}
fn plain(s: &str) -> String {
    s.chars().map(search::fold).flat_map(char::to_lowercase).collect()
}

/// Text of several lines and where the caret goes in it. Where lines break is for whoever draws it to say.
pub fn paste(s: &str) -> String {
    const MOST: usize = 60_000;
    s.replace("\r\n", "\n").chars().map(|c| if c == '\r' { '\n' } else { c }).filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).take(MOST).collect()
}
/// What the next line begins with after Enter: lists go on, and end with an empty line. The second is how many letters of
/// this line go away.
pub fn next_line(line: &str) -> (String, usize) {
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let t = &line[indent.len()..];
    let n = line.chars().count();
    for (mark, next) in [("☐ ", "☐ "), ("☑ ", "☐ "), ("• ", "• "), ("- ", "- "), ("* ", "* ")] {
        if let Some(r) = t.strip_prefix(mark) {
            return if r.trim().is_empty() { (String::new(), n) } else { (format!("\n{indent}{next}"), 0) };
        }
    }
    if let Some((a, r)) = t.split_once(". ") {
        if let Ok(k) = a.parse::<u32>() {
            return if r.trim().is_empty() { (String::new(), n) } else { (format!("\n{indent}{}. ", k + 1), 0) };
        }
    }
    (format!("\n{indent}"), 0)
}

/// A line begins with this, and a space was typed: how many letters before the caret become what.
pub fn shape(before: &str) -> Option<(usize, String)> {
    let line = before.rsplit('\n').next()?;
    let to = match line.trim_start_matches([' ', '\t']) {
        "- " | "* " => POINT,
        "[] " | "[ ] " | "- [ ] " | "• [] " | "• [ ] " => OPEN,
        "[x] " | "• [x] " => DONE,
        _ => return None,
    };
    Some((line.trim_start_matches([' ', '\t']).chars().count(), format!("{to} ")))
}
/// Turn the line with this character into something to do, or back into a plain one. The new text, and how far the
/// caret moves.
pub fn check(text: &str, at: usize) -> (String, i32) {
    let c: Vec<char> = text.chars().collect();
    let at = at.min(c.len());
    let mut from = c[..at].iter().rposition(|x| *x == '\n').map_or(0, |n| n + 1);
    while from < c.len() && matches!(c[from], ' ' | '\t') {
        from += 1;
    }
    let mark = c.get(from).copied().filter(|m| [OPEN, DONE, POINT].contains(m));
    let skip = if mark.is_some() { (c.len() - from).min(2) } else { 0 };
    let new: &[char] = if matches!(mark, Some(OPEN | DONE)) { &[] } else { &[OPEN, ' '] };
    let out: String = c[..from].iter().chain(new).chain(&c[from + skip..]).collect();
    (out, new.len() as i32 - skip as i32)
}
/// The line with this character begins with a mark: where the line, the mark, and the words after it begin.
pub fn mark(text: &str, at: usize) -> Option<(usize, usize, usize)> {
    let c: Vec<char> = text.chars().collect();
    let line = c[..at.min(c.len())].iter().rposition(|x| *x == '\n').map_or(0, |n| n + 1);
    let from = line + c[line..].iter().take_while(|x| matches!(x, ' ' | '\t')).count();
    match c.get(from..)? {
        [OPEN | DONE | POINT, ' ', ..] => Some((line, from, from + 2)),
        _ => None,
    }
}
/// The caret came from `was` to `at`; it does not stop in front of a mark, or in it.
pub fn beside_mark(text: &str, was: usize, at: usize) -> usize {
    match mark(text, at) {
        // One more step to the left is the line above.
        Some((line, _, after)) if at < after && was == after => line.checked_sub(1).unwrap_or(after),
        Some((_, _, after)) if at < after => after,
        _ => at,
    }
}
/// Tick this box, or the other way round.
pub fn tick(text: &str, at: usize) -> String {
    text.chars()
        .enumerate()
        .map(|(i, c)| match c {
            OPEN if i == at => DONE,
            DONE if i == at => OPEN,
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_one_touched_is_on_top() {
        let mut n = Notes::default();
        let a = n.add("Shopping\n\n- milk\n- bread", 10);
        let b = n.add("Ideas", 20);
        assert_eq!(n.list(""), [b, a]);
        assert!(n.write(a, "Shopping\nżółty ser", 30) && !n.write(a, "Shopping\nżółty ser", 40));
        assert_eq!(n.list(""), [a, b]);
        n.pin(b);
        assert_eq!((n.list(""), n.list("zolty shop"), n.list("nothing")), (vec![b, a], vec![a], vec![]));
        assert_eq!((n.get(a).unwrap().title(), n.get(a).unwrap().rest().as_str()), ("Shopping", "żółty ser"));
    }
    #[test]
    fn boxes_and_points() {
        assert_eq!(shape("Shopping\n- "), Some((2, "• ".into())));
        assert_eq!(shape("  [] "), Some((3, "☐ ".into())));
        assert_eq!(shape("a - "), None);
        assert_eq!(check("Shopping\nmilk", 11), ("Shopping\n☐ milk".into(), 2));
        assert_eq!(check("Shopping\n☑ milk", 12), ("Shopping\nmilk".into(), -2));
        assert_eq!(check("• milk", 6), ("☐ milk".into(), 0));
        assert_eq!(check("", 0), ("☐ ".into(), 2));
        assert_eq!(tick("a\n☐ b", 2), "a\n☑ b");
        assert_eq!(tick(&tick("a\n☐ b", 2), 2), "a\n☐ b");
    }
    #[test]
    fn the_caret_stays_out_of_marks() {
        let t = "ab\n  ☐ milk\n• x";
        assert_eq!((mark(t, 4), mark(t, 1), mark(t, 14)), (Some((3, 5, 7)), None, Some((12, 12, 14))));
        // Home, a step to the left, a step to the right from the line above, somewhere else.
        assert_eq!((beside_mark(t, 9, 3), beside_mark(t, 7, 6), beside_mark(t, 2, 3), beside_mark(t, 8, 9)), (7, 2, 7, 9));
        assert_eq!(beside_mark("☐ milk", 2, 1), 2);
        assert_eq!((mark("", 0), mark("☐", 1)), (None, None));
    }
    #[test]
    fn empty_ones_do_not_pile_up() {
        let mut n = Notes::default();
        let a = n.add("", 1);
        assert_eq!(n.add("", 2), a);
        assert!(!n.tidy(Some(a)) && n.tidy(None) && n.0.is_empty());
    }
    #[test]
    fn lists_go_on() {
        assert_eq!(next_line("- milk"), ("\n- ".into(), 0));
        assert_eq!(next_line("  2. two"), ("\n  3. ".into(), 0));
        assert_eq!(next_line("- "), (String::new(), 2));
        assert_eq!(next_line("☑ done"), ("\n☐ ".into(), 0));
        assert_eq!(next_line("plain"), ("\n".into(), 0));
        assert_eq!(paste("a\r\nb\rc\u{7}\td"), "a\nb\nc\td");
    }
}
