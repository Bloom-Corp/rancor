//! Where the screens stand next to each other.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    Left,
    Right,
    Above,
    Below,
}
/// Its name, its corner and its size, in pixels. The main one has its corner at the start.
pub type Spot = (String, (i32, i32), (u32, u32));

/// On which side of the main one it stands.
pub fn beside(main: &Spot, s: &Spot) -> Beside {
    let mid = |s: &Spot| (s.1 .0 as f32 + s.2 .0 as f32 / 2.0, s.1 .1 as f32 + s.2 .1 as f32 / 2.0);
    let (a, b) = (mid(main), mid(s));
    // Wide screens next to each other are further apart than those above each other.
    let x = (b.0 - a.0) / (main.2 .0 + s.2 .0).max(1) as f32;
    let y = (b.1 - a.1) / (main.2 .1 + s.2 .1).max(1) as f32;
    match (x.abs() >= y.abs(), x < 0.0, y < 0.0) {
        (true, true, _) => Beside::Left,
        (true, ..) => Beside::Right,
        (_, _, true) => Beside::Above,
        _ => Beside::Below,
    }
}
/// Put one of them on another side of the main one, in the middle of that side. The rest moves only as far as it has to.
pub fn put(all: &[Spot], id: &str, to: Beside) -> Vec<(String, i32, i32)> {
    let mut v = all.to_vec();
    let Some(main) = v.iter().find(|s| s.1 == (0, 0)).cloned() else { return vec![] };
    let Some(i) = v.iter().position(|s| s.0 == id && s.0 != main.0) else { return vec![] };
    let (w, h) = (v[i].2 .0 as i32, v[i].2 .1 as i32);
    let (mw, mh) = (main.2 .0 as i32, main.2 .1 as i32);
    let at = match to {
        Beside::Left => (-w, (mh - h) / 2),
        Beside::Right => (mw, (mh - h) / 2),
        Beside::Above => ((mw - w) / 2, -h),
        Beside::Below => ((mw - w) / 2, mh),
    };
    let was = v[i].1;
    v[i].1 = at;
    // Another one stood there: they change places.
    let over = |a: &Spot, b: &Spot| a.1 .0 < b.1 .0 + b.2 .0 as i32 && b.1 .0 < a.1 .0 + a.2 .0 as i32 && a.1 .1 < b.1 .1 + b.2 .1 as i32 && b.1 .1 < a.1 .1 + a.2 .1 as i32;
    let me = v[i].clone();
    if let Some(j) = (0..v.len()).find(|j| *j != i && v[*j].0 != main.0 && over(&v[*j], &me)) {
        v[j].1 = was;
    }
    v.into_iter().map(|s| (s.0, s.1 .0, s.1 .1)).collect()
}
/// Make another one the main one: its corner is the start then.
pub fn lead(all: &[Spot], id: &str) -> Vec<(String, i32, i32)> {
    let Some(o) = all.iter().find(|s| s.0 == id).map(|s| s.1) else { return vec![] };
    all.iter().map(|s| (s.0.clone(), s.1 .0 - o.0, s.1 .1 - o.1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(id: &str, x: i32, y: i32, w: u32, h: u32) -> Spot {
        (id.into(), (x, y), (w, h))
    }
    #[test]
    fn sides() {
        let v = [s("a", 0, 0, 1920, 1080), s("b", 1920, 0, 2560, 1440)];
        assert_eq!(beside(&v[0], &v[1]), Beside::Right);
        for (to, at) in [(Beside::Left, (-2560, -180)), (Beside::Right, (1920, -180)), (Beside::Above, (-320, -1440)), (Beside::Below, (-320, 1080))] {
            let n = put(&v, "b", to);
            assert_eq!(n, [("a".into(), 0, 0), ("b".into(), at.0, at.1)]);
            assert_eq!(beside(&v[0], &s("b", at.0, at.1, 2560, 1440)), to);
        }
        assert!(put(&v, "a", Beside::Left).is_empty() && put(&v, "x", Beside::Left).is_empty());
    }
    #[test]
    fn three_change_places() {
        let v = [s("a", 0, 0, 1920, 1080), s("l", -1920, 0, 1920, 1080), s("r", 1920, 0, 1920, 1080)];
        assert_eq!(put(&v, "l", Beside::Right), [("a".into(), 0, 0), ("l".into(), 1920, 0), ("r".into(), -1920, 0)]);
    }
    #[test]
    fn another_leads() {
        let v = [s("a", 0, 0, 1920, 1080), s("b", 1920, 100, 1280, 720)];
        assert_eq!(lead(&v, "b"), [("a".into(), -1920, -100), ("b".into(), 0, 0)]);
    }
}
