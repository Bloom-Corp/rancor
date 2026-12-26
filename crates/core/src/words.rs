//! Words found in a picture, and choosing some of them the way one does in a text.
use crate::{rect, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// Which line it is in. Lines come one after the other.
    pub line: usize,
    pub r: Rect,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub list: Vec<Word>,
    /// Where choosing began, and where it is now.
    pub chosen: Option<(usize, usize)>,
}
/// Writing without spaces between its words.
fn dense(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}
impl Words {
    pub fn new(list: Vec<Word>) -> Words {
        Words { list, chosen: None }
    }
    /// The word at this place, or right beside it.
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.list.iter().position(|w| w.r.inset(-w.r.h * 0.35, -w.r.h * 0.2).contains(x, y))
    }
    /// The word that is meant when the pointer is somewhere between them: first the line counts, then how far along it is.
    pub fn near(&self, x: f32, y: f32) -> Option<usize> {
        let off = |a: f32, b: f32, v: f32| (a - v).max(v - b).max(0.0);
        let cost = |r: &Rect| off(r.y, r.bottom(), y) * 4.0 + off(r.x, r.right(), x);
        (0..self.list.len()).min_by(|a, b| cost(&self.list[*a].r).total_cmp(&cost(&self.list[*b].r)))
    }
    pub fn all(&mut self) {
        self.chosen = self.list.len().checked_sub(1).map(|n| (0, n));
    }
    /// The whole line of a word.
    pub fn line(&mut self, i: usize) {
        let Some(n) = self.list.get(i).map(|w| w.line) else { return };
        let first = self.list.iter().position(|w| w.line == n);
        let last = self.list.iter().rposition(|w| w.line == n);
        self.chosen = first.zip(last);
    }
    fn taken(&self) -> &[Word] {
        self.chosen.map_or(&[], |(a, b)| self.list.get(a.min(b)..=a.max(b)).unwrap_or(&[]))
    }
    /// What is chosen, or everything.
    pub fn text(&self) -> String {
        let v = if self.chosen.is_some() { self.taken() } else { &self.list };
        let mut s = String::new();
        for (i, w) in v.iter().enumerate() {
            if let Some(was) = i.checked_sub(1).map(|i| &v[i]) {
                let close = s.chars().next_back().is_some_and(dense) && w.text.chars().next().is_some_and(dense);
                if was.line != w.line {
                    s.push('\n');
                } else if !close {
                    s.push(' ');
                }
            }
            s.push_str(&w.text);
        }
        s
    }
    /// What is lit: one stripe for every line.
    pub fn stripes(&self) -> Vec<Rect> {
        self.taken()
            .chunk_by(|a, b| a.line == b.line)
            .map(|l| {
                let (x, y) = (l.iter().fold(f32::MAX, |m, w| m.min(w.r.x)), l.iter().fold(f32::MAX, |m, w| m.min(w.r.y)));
                let (a, b) = (l.iter().fold(0.0f32, |m, w| m.max(w.r.right())), l.iter().fold(0.0f32, |m, w| m.max(w.r.bottom())));
                let air = (b - y) * 0.12;
                rect(x, y, a - x, b - y).inset(-air, -air)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page() -> Words {
        let w = |line: usize, x: f32, t: &str| Word { line, r: rect(x, line as f32 * 30.0, 40.0, 20.0), text: t.into() };
        Words::new(vec![w(0, 0.0, "Hello"), w(0, 50.0, "big"), w(0, 100.0, "world"), w(1, 0.0, "日"), w(1, 50.0, "本"), w(2, 0.0, "end")])
    }
    #[test]
    fn choosing_like_in_a_text() {
        let mut p = page();
        assert_eq!((p.at(60.0, 10.0), p.at(400.0, 10.0), p.near(400.0, 12.0), p.near(-9.0, 61.0)), (Some(1), None, Some(2), Some(5)));
        assert_eq!(p.text(), "Hello big world\n日本\nend");
        // Backwards is as good.
        p.chosen = Some((3, 1));
        assert_eq!(p.text(), "big world\n日");
        let s = p.stripes();
        assert_eq!(s.len(), 2);
        assert!(s[0].x < 50.0 && s[0].right() > 140.0 && s[0].right() < 150.0);
        p.line(4);
        assert_eq!(p.text(), "日本");
        p.all();
        assert_eq!(p.stripes().len(), 3);
        assert!(Words::default().near(1.0, 1.0).is_none() && Words::default().text().is_empty());
    }
}
