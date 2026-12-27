//! The ring: a few things to do, in a circle around the pointer. A flick towards one is enough, and so is a letter.
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// What it offers when there is nothing in the hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    /// Of an add-on.
    AddOn(crate::addon::Name),
    Shot,
    /// On the screen itself.
    Draw,
    /// An endless page for boxes and arrows.
    Board,
    Notes,
    Clips,
    Quiet,
    Awake,
    Profiles,
    /// Everything but the window in front gets darker.
    Dim,
    Film,
    /// Copy what is written in a picture.
    Words,
    Colour,
    Timer,
    Shelf,
    Mirror,
    Files,
    Activity,
    /// The keys rest while the keyboard is cleaned.
    Clean,
    Emoji,
    Search,
    Settings,
    Lock,
}
impl Tool {
    pub const ALL: [Tool; 22] = [
        Tool::Shot,
        Tool::Draw,
        Tool::Notes,
        Tool::Board,
        Tool::Clips,
        Tool::Quiet,
        Tool::Awake,
        Tool::Profiles,
        Tool::Dim,
        Tool::Film,
        Tool::Words,
        Tool::Colour,
        Tool::Timer,
        Tool::Shelf,
        Tool::Mirror,
        Tool::Files,
        Tool::Activity,
        Tool::Clean,
        Tool::Emoji,
        Tool::Search,
        Tool::Settings,
        Tool::Lock,
    ];
}

/// So many fit around the pointer and can still be hit without looking.
pub const MOST: usize = 8;

/// Those of the first ring, and those behind *More*. The last place is for that, if it is needed.
pub fn split<T: Clone>(all: &[T]) -> (Vec<T>, Vec<T>) {
    let n = if all.len() <= MOST { all.len() } else { MOST - 1 };
    (all[..n].to_vec(), all[n..].to_vec())
}

/// Which way the middle of a slice lies, clockwise from the top.
pub fn angle(i: usize, n: usize) -> f32 {
    TAU * i as f32 / n.max(1) as f32
}
/// Where the middle of a slice is, seen from the middle of the ring.
pub fn place(i: usize, n: usize, r: f32) -> (f32, f32) {
    let a = angle(i, n);
    (r * a.sin(), -r * a.cos())
}
/// Which slice a point belongs to, however far out it is. Within `hole` it is none.
pub fn slice(dx: f32, dy: f32, n: usize, hole: f32) -> Option<usize> {
    if n == 0 || dx.hypot(dy) < hole {
        return None;
    }
    let a = dx.atan2(-dy).rem_euclid(TAU);
    Some((a / TAU * n as f32).round() as usize % n)
}
/// An arrow key takes one step towards its side; the first one goes there at once.
pub fn step(now: Option<usize>, (dx, dy): (f32, f32), n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let to = dx.atan2(-dy).rem_euclid(TAU);
    let off = |i: usize| {
        let d = (angle(i, n) - to).rem_euclid(TAU);
        d.min(TAU - d)
    };
    let nearest = || (0..n).min_by(|a, b| off(*a).total_cmp(&off(*b)));
    let Some(i) = now else { return nearest() };
    let (a, b) = ((i + 1) % n, (i + n - 1) % n);
    let to = if off(a) <= off(b) { a } else { b };
    // Right across it does not matter which way round.
    Some(if off(to) < off(i) - 1e-3 { to } else { i })
}
/// Is this far enough to mean the outer ring?
pub fn outer(dx: f32, dy: f32, from: f32) -> bool {
    dx.hypot(dy) >= from
}

/// One letter for each: the first of its name that is still free.
pub fn letters(names: &[&str]) -> Vec<char> {
    let mut used = vec![];
    names
        .iter()
        .map(|n| {
            let words = n.split_whitespace().filter_map(|w| w.chars().next());
            let all = n.chars();
            let free = words.chain(all).flat_map(char::to_uppercase).find(|c| c.is_ascii_alphanumeric() && !used.contains(c));
            let c = free.or_else(|| ('1'..='9').find(|c| !used.contains(c))).unwrap_or('0');
            used.push(c);
            c
        })
        .collect()
}

/// What it does with the window under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Put {
    Max,
    TopRight,
    Right,
    BottomRight,
    Down,
    BottomLeft,
    Left,
    TopLeft,
    // Further out.
    NextScreen,
    Float,
    RightThird,
    Close,
    NextDesk,
    Middle,
    LeftThird,
    PrevDesk,
}
pub const NEAR: [Put; 8] = [Put::Max, Put::TopRight, Put::Right, Put::BottomRight, Put::Down, Put::BottomLeft, Put::Left, Put::TopLeft];
pub const FAR: [Put; 8] = [Put::NextScreen, Put::Float, Put::RightThird, Put::Close, Put::NextDesk, Put::Middle, Put::LeftThird, Put::PrevDesk];

