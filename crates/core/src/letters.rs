//! Letters on everything that can be clicked, and the little bar that comes when text is marked: what has to be worked out
//! for them.
use crate::order::Order as _;
use crate::{rect, Rect};

/// The keys under the fingers first. No two of them look alike.
const KEYS: &str = "FJDKSLAGHEIRUWOCMNPTV";

/// So many short words of which none begins like another, so that nobody has to press Enter. The shortest come first.
pub fn codes(n: usize) -> Vec<String> {
    let keys: Vec<char> = KEYS.chars().collect();
    let k = keys.len();
    if n == 0 {
        return vec![];
    }
    let mut long = 1;
    while k.pow(long) < n {
        long += 1;
    }
    // Words of this many letters, except for the last keys of all: words that begin with them are one letter shorter.
    let of = |len: u32, mut i: usize| {
        let mut w = vec![' '; len as usize];
        for c in w.iter_mut().rev() {
            *c = keys[i % k];
            i /= k;
        }
        w.into_iter().collect::<String>()
    };
    if long == 1 {
        return (0..n).map(|i| of(1, i)).collect();
    }
    let short = k.pow(long - 1);
    // Every short word that is given up makes room for as many as there are keys.
    let given = (n - short).div_ceil(k - 1);
    let keep = short - given;
    (0..keep).map(|i| of(long - 1, i)).chain((0..n - keep).map(|i| of(long, keep * k + i))).collect()
}

/// Is that key one of them?
pub fn is_key(c: char) -> bool {
    KEYS.contains(c)
}

/// Things that lie on each other are one thing: a link and the picture in it, a row and its name. Those that stay, in the
/// order in which they are read.
pub fn thin(all: &[Rect], within: Rect) -> Vec<usize> {
    let seen = |r: &Rect| {
        let (x, y) = (r.right().min(within.right()) - r.x.max(within.x), r.bottom().min(within.bottom()) - r.y.max(within.y));
        r.w >= 5.0 && r.h >= 5.0 && x >= 4.0 && y >= 4.0
    };
    let mut v: Vec<usize> = (0..all.len()).filter(|i| seen(&all[*i])).collect();
    v.order_by(|a, b| {
        let (a, b) = (&all[*a], &all[*b]);
        ((a.cy() / 14.0).floor(), a.x).partial_cmp(&((b.cy() / 14.0).floor(), b.x)).unwrap_or(std::cmp::Ordering::Equal)
    });
    // Only what is near can lie on it, and it comes soon after.
    let mut out: Vec<usize> = vec![];
    'next: for i in v {
        let r = &all[i];
        for j in out.iter().rev() {
            let q = &all[*j];
            if r.cy() - q.cy() > 30.0 {
                break;
            }
            let same = (r.cx() - q.cx()).abs() < 5.0 && (r.cy() - q.cy()).abs() < 5.0;
            let corner = (r.x - q.x).abs() < 4.0 && (r.y - q.y).abs() < 4.0 && (r.h - q.h).abs() < 6.0;
            if same || corner {
                continue 'next;
            }
        }
        out.push(i);
    }
    out
}

/// Where a label of this size goes on each of them, so that no label lies on another if that can be helped.
pub fn labels(all: &[Rect], sizes: &[(f32, f32)], within: Rect) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::with_capacity(all.len());
    for (r, (w, h)) in all.iter().zip(sizes) {
        let small = r.w < w * 2.4 && r.h < h * 2.4;
        let (left, mid) = (r.x - 3.0, r.cy() - h / 2.0);
        let tries = if small {
            // On something small it hangs from the lower edge, so that one can still see what it is.
            [(r.cx() - w / 2.0, r.bottom() - h * 0.55), (r.cx() - w / 2.0, r.y - h * 0.45), (r.x - w * 0.6, mid), (r.right() - w * 0.4, mid)]
        } else {
            [(left, if r.h > h * 3.0 { r.y - 2.0 } else { mid }), (left, r.y - h * 0.5), (left, r.bottom() - h * 0.5), (r.right() - w + 3.0, mid)]
        };
        let put = |(x, y): (f32, f32)| rect(x.min(within.right() - w).max(within.x), y.min(within.bottom() - h).max(within.y), *w, *h);
        let free = |q: &Rect| out.iter().rev().take(80).all(|o| q.right() <= o.x || o.right() <= q.x || q.bottom() <= o.y || o.bottom() <= q.y);
        let at = tries.iter().map(|t| put(*t)).find(free).unwrap_or_else(|| put(tries[0]));
        out.push(at);
    }
    out
}

