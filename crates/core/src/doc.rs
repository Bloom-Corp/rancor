//! A text that is edited: lines, places in it, what is chosen, and every step back. It knows nothing
//! about windows or files, so all of it can be tested.
use crate::order::Order as _;
use crate::term::wide;
use std::ops::Range;
use std::time::{Duration, Instant};

/// A line, and a byte in it.
pub type At = (usize, usize);

/// Something that is chosen, or only the place where the next letter goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sel {
    pub from: At,
    pub at: At,
    /// The column it came from, while it goes up and down through shorter lines.
    want: Option<usize>,
}
impl Sel {
    pub fn new(from: At, at: At) -> Sel {
        Sel { from, at, want: None }
    }
    pub fn caret(at: At) -> Sel {
        Sel::new(at, at)
    }
    pub fn empty(&self) -> bool {
        self.from == self.at
    }
    /// In the order of the text.
    pub fn span(&self) -> (At, At) {
        (self.from.min(self.at), self.from.max(self.at))
    }
}

/// How the lines are set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// So many columns, then the line goes on below; 0: it never does.
    pub cols: usize,
    pub tab: usize,
}
impl Grid {
    /// Where each part of a line begins.
    pub fn parts(&self, s: &str) -> Vec<usize> {
        let mut v = vec![0];
        // Most lines are short, and that is quickly seen.
        if self.cols == 0 || s.len() < self.cols && !s.contains('\t') {
            return v;
        }
        let (mut col, mut gap) = (0, None);
        let mut start = 0;
        for (i, c) in s.char_indices() {
            let w = self.width(c, col);
            if col + w > self.cols && i > start {
                // After the last gap, if the word is not longer than the whole line.
                let cut = gap.filter(|g| *g > start).unwrap_or(i);
                v.push(cut);
                start = cut;
                col = s[cut..i].chars().fold(0, |n, c| n + self.width(c, n));
                gap = None;
            }
            col += self.width(c, col);
            if c == ' ' || c == '\t' || c == '-' {
                gap = Some(i + c.len_utf8());
            }
        }
        v
    }
    pub fn width(&self, c: char, col: usize) -> usize {
        if c == '\t' {
            self.tab - col % self.tab
        } else if c.is_control() {
            1
        } else {
            wide(c)
        }
    }
    /// The column of a byte in a part of a line.
    pub fn col(&self, part: &str, byte: usize) -> usize {
        if part.is_ascii() && !part.contains('\t') {
            return byte.min(part.len());
        }
        part.char_indices().take_while(|c| c.0 < byte).fold(0, |n, (_, c)| n + self.width(c, n))
    }
    /// The byte that is nearest to a column.
    pub fn byte(&self, part: &str, col: f32) -> usize {
        let mut n = 0;
        for (i, c) in part.char_indices() {
            let w = self.width(c, n);
            if n as f32 + w as f32 / 2.0 > col {
                return i;
            }
            n += w;
        }
        part.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Left,
    Right,
    WordLeft,
    WordRight,
    /// The beginning of the text in the line, then that of the line itself.
    Home,
    End,
    Up(usize),
    Down(usize),
    Top,
    Bottom,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typing,
    Wiping,
    Other,
}
struct Step {
    id: u64,
    kind: Kind,
    when: Instant,
    /// Where, what was there, and what is there now, in the order it was done.
    parts: Vec<(At, String, String)>,
    before: Vec<Sel>,
    after: Vec<Sel>,
}
pub struct Doc {
    lines: Vec<String>,
    pub sel: Vec<Sel>,
    back: Vec<Step>,
    forth: Vec<Step>,
    ids: u64,
    /// The step after which it was saved last.
    saved: Option<u64>,
    /// Goes up with every change.
    pub turn: u64,
    /// The first line that has changed since somebody asked.
    pub touched: usize,
}

fn end_of(at: At, s: &str) -> At {
    match s.rfind('\n') {
        Some(i) => (at.0 + s.matches('\n').count(), s.len() - i - 1),
        None => (at.0, at.1 + s.len()),
    }
}
/// Where a place goes when something before it is replaced.
fn moved(p: At, from: At, to: At, end: At) -> At {
    if p < to {
        p.min(from.max(p.min(from)))
    } else if p.0 == to.0 {
        (end.0, end.1 + p.1 - to.1)
    } else {
        (p.0 - to.0 + end.0, p.1)
    }
}
fn kind_of(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}
const PAIRS: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')];

impl Doc {
    pub fn new(text: &str) -> Doc {
        let lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
        Doc { lines, sel: vec![Sel::default()], back: vec![], forth: vec![], ids: 0, saved: Some(0), turn: 0, touched: 0 }
    }
    /// Everything, with this at the end of each line.
    pub fn text(&self, end: &str) -> String {
        let mut s = String::with_capacity(self.lines.iter().map(|l| l.len() + end.len()).sum());
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                s.push_str(end);
            }
            s.push_str(l);
        }
        s
    }
    pub fn len(&self) -> usize {
        self.lines.len()
    }
    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }
    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |s| s.as_str())
    }
    pub fn end(&self) -> At {
        (self.lines.len() - 1, self.lines.last().unwrap().len())
    }
    /// The last of the places that are edited.
    pub fn main(&self) -> Sel {
        *self.sel.last().unwrap()
    }
    pub fn slice(&self, from: At, to: At) -> String {
        if from.0 == to.0 {
            return self.lines[from.0][from.1..to.1].to_string();
        }
        let mut s = self.lines[from.0][from.1..].to_string();
        for l in &self.lines[from.0 + 1..to.0] {
            s.push('\n');
            s.push_str(l);
        }
        s.push('\n');
        s.push_str(&self.lines[to.0][..to.1]);
        s
    }
    /// What is chosen; several pieces one below the other.
    pub fn chosen(&self) -> String {
        let mut v: Vec<Sel> = self.sel.iter().copied().filter(|s| !s.empty()).collect();
        v.order_key(|s| s.span());
        v.iter().map(|s| self.slice(s.span().0, s.span().1)).collect::<Vec<_>>().join("\n")
    }
    /// A place that is really there.
    pub fn fit(&self, at: At) -> At {
        let y = at.0.min(self.lines.len() - 1);
        let l = &self.lines[y];
        let mut x = at.1.min(l.len());
        while !l.is_char_boundary(x) {
            x -= 1;
        }
        (y, x)
    }

    // Changing it.

    fn put(&mut self, from: At, to: At, s: &str) -> At {
        self.touched = self.touched.min(from.0);
        self.turn += 1;
        let tail = self.lines[to.0].split_off(to.1);
        self.lines[from.0].truncate(from.1);
        let end = end_of(from, s);
        let mut new = s.split('\n');
        self.lines[from.0].push_str(new.next().unwrap());
        let mut more: Vec<String> = new.map(String::from).collect();
        match more.last_mut() {
            Some(l) => l.push_str(&tail),
            None => self.lines[from.0].push_str(&tail),
        }
        if to.0 != from.0 || !more.is_empty() {
            self.lines.splice(from.0 + 1..to.0 + 1, more);
        }
        end
    }
    fn change(&mut self, mut v: Vec<(At, At, String)>, kind: Kind, keep: Option<Vec<Sel>>) {
        v.order_key(|x| (x.0, x.1));
        // Two of them may reach for the same.
        for i in 1..v.len() {
            v[i].0 = v[i].0.max(v[i - 1].1);
            v[i].1 = v[i].1.max(v[i].0);
        }
        v.retain(|x| x.0 != x.1 || !x.2.is_empty());
        if v.is_empty() {
            return;
        }
        let before = self.sel.clone();
        let mut ends: Vec<At> = vec![];
        let mut kept = keep.unwrap_or_default();
        let mut parts = vec![];
        // From the end to the beginning, so that the places before stay what they are.
        for (from, to, s) in v.into_iter().rev() {
            let old = self.slice(from, to);
            let end = self.put(from, to, &s);
            ends.iter_mut().for_each(|e| *e = moved(*e, from, to, end));
            for k in &mut kept {
                (k.from, k.at) = (moved(k.from, from, to, end), moved(k.at, from, to, end));
            }
            ends.push(end);
            parts.push((from, old, s));
        }
        ends.reverse();
        self.sel = if kept.is_empty() { ends.into_iter().map(Sel::caret).collect() } else { kept };
        self.merge();
        self.forth.clear();
        self.ids += 1;
        let now = Instant::now();
        if let Some(l) = self.back.last_mut() {
            // Letters typed one after the other are one step, up to the next word.
            let word = parts.iter().any(|p| p.2.starts_with([' ', '\n', '\t'])) && !l.parts.last().is_some_and(|p| p.2.ends_with([' ', '\n', '\t']));
            if kind != Kind::Other && l.kind == kind && l.after == before && now - l.when < Duration::from_secs(2) && !word && Some(l.id) != self.saved {
                l.parts.extend(parts);
                (l.after, l.when, l.id) = (self.sel.clone(), now, self.ids);
                return;
            }
        }
        self.back.push(Step { id: self.ids, kind, when: now, parts, before, after: self.sel.clone() });
    }
    fn state(&self) -> u64 {
        self.back.last().map_or(0, |s| s.id)
    }
    /// It is not what was saved.
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.state())
    }
    pub fn set_saved(&mut self, yes: bool) {
        self.saved = yes.then(|| self.state());
    }
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.back.pop() else { return false };
        for (at, old, new) in s.parts.iter().rev() {
            self.put(*at, end_of(*at, new), old);
        }
        self.sel = s.before.clone();
        self.forth.push(s);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.forth.pop() else { return false };
        for (at, old, new) in &s.parts {
            self.put(*at, end_of(*at, old), new);
        }
        self.sel = s.after.clone();
        self.back.push(s);
        true
    }
    pub fn can(&self) -> (bool, bool) {
        (!self.back.is_empty(), !self.forth.is_empty())
    }
    /// Places that have run into each other become one.
    fn merge(&mut self) {
        let last = self.main();
        self.sel.order_key(|s| (s.span().0, s.span().1));
        let mut v: Vec<Sel> = vec![];
        for s in self.sel.drain(..) {
            match v.last_mut() {
                Some(l) if s.span().0 < l.span().1 || s.span().0 == l.span().1 && (s.empty() || l.empty()) => {
                    let (a, b) = (l.span().0, l.span().1.max(s.span().1));
                    let back = s.at < s.from || l.at < l.from;
                    *l = if back { Sel::new(b, a) } else { Sel::new(a, b) };
                }
                _ => v.push(s),
            }
        }
        // The one that was made last stays the last.
        if let Some(i) = v.iter().position(|s| s.span().0 <= last.at && last.at <= s.span().1) {
            let m = v.remove(i);
            v.push(m);
        }
        self.sel = v;
    }
    /// Put this in place of everything that is chosen.
    pub fn insert(&mut self, s: &str) {
        let one = s.chars().count() == 1 && s != "\n";
        let kind = if one { Kind::Typing } else { Kind::Other };
        self.change(self.sel.iter().map(|x| (x.span().0, x.span().1, s.to_string())).collect(), kind, None);
    }
    /// As many pieces as there are places: one for each.
    pub fn paste(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let v: Vec<&str> = s.split('\n').collect();
        if self.sel.len() > 1 && v.len() == self.sel.len() {
            let mut at: Vec<(At, At)> = self.sel.iter().map(|x| x.span()).collect();
            at.order();
            self.change(at.into_iter().zip(v).map(|(a, s)| (a.0, a.1, s.to_string())).collect(), Kind::Other, None);
        } else {
            self.change(self.sel.iter().map(|x| (x.span().0, x.span().1, s.clone())).collect(), Kind::Other, None);
        }
    }
    /// A letter, with what an editor for code adds: the closing bracket, or stepping over it.
    pub fn letter(&mut self, c: char, code: bool) {
        if code {
            let pair = PAIRS.iter().find(|p| p.0 == c);
            let next = |s: &Sel| self.lines[s.at.0][s.at.1..].chars().next();
            let last = |s: &Sel| self.lines[s.at.0][..s.at.1].chars().next_back();
            if self.sel.iter().all(|s| s.empty()) {
                if PAIRS.iter().any(|p| p.1 == c) && self.sel.iter().all(|s| next(s) == Some(c)) {
                    self.go(Go::Right, false, Grid { cols: 0, tab: 4 });
                    return;
                }
                if let Some(p) = pair {
                    let free = |s: &Sel| next(s).is_none_or(|n| n.is_whitespace() || ")]},;:".contains(n)) && !(p.0 == p.1 && last(s).is_some_and(|l| kind_of(l) == 1 || l == c || l == '\\'));
                    if self.sel.iter().all(free) {
                        self.insert(&format!("{}{}", p.0, p.1));
                        self.sel.iter_mut().for_each(|s| *s = Sel::caret((s.at.0, s.at.1 - p.1.len_utf8())));
                        if let Some(l) = self.back.last_mut() {
                            l.after = self.sel.clone();
                        }
                        return;
                    }
                }
            } else if let Some(p) = pair.filter(|_| self.sel.iter().all(|s| !s.empty())) {
                // What is chosen goes between them, and stays chosen.
                let v = self.sel.iter().map(|s| (s.span().0, s.span().1, format!("{}{}{}", p.0, self.slice(s.span().0, s.span().1), p.1))).collect();
                self.change(v, Kind::Other, None);
                let n = p.0.len_utf8();
                let last = self.back.last().unwrap();
                let mut sel: Vec<Sel> = vec![];
                for s in &self.sel {
                    let to = (s.at.0, s.at.1 - p.1.len_utf8());
                    let from = last.parts.iter().find(|q| s.at == end_of(q.0, &q.2)).map_or(to, |q| (q.0 .0, q.0 .1 + n));
                    sel.push(Sel::new(from, to));
                }
                self.sel = sel;
                return;
            }
        }
        self.insert(c.encode_utf8(&mut [0; 4]));
    }
    /// A new line that begins where the old one did.
    pub fn enter(&mut self, code: bool, unit: &str) {
        let v = self
            .sel
            .iter()
            .map(|s| {
                let (a, b) = s.span();
                let l = &self.lines[a.0];
                let lead: String = l[..a.1].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                let mut new = format!("\n{lead}");
                if code && l[..a.1].trim_end().ends_with(['{', '(', '[', ':']) {
                    new.push_str(unit);
                }
                (a, b, new)
            })
            .collect();
        let inside = code && self.sel.len() == 1 && {
            let s = self.main();
            let l = &self.lines[s.at.0];
            s.empty() && ["{}", "()", "[]"].iter().any(|p| l[..s.at.1].ends_with(&p[..1]) && l[s.at.1..].starts_with(&p[1..]))
        };
        self.change(v, Kind::Other, None);
        if inside {
            // Between two brackets the closing one gets a line of its own.
            let at = self.main().at;
            let l = &self.lines[at.0];
            let lead: String = l[..at.1.saturating_sub(unit.len())].to_string();
            self.change(vec![(at, at, format!("\n{lead}"))], Kind::Other, Some(vec![Sel::caret(at)]));
            self.sel = vec![Sel::caret(at)];
        }
    }
    /// Wipe what is chosen, or from each place in this direction.
    pub fn wipe(&mut self, g: Go, grid: Grid) {
        let mut v = vec![];
        for s in &self.sel {
            let (a, b) = if s.empty() {
                let to = self.goes(s.at, g, grid, None).0;
                // An empty pair of brackets goes together.
                let l = &self.lines[s.at.0];
                let pair = g == Go::Left && PAIRS.iter().any(|p| l[..s.at.1].ends_with(p.0) && l[s.at.1..].starts_with(p.1));
                let own = g == Go::Left && s.at.1 > 0 && l[..s.at.1].bytes().all(|b| b == b' ');
                if own {
                    // Spaces at the beginning go as they came, several at once.
                    ((s.at.0, (s.at.1 - 1) / grid.tab * grid.tab), s.at)
                } else {
                    (to.min(s.at), (s.at.0, s.at.1 + pair as usize).max(to.max(s.at)))
                }
            } else {
                s.span()
            };
            v.push((a, b, String::new()));
        }
        let all = self.sel.iter().all(|s| s.empty());
        self.change(v, if all { Kind::Wiping } else { Kind::Other }, None);
    }
    /// The lines that anything is chosen in, each once.
    pub fn picked(&self) -> Vec<Range<usize>> {
        let mut v: Vec<Range<usize>> = vec![];
        let mut all: Vec<(At, At)> = self.sel.iter().map(|s| s.span()).collect();
        all.order();
        for (a, b) in all {
            // A choice that ends at the beginning of a line does not mean that line.
            let to = if b.1 == 0 && b.0 > a.0 { b.0 } else { b.0 + 1 };
            match v.last_mut() {
                Some(l) if a.0 < l.end => l.end = l.end.max(to),
                _ => v.push(a.0..to),
            }
        }
        v
    }
    /// Move lines in, or out again.
    pub fn indent(&mut self, out: bool, unit: &str) {
        let tab = if unit == "\t" { 4 } else { unit.len() };
        let mut v = vec![];
        for y in self.picked().into_iter().flatten() {
            let l = &self.lines[y];
            if out {
                let n = if l.starts_with('\t') { 1 } else { l.bytes().take(tab).take_while(|b| *b == b' ').count() };
                v.push(((y, 0), (y, n), String::new()));
            } else if !l.is_empty() {
                v.push(((y, 0), (y, 0), unit.to_string()));
            }
        }
        self.over_lines(v);
    }
    /// The Tab key.
    pub fn tab(&mut self, unit: &str) {
        if self.sel.iter().any(|s| s.span().0 .0 != s.span().1 .0) {
            return self.indent(false, unit);
        }
        if unit == "\t" {
            return self.insert(unit);
        }
        let n = unit.len();
        let v = self.sel.iter().map(|s| (s.span().0, s.span().1, " ".repeat(n - self.lines[s.span().0 .0][..s.span().0 .1].chars().count() % n))).collect();
        self.change(v, Kind::Other, None);
    }
    fn over_lines(&mut self, v: Vec<(At, At, String)>) {
        let keep = self.sel.clone();
        self.change(v, Kind::Other, Some(keep));
    }
    /// Make lines a comment, or text again.
    pub fn comment(&mut self, mark: &str) {
        if mark.is_empty() {
            return;
        }
        let all: Vec<usize> = self.picked().into_iter().flatten().filter(|y| !self.lines[*y].trim().is_empty()).collect();
        let on = all.iter().any(|y| !self.lines[*y].trim_start().starts_with(mark));
        let lead = |l: &str| l.len() - l.trim_start().len();
        let first = all.iter().map(|y| lead(&self.lines[*y])).min().unwrap_or(0);
        let v = all
            .iter()
            .map(|y| {
                if on {
                    ((*y, first), (*y, first), format!("{mark} "))
                } else {
                    let a = lead(&self.lines[*y]);
                    let rest = &self.lines[*y][a + mark.len()..];
                    ((*y, a), (*y, a + mark.len() + rest.starts_with(' ') as usize), String::new())
                }
            })
            .collect();
        self.over_lines(v);
    }
    /// Lines change places with the one above or below.
    pub fn carry(&mut self, up: bool) {
        let all = self.picked();
        if up && all.first().is_none_or(|r| r.start == 0) || !up && all.last().is_none_or(|r| r.end >= self.lines.len()) {
            return;
        }
        let mut v = vec![];
        for r in &all {
            let own = self.lines[r.clone()].join("\n");
            let last = self.lines[r.end - 1].len();
            if up {
                v.push(((r.start - 1, 0), (r.end - 1, last), format!("{own}\n{}", self.lines[r.start - 1])));
            } else {
                v.push(((r.start, 0), (r.end, self.lines[r.end].len()), format!("{}\n{own}", self.lines[r.end])));
            }
        }
        let by = |y: usize| if up { y - 1 } else { y + 1 };
        let sel: Vec<Sel> = self.sel.iter().map(|s| Sel::new((by(s.from.0), s.from.1), (by(s.at.0), s.at.1))).collect();
        self.change(v, Kind::Other, None);
        self.sel = sel.into_iter().map(|s| Sel::new(self.fit(s.from), self.fit(s.at))).collect();
        if let Some(l) = self.back.last_mut() {
            l.after = self.sel.clone();
        }
    }
    /// The same lines once more, below.
    pub fn twice(&mut self) {
        let v = self.picked().into_iter().map(|r| ((r.start, 0), (r.start, 0), format!("{}\n", self.lines[r].join("\n")))).collect();
        self.over_lines(v);
    }
    pub fn drop_lines(&mut self) {
        let v = self
            .picked()
            .into_iter()
            .map(|r| match () {
                _ if r.end < self.lines.len() => ((r.start, 0), (r.end, 0), String::new()),
                _ if r.start > 0 => ((r.start - 1, self.lines[r.start - 1].len()), (r.end - 1, self.lines[r.end - 1].len()), String::new()),
                _ => ((0, 0), self.end(), String::new()),
            })
            .collect();
        self.change(v, Kind::Other, None);
    }
    /// A line of its own below this one, or above it.
    pub fn open_line(&mut self, above: bool) {
        let v = self
            .sel
            .iter()
            .map(|s| {
                let y = s.at.0;
                let lead: String = self.lines[y].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                if above {
                    ((y, 0), (y, 0), format!("{lead}\n"))
                } else {
                    let e = (y, self.lines[y].len());
                    (e, e, format!("\n{lead}"))
                }
            })
            .collect();
        self.change(v, Kind::Other, None);
        if above {
            self.sel.iter_mut().for_each(|s| *s = Sel::caret((s.at.0 - 1, self.lines[s.at.0 - 1].len())));
        }
    }
    /// Do something with every piece that is chosen.
    pub fn each(&mut self, f: impl Fn(&str) -> String) {
        let v: Vec<(At, At, String)> = self.sel.iter().filter(|s| !s.empty()).map(|s| (s.span().0, s.span().1, f(&self.slice(s.span().0, s.span().1)))).collect();
        self.change(v, Kind::Other, None);
    }
    /// Another text in place of all of it, as one step.
    pub fn replace_all(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n");
        let at = self.main().at;
        self.change(vec![((0, 0), self.end(), s)], Kind::Other, None);
        self.sel = vec![Sel::caret(self.fit(at))];
    }
    /// Put this where something was found.
    pub fn swap(&mut self, v: &[(At, At)], with: &str) {
        self.change(v.iter().map(|x| (x.0, x.1, with.to_string())).collect(), Kind::Other, None);
        self.sel = vec![self.main()];
    }

    // Going through it.

    fn left(&self, at: At) -> At {
        let l = &self.lines[at.0];
        if at.1 == 0 {
            return if at.0 == 0 { at } else { (at.0 - 1, self.lines[at.0 - 1].len()) };
        }
        let mut i = at.1;
        // Signs that belong to the letter before go with it.
        for (n, c) in l[..at.1].char_indices().rev() {
            i = n;
            let joined = l[..n].ends_with('\u{200d}');
            if wide(c) != 0 && !joined && !(0x1F3FB..=0x1F3FF).contains(&(c as u32)) {
                break;
            }
        }
        (at.0, i)
    }
    fn right(&self, at: At) -> At {
        let l = &self.lines[at.0];
        if at.1 >= l.len() {
            return if at.0 + 1 < self.lines.len() { (at.0 + 1, 0) } else { at };
        }
        let mut last = ' ';
        for (n, c) in l[at.1..].char_indices() {
            if n > 0 && wide(c) != 0 && last != '\u{200d}' && !(0x1F3FB..=0x1F3FF).contains(&(c as u32)) {
                return (at.0, at.1 + n);
            }
            last = c;
        }
        (at.0, l.len())
    }
    /// Where this leads, and the column that is wanted from there.
    fn goes(&self, at: At, g: Go, grid: Grid, want: Option<usize>) -> (At, Option<usize>) {
        let l = &self.lines[at.0];
        let to = match g {
            Go::Left => self.left(at),
            Go::Right => self.right(at),
            Go::WordLeft => {
                if at.1 == 0 {
                    return (self.left(at), None);
                }
                let mut i = at.1;
                let mut k = 0;
                for (n, c) in l[..at.1].char_indices().rev() {
                    let q = kind_of(c);
                    if k != 0 && q != k {
                        break;
                    }
                    (k, i) = (k.max(q), n);
                }
                (at.0, i)
            }
            Go::WordRight => {
                if at.1 == l.len() {
                    return (self.right(at), None);
                }
                let first = l[at.1..].chars().next().map_or(0, kind_of);
                let mut gap = first == 0;
                for (n, c) in l[at.1..].char_indices() {
                    let q = kind_of(c);
                    if q == 0 {
                        gap = true;
                    } else if gap || q != first {
                        return ((at.0, at.1 + n), None);
                    }
                }
                (at.0, l.len())
            }
            Go::Home => {
                let parts = grid.parts(l);
                let p = parts.partition_point(|b| *b <= at.1) - 1;
                let text = l.len() - l.trim_start().len();
                (
                    at.0,
                    if p > 0 {
                        parts[p]
                    } else if at.1 == text {
                        0
                    } else {
                        text
                    },
                )
            }
            Go::End => {
                let parts = grid.parts(l);
                let p = parts.partition_point(|b| *b <= at.1);
                (at.0, parts.get(p).map_or(l.len(), |b| self.left((at.0, *b)).1))
            }
            Go::Top => (0, 0),
            Go::Bottom => self.end(),
            Go::Up(n) | Go::Down(n) => {
                let parts = grid.parts(l);
                let mut p = parts.partition_point(|b| *b <= at.1) - 1;
                let want = want.unwrap_or_else(|| grid.col(&l[parts[p]..], at.1 - parts[p]));
                let mut y = at.0;
                let mut parts = parts;
                let up = matches!(g, Go::Up(_));
                for _ in 0..n {
                    if up {
                        if p > 0 {
                            p -= 1;
                        } else if y > 0 {
                            y -= 1;
                            parts = grid.parts(&self.lines[y]);
                            p = parts.len() - 1;
                        } else {
                            return ((0, 0), Some(want));
                        }
                    } else if p + 1 < parts.len() {
                        p += 1;
                    } else if y + 1 < self.lines.len() {
                        y += 1;
                        parts = grid.parts(&self.lines[y]);
                        p = 0;
                    } else {
                        return (self.end(), Some(want));
                    }
                }
                let l = &self.lines[y];
                let e = parts.get(p + 1).copied().unwrap_or(l.len());
                let mut x = parts[p] + grid.byte(&l[parts[p]..e], want as f32);
                if p + 1 < parts.len() && x == e {
                    // The end of this part is the beginning of the next one.
                    x = self.left((y, x)).1;
                }
                return ((y, x), Some(want));
            }
        };
        (to, None)
    }
    pub fn go(&mut self, g: Go, choose: bool, grid: Grid) {
        let mut v = std::mem::take(&mut self.sel);
        for s in &mut v {
            // Without Shift the choice ends at its edge.
            if !choose && !s.empty() && matches!(g, Go::Left | Go::Right) {
                let (a, b) = s.span();
                *s = Sel::caret(if g == Go::Left { a } else { b });
                continue;
            }
            let (to, want) = self.goes(s.at, g, grid, s.want);
            *s = Sel { from: if choose { s.from } else { to }, at: to, want };
        }
        self.sel = v;
        self.merge_keep();
    }
    fn merge_keep(&mut self) {
        if self.sel.len() > 1 {
            self.merge();
        }
    }
    pub fn set(&mut self, from: At, at: At) {
        self.sel = vec![Sel::new(self.fit(from), self.fit(at))];
    }
    /// One more place; a second time there takes it away.
    pub fn also(&mut self, from: At, at: At) {
        let s = Sel::new(self.fit(from), self.fit(at));
        if let Some(i) = self.sel.iter().position(|o| *o == s).filter(|_| self.sel.len() > 1) {
            self.sel.remove(i);
        } else {
            self.sel.push(s);
            self.merge();
        }
    }
    /// Pull the last one to here.
    pub fn pull(&mut self, at: At) {
        let at = self.fit(at);
        let s = self.sel.last_mut().unwrap();
        (s.at, s.want) = (at, None);
    }
    pub fn all(&mut self) {
        self.sel = vec![Sel::new((0, 0), self.end())];
    }
    pub fn word_at(&self, at: At) -> (At, At) {
        let l = &self.lines[at.0];
        let at = (at.0, at.1.min(l.len()));
        let k = l[at.1..].chars().next().map(kind_of).filter(|k| *k == 1).or(l[..at.1].chars().next_back().map(kind_of).filter(|k| *k == 1)).or(l[at.1..].chars().next().map(kind_of));
        let Some(k) = k else { return (at, at) };
        let a = l[..at.1].char_indices().rev().take_while(|c| kind_of(c.1) == k).last().map_or(at.1, |c| c.0);
        let b = at.1 + l[at.1..].char_indices().find(|c| kind_of(c.1) != k).map_or(l.len() - at.1, |c| c.0);
        ((at.0, a), (at.0, b))
    }
    /// The word here, then the next place where the same stands.
    pub fn next_same(&mut self) -> bool {
        let s = self.main();
        if s.empty() {
            let (a, b) = self.word_at(s.at);
            let i = self.sel.len() - 1;
            self.sel[i] = Sel::new(a, b);
            return a != b;
        }
        let what = self.slice(s.span().0, s.span().1);
        if what.contains('\n') {
            return false;
        }
        let all = self.find(&what, true, false);
        let after = s.span().1;
        let taken = |p: &&(At, At)| !self.sel.iter().any(|s| s.span() == **p);
        let Some(&(a, b)) = all.iter().filter(taken).find(|p| p.0 >= after).or_else(|| all.iter().find(taken)) else { return false };
        self.sel.push(Sel::new(a, b));
        true
    }
    pub fn every_same(&mut self) {
        let s = self.main();
        let (a, b) = if s.empty() { self.word_at(s.at) } else { s.span() };
        let what = self.slice(a, b);
        if a.0 == b.0 && a != b {
            self.sel = self.find(&what, true, false).into_iter().take(5000).map(|p| Sel::new(p.0, p.1)).collect();
        }
    }

    // Finding something.

    pub fn find(&self, what: &str, exact: bool, whole: bool) -> Vec<(At, At)> {
        let mut v = vec![];
        if what.is_empty() || what.contains('\n') {
            return v;
        }
        let low = what.to_lowercase();
        let ascii = what.is_ascii();
        let w = what.as_bytes();
        for (y, l) in self.lines.iter().enumerate() {
            if l.len() < what.len() && (exact || ascii) {
                continue;
            }
            let mut add = |a: usize, b: usize| {
                let edge = |c: Option<char>| c.is_none_or(|c| kind_of(c) != 1);
                if !whole || edge(l[..a].chars().next_back()) && edge(l[b..].chars().next()) {
                    v.push(((y, a), (y, b)));
                }
            };
            if exact {
                l.match_indices(what).for_each(|(i, m)| add(i, i + m.len()));
            } else if ascii {
                let b = l.as_bytes();
                let (lo, up) = (w[0].to_ascii_lowercase(), w[0].to_ascii_uppercase());
                let mut i = 0;
                while i + w.len() <= b.len() {
                    if (b[i] == lo || b[i] == up) && b[i..i + w.len()].eq_ignore_ascii_case(w) {
                        add(i, i + w.len());
                        i += w.len();
                    } else {
                        i += 1;
                    }
                }
            } else {
                // Letters whose small form is longer are rare enough to be compared one by one.
                let cs: Vec<(usize, char)> = l.char_indices().collect();
                let mut i = 0;
                while i < cs.len() {
                    let mut left = low.as_str();
                    let mut j = i;
                    while j < cs.len() && !left.is_empty() {
                        let c: String = cs[j].1.to_lowercase().collect();
                        match left.strip_prefix(c.as_str()) {
                            Some(r) => left = r,
                            None => break,
                        }
                        j += 1;
                    }
                    if left.is_empty() {
                        add(cs[i].0, cs.get(j).map_or(l.len(), |c| c.0));
                        i = j;
                    } else {
                        i += 1;
                    }
                }
            }
        }
        v
    }
    /// The bracket at a place and the one that belongs to it. Looks no further than some thousand lines.
    pub fn bracket(&self, at: At) -> Option<(At, At)> {
        const OPEN: &str = "([{";
        const SHUT: &str = ")]}";
        let l = &self.lines[at.0];
        let next = l[at.1..].chars().next().filter(|c| OPEN.contains(*c) || SHUT.contains(*c)).map(|c| (c, at.1));
        let (c, x) = next.or_else(|| l[..at.1].chars().next_back().filter(|c| OPEN.contains(*c) || SHUT.contains(*c)).map(|c| (c, at.1 - 1)))?;
        let mut depth = 0;
        if let Some(k) = OPEN.find(c) {
            let d = SHUT.as_bytes()[k];
            for y in at.0..(at.0 + 5000).min(self.lines.len()) {
                let from = if y == at.0 { x } else { 0 };
                for (i, b) in self.lines[y].bytes().enumerate().skip(from) {
                    depth += (b == c as u8) as i32 - (b == d) as i32;
                    if depth == 0 && b == d {
                        return Some(((at.0, x), (y, i)));
                    }
                }
            }
        } else {
            let d = OPEN.as_bytes()[SHUT.find(c)?];
            for y in (at.0.saturating_sub(5000)..=at.0).rev() {
                let b = self.lines[y].as_bytes();
                let to = if y == at.0 { x + 1 } else { b.len() };
                for i in (0..to).rev() {
                    depth += (b[i] == c as u8) as i32 - (b[i] == d) as i32;
                    if depth == 0 && b[i] == d {
                        return Some(((y, i), (at.0, x)));
                    }
                }
            }
        }
        None
    }
    /// Letters, words.
    pub fn count(&self) -> (usize, usize) {
        self.lines.iter().fold((0, 0), |n, l| (n.0 + l.chars().count(), n.1 + l.split_whitespace().count()))
    }
    /// What it is indented with: a tab, or so many spaces.
    pub fn unit(&self) -> Option<String> {
        let mut last = 0;
        let mut by = [0usize; 9];
        for l in self.lines.iter().take(3000).filter(|l| !l.trim().is_empty()) {
            if l.starts_with('\t') {
                by[0] += 1;
                continue;
            }
            let n = l.bytes().take_while(|b| *b == b' ').count();
            let d = n.abs_diff(last);
            if (2..=8).contains(&d) {
                by[d] += 1;
            }
            last = n;
        }
        let (i, n) = by.iter().enumerate().max_by_key(|(i, n)| (**n, 9 - *i))?;
        (*n > 0).then(|| if i == 0 { "\t".into() } else { " ".repeat(i) })
    }
}

