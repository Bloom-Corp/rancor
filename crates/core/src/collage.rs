//! Pictures side by side on one sheet, none of them cut: rows that are equally wide, each as high as its pictures make it.
use crate::{rect, Rect};

/// Where every picture goes on a sheet as wide as `w`, and how high the sheet is. `gap` is between them and around them.
pub fn rows(sizes: &[(f32, f32)], w: f32, gap: f32) -> (Vec<Rect>, f32) {
    let shape: Vec<f32> = sizes.iter().map(|(w, h)| (w / h.max(1.0)).clamp(0.1, 10.0)).collect();
    let n = shape.len();
    let high = |a: usize, b: usize| (w - gap * (b - a + 1) as f32) / shape[a..b].iter().sum::<f32>();
    // A sheet that is a little wider than it is high is nice to look at. What rows come nearest to that?
    let mut best: Option<(f32, Vec<usize>)> = None;
    for want in 1..=n {
        let aim = (w * 0.8 - gap) / want as f32 - gap;
        // The cheapest way to break them into rows of about that height.
        let mut cost = vec![(0f32, 0usize); n + 1];
        for b in 1..=n {
            cost[b] = (0..b)
                .map(|a| {
                    let h = high(a, b);
                    let off = if h <= 0.0 { 1e6 } else { (h / aim).ln().powi(2) };
                    (cost[a].0 + off, a)
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .unwrap_or_default();
        }
        let (mut cuts, mut b) = (vec![n], n);
        while b > 0 {
            b = cost[b].1;
            cuts.push(b);
        }
        cuts.reverse();
        let all: f32 = cuts.windows(2).map(|c| high(c[0], c[1]) + gap).sum::<f32>() + gap;
        let off = cost[n].0 / n as f32 + (all / (w * 0.8)).ln().powi(2) * 2.0;
        if best.as_ref().is_none_or(|b| off < b.0) {
            best = Some((off, cuts));
        }
    }
    let Some((_, cuts)) = best else { return (vec![], 0.0) };
    let (mut out, mut y) = (vec![], gap);
    for c in cuts.windows(2) {
        let (h, mut x) = (high(c[0], c[1]), gap);
        for s in &shape[c[0]..c[1]] {
            out.push(rect(x, y, s * h, h));
            x += s * h + gap;
        }
        y += h + gap;
    }
    (out, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_picture_has_its_place() {
        for n in 1..=24usize {
            let sizes: Vec<(f32, f32)> = (0..n).map(|i| [(4000.0, 3000.0), (3000.0, 4000.0), (1920.0, 1080.0), (1000.0, 1000.0)][i * 7 % 4]).collect();
            let (v, h) = rows(&sizes, 2000.0, 20.0);
            assert_eq!(v.len(), n);
            for (r, s) in v.iter().zip(&sizes) {
                assert!((r.w / r.h - s.0 / s.1).abs() < 0.01, "not cut");
                assert!(r.x >= 19.9 && r.right() <= 1980.1 && r.y >= 19.9 && r.bottom() <= h - 19.9);
            }
            for (i, a) in v.iter().enumerate() {
                assert!(v[i + 1..].iter().all(|b| a.right() <= b.x + 0.1 || b.right() <= a.x + 0.1 || a.bottom() <= b.y + 0.1 || b.bottom() <= a.y + 0.1));
            }
            assert!(n < 3 || (0.35..=2.0).contains(&(h / 2000.0)), "{n}: {h}");
        }
        assert_eq!(rows(&[], 100.0, 5.0), (vec![], 0.0));
    }
}