/// So far the mouse goes at least when text is marked with it.
const FAR: i32 = 7;
/// Watches the main button: was something marked by pulling over it, or by clicking twice?
#[derive(Default)]
pub struct Marking {
    down: Option<(i32, i32)>,
    last: Option<(u64, (i32, i32))>,
    times: u32,
}
/// From where to where, and whether another click may still come and mark more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marked {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub again: bool,
}
impl Marking {
    /// The button goes down; `twice`: how many milliseconds two clicks may be apart.
    pub fn down(&mut self, now: u64, at: (i32, i32), twice: u64) {
        let near = |p: (i32, i32)| (p.0 - at.0).abs() < FAR && (p.1 - at.1).abs() < FAR;
        self.times = if self.last.is_some_and(|(t, p)| now.saturating_sub(t) <= twice && near(p)) { self.times + 1 } else { 1 };
        self.last = Some((now, at));
        self.down = Some(at);
    }
    pub fn up(&mut self, at: (i32, i32)) -> Option<Marked> {
        let from = self.down.take()?;
        let far = (from.0 - at.0).abs().max((from.1 - at.1).abs()) >= FAR;
        (far || self.times > 1).then_some(Marked { from, to: at, again: !far })
    }
    pub fn held(&self) -> bool {
        self.down.is_some()
    }
}

/// What was marked, without what other programs put between it.
pub fn words(t: &str) -> String {
    let t: String = t.replace("\r\n", "\n").chars().map(|c| if c == '\r' || c == '\u{b}' || c == '\u{2028}' { '\n' } else { c }).filter(|c| !matches!(c, '\u{fffc}' | '\0' | '\u{7}')).collect();
    t.trim().to_string()
}
/// Is it so close to where the mouse marked something that it is what was marked just now?
pub fn close(around: &Rect, from: (i32, i32), to: (i32, i32)) -> bool {
    let r = around.inset(-70.0, -50.0);
    [from, to].iter().any(|p| r.contains(p.0 as f32, p.1 as f32))
}
/// The page that translates it, into this language ("pl").
pub fn translation(t: &str, into: &str) -> String {
    let t: String = t.chars().take(4500).collect();
    format!("https://translate.google.com/?sl=auto&tl={into}&op=translate&text={}", crate::search::encode(&t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn no_word_begins_like_another() {
        let k = KEYS.len();
        assert_eq!(KEYS.chars().collect::<HashSet<_>>().len(), k);
        for n in [0, 1, 5, k, k + 1, k + 2, 60, 200, k * k, k * k + 1, 1500] {
            let v = codes(n);
            assert_eq!(v.len(), n);
            let all: HashSet<&str> = v.iter().map(|s| s.as_str()).collect();
            assert_eq!(all.len(), n, "{n}");
            for w in &v {
                assert!((1..w.len()).all(|i| !all.contains(&w[..i])), "{n}: {w}");
            }
            assert!(v.windows(2).all(|p| p[0].len() <= p[1].len()));
        }
        assert!(codes(k).iter().all(|w| w.len() == 1));
        assert_eq!(codes(k + 1).iter().filter(|w| w.len() == 1).count(), k - 1);
        assert!(codes(k * k).iter().all(|w| w.len() == 2));
    }
    #[test]
    fn one_letter_for_one_thing() {
        let page = rect(0.0, 0.0, 800.0, 600.0);
        // A link with a picture in it, one above it, something outside and something too small.
        let all =
            [rect(100.0, 100.0, 80.0, 20.0), rect(102.0, 101.0, 76.0, 18.0), rect(20.0, 10.0, 60.0, 20.0), rect(900.0, 10.0, 60.0, 20.0), rect(50.0, 50.0, 1.0, 1.0), rect(100.0, 101.0, 30.0, 18.0)];
        assert_eq!(thin(&all, page), [2, 0]);
        // Two buttons next to each other are two.
        let two = [rect(10.0, 10.0, 24.0, 24.0), rect(36.0, 10.0, 24.0, 24.0)];
        assert_eq!(thin(&two, page), [0, 1]);
        let l = labels(&two, &[(20.0, 16.0); 2], page);
        assert!(l[0].right() <= l[1].x && l[0].y >= 10.0);
        // At the edge it stays inside.
        let l = labels(&[rect(790.0, 590.0, 10.0, 10.0)], &[(20.0, 16.0)], page);
        assert!(l[0].right() <= 800.0 && l[0].bottom() <= 600.0);
    }
    #[test]
    fn marking_text() {
        let mut m = Marking::default();
        m.down(0, (10, 10), 500);
        assert!(m.held());
        assert_eq!(m.up((11, 12)), None);
        // A second click soon after marks a word.
        m.down(300, (11, 12), 500);
        assert!(m.up((11, 12)).unwrap().again);
        m.down(2000, (11, 12), 500);
        assert_eq!(m.up((11, 12)), None);
        m.down(4000, (11, 12), 500);
        assert_eq!(m.up((90, 14)), Some(Marked { from: (11, 12), to: (90, 14), again: false }));
        assert_eq!(m.up((90, 14)), None);
        assert!(close(&rect(0.0, 0.0, 100.0, 20.0), (300, 300), (120, 30)));
        assert!(!close(&rect(0.0, 0.0, 100.0, 20.0), (300, 300), (400, 30)));
    }
    #[test]
    fn what_was_marked() {
        assert_eq!(words("  one\r\ntwo\rthree\u{fffc} \n"), "one\ntwo\nthree");
        assert!(translation("a b&c", "pl").ends_with("tl=pl&op=translate&text=a%20b%26c"));
    }
}