/// What a flick means: a short one or a long one, one of eight ways.
pub fn put(dx: f32, dy: f32, hole: f32, far: f32) -> Option<Put> {
    let i = slice(dx, dy, 8, hole)?;
    Some(if outer(dx, dy, far) { FAR[i] } else { NEAR[i] })
}

/// A ring has to be on its screen as a whole: its middle, if somebody asks for it at `at`.
pub fn middle(at: (f32, f32), screen: crate::Rect, r: f32) -> (f32, f32) {
    let fit = |v: f32, a: f32, b: f32| if b - a < 2.0 * r { (a + b) / 2.0 } else { v.clamp(a + r, b - r) };
    (fit(at.0, screen.x, screen.right()), fit(at.1, screen.y, screen.bottom()))
}

/// How far a slice has to be turned to be at its place, in degrees.
pub fn degrees(i: usize, n: usize) -> f32 {
    angle(i, n) * 180.0 / PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn every_direction_has_its_slice() {
        for n in 2..=MOST {
            for i in 0..n {
                let (x, y) = place(i, n, 100.0);
                assert_eq!(slice(x, y, n, 20.0), Some(i), "{i} of {n}");
                // However far the hand went.
                assert_eq!(slice(x * 9.0, y * 9.0, n, 20.0), Some(i));
            }
        }
        assert_eq!(slice(3.0, 4.0, 8, 20.0), None);
        assert_eq!(slice(30.0, 40.0, 0, 20.0), None);
    }
    #[test]
    fn the_first_is_at_the_top() {
        let (x, y) = place(0, 8, 100.0);
        assert!(x.abs() < 0.01 && (y + 100.0).abs() < 0.01);
        assert_eq!([(0.0, -50.0), (50.0, 0.0), (0.0, 50.0), (-50.0, 0.0)].map(|(x, y)| slice(x, y, 8, 20.0).unwrap()), [0, 2, 4, 6]);
    }
    #[test]
    fn arrows_go_round() {
        let (up, right, down, left) = ((0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0));
        assert_eq!(step(None, right, 8), Some(2));
        assert_eq!(step(Some(2), down, 8), Some(3));
        assert_eq!(step(Some(3), down, 8), Some(4));
        assert_eq!(step(Some(4), down, 8), Some(4));
        assert_eq!(step(Some(0), left, 8), Some(7));
        assert_eq!(step(Some(6), up, 8), Some(7));
        // Every slice can be reached, however many there are.
        for n in 2..=MOST {
            let mut seen = std::collections::HashSet::from([step(None, up, n).unwrap()]);
            for _ in 0..n {
                let now: Vec<usize> = seen.iter().copied().collect();
                seen.extend(now.iter().flat_map(|i| [up, right, down, left].map(|d| step(Some(*i), d, n).unwrap())));
            }
            assert_eq!(seen.len(), n, "{n}");
        }
    }
    #[test]
    fn more_only_when_it_is_needed() {
        let all: Vec<usize> = (0..12).collect();
        assert_eq!(split(&all[..8]), (all[..8].to_vec(), vec![]));
        let (a, b) = split(&all);
        assert_eq!((a.len(), b.len()), (7, 5));
    }
    #[test]
    fn letters_differ() {
        let v = letters(&["Screenshot", "Shelf", "Stay awake", "Search", "S", "Ściemnij"]);
        assert_eq!(&v[..4], &['S', 'H', 'A', 'E']);
        assert_eq!(v.iter().collect::<std::collections::HashSet<_>>().len(), v.len());
        assert_eq!(v[5], 'C', "one that is on every keyboard");
    }
    #[test]
    fn a_flick_for_a_window() {
        assert_eq!(put(-60.0, 2.0, 24.0, 130.0), Some(Put::Left));
        assert_eq!(put(-160.0, 2.0, 24.0, 130.0), Some(Put::LeftThird));
        assert_eq!(put(50.0, -50.0, 24.0, 130.0), Some(Put::TopRight));
        assert_eq!(put(5.0, 5.0, 24.0, 130.0), None);
    }
    #[test]
    fn it_stays_on_the_screen() {
        let s = rect(100.0, 0.0, 1000.0, 600.0);
        assert_eq!(middle((105.0, 595.0), s, 150.0), (250.0, 450.0));
        assert_eq!(middle((600.0, 300.0), s, 150.0), (600.0, 300.0));
        // A screen that is too small for it.
        assert_eq!(middle((0.0, 0.0), rect(0.0, 0.0, 200.0, 200.0), 150.0), (100.0, 100.0));
    }
}