/// How a file writes its letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Code {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16,
    Utf16Be,
    /// The old one of this computer's language.
    Old,
}
impl Code {
    pub const ALL: [Code; 5] = [Code::Utf8, Code::Utf8Bom, Code::Utf16, Code::Utf16Be, Code::Old];
    pub fn name(self) -> &'static str {
        match self {
            Code::Utf8 => "UTF-8",
            Code::Utf8Bom => "UTF-8 BOM",
            Code::Utf16 => "UTF-16 LE",
            Code::Utf16Be => "UTF-16 BE",
            Code::Old => "ANSI",
        }
    }
    /// What a file with these bytes is most likely written in. `None`: it is no text at all.
    pub fn guess(b: &[u8]) -> Option<Code> {
        if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
            return Some(Code::Utf8Bom);
        }
        if b.starts_with(&[0xFF, 0xFE]) {
            return Some(Code::Utf16);
        }
        if b.starts_with(&[0xFE, 0xFF]) {
            return Some(Code::Utf16Be);
        }
        let head = &b[..b.len().min(8000)];
        if head.contains(&0) {
            // Every second byte is nothing: letters of two bytes without the mark at the beginning.
            let zeros = |odd: usize| head.iter().skip(odd).step_by(2).filter(|b| **b == 0).count();
            let (a, b) = (zeros(0), zeros(1));
            return if b * 4 > head.len() && a * 10 < b {
                Some(Code::Utf16)
            } else if a * 4 > head.len() && b * 10 < a {
                Some(Code::Utf16Be)
            } else {
                None
            };
        }
        Some(if std::str::from_utf8(b).is_ok() { Code::Utf8 } else { Code::Old })
    }
    /// `old`: reads the old one.
    pub fn read(self, b: &[u8], old: impl Fn(&[u8]) -> String) -> String {
        let two = |b: &[u8], big: bool| {
            let v: Vec<u16> = b.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            String::from_utf16_lossy(v.strip_prefix(&[0xFEFF]).unwrap_or(&v))
        };
        match self {
            Code::Utf8 | Code::Utf8Bom => String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).into_owned(),
            Code::Utf16 => two(b, false),
            Code::Utf16Be => two(b, true),
            Code::Old => old(b),
        }
    }
    /// `None`: the old one does not know a letter of it.
    pub fn write(self, s: &str, old: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        Some(match self {
            Code::Utf8 => s.as_bytes().to_vec(),
            Code::Utf8Bom => [&[0xEF, 0xBB, 0xBF], s.as_bytes()].concat(),
            Code::Utf16 => [0xFEFF].into_iter().chain(s.encode_utf16()).flat_map(u16::to_le_bytes).collect(),
            Code::Utf16Be => [0xFEFF].into_iter().chain(s.encode_utf16()).flat_map(u16::to_be_bytes).collect(),
            Code::Old => old(s)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: Grid = Grid { cols: 0, tab: 4 };
    fn at(d: &Doc) -> Vec<At> {
        d.sel.iter().map(|s| s.at).collect()
    }
    #[test]
    fn typing_and_steps_back() {
        let mut d = Doc::new("one\r\ntwo");
        assert_eq!((d.len(), d.text("\r\n")), (2, "one\r\ntwo".into()));
        assert!(!d.dirty());
        d.set((0, 3), (0, 3));
        "abc de".chars().for_each(|c| d.letter(c, false));
        assert_eq!(d.line(0), "oneabc de");
        assert!(d.dirty());
        d.undo();
        assert_eq!(d.line(0), "oneabc");
        d.undo();
        assert_eq!((d.line(0), at(&d)), ("one", vec![(0, 3)]));
        assert!(!d.dirty() && !d.undo());
        d.redo();
        d.redo();
        assert_eq!((d.line(0), at(&d)), ("oneabc de", vec![(0, 9)]));
        d.set_saved(true);
        assert!(!d.dirty());
        // What is typed after saving is a step of its own.
        d.letter('x', false);
        assert!(d.dirty());
        d.undo();
        assert!(!d.dirty());
        d.set((0, 1), (1, 2));
        d.insert("X\nY\nZ");
        assert_eq!((d.text("\n"), at(&d)), ("oX\nY\nZo".into(), vec![(2, 1)]));
        d.undo();
        assert_eq!(d.text("\n"), "oneabc de\ntwo");
    }
    #[test]
    fn many_places_at_once() {
        let mut d = Doc::new("a = 1\nb = a\na a");
        d.set((0, 0), (0, 0));
        assert!(d.next_same());
        assert_eq!(d.chosen(), "a");
        while d.next_same() {}
        assert_eq!(d.sel.len(), 4);
        d.insert("long");
        assert_eq!(d.text("\n"), "long = 1\nb = long\nlong long");
        d.letter('s', false);
        assert_eq!(d.text("\n"), "longs = 1\nb = longs\nlongs longs");
        d.undo();
        d.undo();
        assert_eq!(d.text("\n"), "a = 1\nb = a\na a");
        d.every_same();
        d.go(Go::Right, false, G);
        d.wipe(Go::Left, G);
        assert_eq!(d.text("\n"), " = 1\nb = \n ");
        d.undo();
        d.sel = vec![Sel::caret((0, 0)), Sel::caret((1, 0))];
        d.paste("x\ny");
        assert_eq!(d.text("\n"), "xa = 1\nyb = a\na a");
        d.sel = vec![Sel::caret((0, 0)), Sel::caret((1, 0)), Sel::caret((2, 0))];
        d.go(Go::Up(1), false, G);
        assert_eq!(d.sel.len(), 2);
    }
    #[test]
    fn moving() {
        let mut d = Doc::new("  let word_a = f(x);\n\nlast 👩‍💻é");
        let go = |d: &mut Doc, g: Go| {
            d.go(g, false, G);
            d.main().at
        };
        assert_eq!(go(&mut d, Go::Home), (0, 2));
        assert_eq!(go(&mut d, Go::Home), (0, 0));
        assert_eq!(go(&mut d, Go::WordRight), (0, 2));
        assert_eq!(go(&mut d, Go::WordRight), (0, 6));
        assert_eq!(go(&mut d, Go::WordRight), (0, 13));
        assert_eq!(go(&mut d, Go::WordLeft), (0, 6));
        assert_eq!(go(&mut d, Go::End), (0, 20));
        assert_eq!(go(&mut d, Go::Down(1)), (1, 0));
        // It remembers where it wanted to be.
        assert_eq!(go(&mut d, Go::Up(1)), (0, 20));
        let e = go(&mut d, Go::Bottom);
        assert_eq!(go(&mut d, Go::Left), (2, e.1 - "é".len()));
        assert_eq!(go(&mut d, Go::Left), (2, 5));
        assert_eq!(go(&mut d, Go::Right), (2, e.1 - "é".len()));
        d.set((0, 4), (0, 9));
        assert_eq!(go(&mut d, Go::Left), (0, 4));
        assert_eq!(d.word_at((0, 8)), ((0, 6), (0, 12)));
    }
    #[test]
    fn long_lines_go_on_below() {
        let g = Grid { cols: 10, tab: 4 };
        let s = "one two three fourfivesixseven x";
        assert_eq!(g.parts(s), vec![0, 8, 14, 24]);
        assert_eq!(g.parts("0123456789"), vec![0]);
        assert_eq!(g.parts("0123456789ab"), vec![0, 10]);
        assert_eq!((g.col("a\tb", 2), g.byte("a\tb", 3.2), g.byte("a\tb", 1.0)), (4, 2, 1));
        let mut d = Doc::new(&format!("{s}\nab"));
        d.set((0, 2), (0, 2));
        d.go(Go::Down(1), false, g);
        assert_eq!(d.main().at, (0, 10));
        d.go(Go::Down(3), false, g);
        assert_eq!(d.main().at, (1, 2));
        d.go(Go::Up(1), false, g);
        assert_eq!(d.main().at, (0, 26));
        d.go(Go::Home, false, g);
        assert_eq!(d.main().at, (0, 24));
        d.set((0, 0), (0, 0));
        d.go(Go::End, false, g);
        assert_eq!(d.main().at, (0, 7));
    }
    #[test]
    fn help_with_code() {
        let mut d = Doc::new("");
        "fn a(".chars().for_each(|c| d.letter(c, true));
        assert_eq!(d.line(0), "fn a()");
        d.letter(')', true);
        assert_eq!((d.line(0), d.main().at), ("fn a()", (0, 6)));
        " {".chars().for_each(|c| d.letter(c, true));
        d.enter(true, "    ");
        assert_eq!((d.text("\n"), d.main().at), ("fn a() {\n    \n}".into(), (1, 4)));
        d.insert("x");
        d.wipe(Go::Left, G);
        d.wipe(Go::Left, G);
        assert_eq!(d.text("\n"), "fn a() {\n\n}");
        d.letter('(', true);
        d.wipe(Go::Left, G);
        assert_eq!(d.line(1), "");
        // Not in the middle of a word.
        let mut d = Doc::new("don");
        d.set((0, 3), (0, 3));
        d.letter('\'', true);
        assert_eq!(d.line(0), "don'");
        d.set((0, 0), (0, 3));
        d.letter('(', true);
        assert_eq!((d.line(0), d.chosen().as_str()), ("(don)'", "don"));
        assert_eq!(Doc::new("a(b[c]{\n})").bracket((0, 1)), Some(((0, 1), (1, 1))));
        assert_eq!(Doc::new("a(b[c]{\n})").bracket((1, 0)), Some(((0, 6), (1, 0))));
        assert_eq!(Doc::new("a\n  b\n    c\n  d").unit(), Some("  ".into()));
        assert_eq!(Doc::new("a\n\tb").unit(), Some("\t".into()));
    }
    #[test]
    fn whole_lines() {
        let mut d = Doc::new("a\nb\nc\nd");
        d.set((1, 0), (2, 1));
        d.carry(true);
        assert_eq!((d.text("\n"), d.chosen()), ("b\nc\na\nd".into(), "b\nc".into()));
        d.carry(false);
        d.carry(false);
        assert_eq!(d.text("\n"), "a\nd\nb\nc");
        d.carry(false);
        assert_eq!(d.text("\n"), "a\nd\nb\nc");
        d.indent(false, "  ");
        assert_eq!(d.text("\n"), "a\nd\n  b\n  c");
        d.comment("//");
        assert_eq!(d.text("\n"), "a\nd\n  // b\n  // c");
        d.comment("//");
        d.indent(true, "  ");
        assert_eq!(d.text("\n"), "a\nd\nb\nc");
        d.drop_lines();
        assert_eq!(d.text("\n"), "a\nd");
        d.set((0, 0), (0, 0));
        d.twice();
        assert_eq!((d.text("\n"), d.main().at), ("a\na\nd".into(), (1, 0)));
        d.open_line(true);
        assert_eq!((d.text("\n"), d.main().at), ("a\n\na\nd".into(), (1, 0)));
        d.all();
        d.each(|s| s.to_uppercase());
        assert_eq!(d.text("\n"), "A\n\nA\nD");
    }
    #[test]
    fn finding() {
        let mut d = Doc::new("Zażółć żółw\nzażółć, Word word words");
        assert_eq!(d.find("ZAŻÓŁĆ", false, false).len(), 2);
        assert_eq!(d.find("word", false, false).len(), 3);
        assert_eq!(d.find("word", true, false).len(), 2);
        let v = d.find("word", false, true);
        assert_eq!(v.len(), 2);
        d.swap(&v, "x");
        assert_eq!(d.line(1), "zażółć, x x words");
        d.undo();
        assert_eq!(d.line(1), "zażółć, Word word words");
    }
    #[test]
    fn letters_of_files() {
        let old = |_: &[u8]| "old".to_string();
        for c in [Code::Utf8, Code::Utf8Bom, Code::Utf16, Code::Utf16Be] {
            let b = c.write("zażółć 😀", |_| None).unwrap();
            assert_eq!(Code::guess(&b), Some(c));
            assert_eq!(c.read(&b, old), "zażółć 😀");
        }
        assert_eq!(Code::guess(b"za\xbf\xf3\xb3\xe6"), Some(Code::Old));
        assert_eq!(Code::guess(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff"), None);
        assert_eq!(Code::guess(b"a\0b\0c\0"), Some(Code::Utf16));
    }
    /// Whatever is done, every step back leads to where it began.
    #[test]
    fn nothing_is_lost() {
        let start = "fn main() {\n\tlet x = \"zażółć\";\n    print(x)\n}\n";
        let mut d = Doc::new(start);
        let mut r = 7u32;
        let mut n = |m: usize| {
            r = r.wrapping_mul(1103515245).wrapping_add(12345);
            (r >> 16) as usize % m
        };
        for _ in 0..3000 {
            let p = (n(8), n(20));
            let q = (n(8), n(20));
            match n(14) {
                0 => d.set(p, q),
                1 => d.also(p, q),
                2 => d.letter(['a', '(', '"', ')', ' ', 'ż'][n(6)], true),
                3 => d.enter(true, "\t"),
                4 => d.wipe(Go::Left, G),
                5 => d.wipe(Go::WordRight, G),
                6 => d.carry(n(2) == 0),
                7 => d.comment("//"),
                8 => d.indent(n(2) == 0, "    "),
                9 => d.twice(),
                10 => d.go([Go::Up(1), Go::Down(2), Go::End, Go::WordLeft][n(4)], n(2) == 0, Grid { cols: 9, tab: 4 }),
                11 => d.paste("a\nb"),
                12 => _ = d.undo(),
                _ => d.drop_lines(),
            }
            for s in &d.sel {
                assert_eq!((d.fit(s.at), d.fit(s.from)), (s.at, s.from));
            }
            if d.len() > 200 {
                d.replace_all(start);
            }
        }
        let end = d.text("\n");
        let mut steps = 0;
        while d.undo() {
            steps += 1;
        }
        assert_eq!(d.text("\n"), start);
        (0..steps).for_each(|_| _ = d.redo());
        assert_eq!(d.text("\n"), end);
    }
}
