//! Puts a long picture together from what was seen of it while it scrolled past.

/// What each row looks like, in a few numbers. The strip at the right is left out: scroll bars move the other way.
const PARTS: usize = 32;
type Row = [u8; PARTS];
/// This much difference is still the same: letters are smoothed a little differently now and then.
const SAME: u32 = 3 * PARTS as u32;

fn rows(px: &[u8], w: usize) -> Vec<Row> {
    let wide = w - (w / 24).clamp(1, 28).min(w - 1);
    px.chunks_exact(w * 4)
        .map(|line| {
            std::array::from_fn(|p| {
                let (a, b) = (wide * p / PARTS, (wide * (p + 1) / PARTS).max(wide * p / PARTS + 1));
                let sum: u32 = line[a * 4..b.min(w) * 4].as_chunks::<4>().0.iter().map(|c| c[0] as u32 + 2 * c[1] as u32 + c[2] as u32).sum();
                (sum / (4 * (b.min(w) - a).max(1) as u32)) as u8
            })
        })
        .collect()
}
fn apart(a: &Row, b: &Row) -> u32 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u32).sum()
}
/// The same, only among some of the columns.
fn apart_in(a: &Row, b: &Row, live: &Row) -> u32 {
    a.iter().zip(b).zip(live).map(|((x, y), l)| (x.abs_diff(*y) & l) as u32).sum()
}

/// What came of one more look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// So many rows were new.
    More(usize),
    Still,
    /// Nothing fits: it went too fast, or it is something else by now.
    Lost,
}

pub struct Roll {
    pub w: usize,
    pub h: usize,
    /// Everything so far, without what stays at the bottom.
    px: Vec<u8>,
    last: Vec<Row>,
    /// What stays at the lower edge while the rest moves, as it was seen last.
    foot: Vec<u8>,
    /// How far it went the last time.
    pace: usize,
}
impl Roll {
    /// The first look: `w` × `h` pixels of four bytes.
    pub fn new(px: Vec<u8>, w: usize, h: usize) -> Roll {
        Roll { w, h, last: rows(&px, w), px, foot: vec![], pace: 0 }
    }
    pub fn height(&self) -> usize {
        (self.px.len() + self.foot.len()) / (self.w * 4)
    }
    pub fn add(&mut self, px: &[u8]) -> Step {
        let now = rows(px, self.w);
        let (h, old) = (self.h, &self.last);
        let still = |i: &usize| apart(&old[*i], &now[*i]) <= SAME;
        // Bars that stay where they are while the rest goes past.
        let head = (0..h).take_while(still).count();
        if head == h {
            return Step::Still;
        }
        let foot = (0..h).rev().take_while(still).count();
        let first = self.pace == 0;
        // Empty rows at the edges look as if they stayed. Rather look at too much than at too little.
        let (head, foot) = (head.min(h / 3), foot.min(h / 3));
        let mid = h - head - foot;
        if mid < 24 {
            return Step::Still;
        }
        // Columns that stay as they were do not belong to it: a list at the side, or what is behind a window.
        let stays = |p: usize| (head..h - foot).filter(|i| old[*i][p].abs_diff(now[*i][p]) > 2).count() * 50 < mid;
        let live: Row = std::array::from_fn(|p| if stays(p) { 0 } else { 0xff });
        let parts = live.iter().filter(|l| **l > 0).count();
        if parts == 0 {
            return Step::Still;
        }
        let differ = |off: usize| {
            let n = mid - off;
            let sum: u64 = (0..n).step_by(1 + n / 400).map(|i| apart_in(&old[head + off + i], &now[head + i], &live).min(40 * parts as u32) as u64).sum();
            sum as f32 / n.div_ceil(1 + n / 400) as f32 / parts as f32
        };
        // At least this much has to be seen twice.
        let most = mid - (mid / 7).max(16);
        let mut best = (f32::MAX, 0);
        for off in 1..=most {
            let mut d = differ(off);
            if !first {
                // Among empty rows everything fits; then it went on as before.
                d += (off.abs_diff(self.pace) as f32 / mid as f32) * 0.05;
            }
            if d < best.0 {
                best = (d, off);
            }
        }
        let (d, off) = best;
        if d > 2.2 {
            return Step::Lost;
        }
        // It moved only if that explains more than standing still does.
        if differ(0) <= d * 1.5 + 0.05 {
            self.last = now;
            return Step::Still;
        }
        let line = self.w * 4;
        if first {
            // What stays was taken for a part of it until now.
            self.px.truncate((h - foot) * line);
        }
        let kept = self.foot.len() / line;
        if !first && foot < kept {
            // It turned out not to stay: those rows belong here, as they were seen before.
            let rows = self.foot[..(kept - foot) * line].to_vec();
            self.px.extend(rows);
        } else if !first && foot > kept {
            let gone = ((foot - kept) * line).min(self.px.len());
            self.px.truncate(self.px.len() - gone);
        }
        self.px.extend_from_slice(&px[(h - foot - off) * line..(h - foot) * line]);
        self.foot = px[(h - foot) * line..].to_vec();
        (self.last, self.pace) = (now, off);
        Step::More(off)
    }
    /// The last rows of it, as many as there are up to `n`.
    pub fn end(&self, n: usize) -> (Vec<u8>, usize) {
        let line = self.w * 4;
        let n = n.min(self.height());
        let foot = &self.foot[self.foot.len() - self.foot.len().min(n * line)..];
        let rest = &self.px[self.px.len() - (n * line - foot.len()).min(self.px.len())..];
        ([rest, foot].concat(), n)
    }
    /// The whole picture, and how high it is.
    pub fn done(mut self) -> (Vec<u8>, usize) {
        let foot = std::mem::take(&mut self.foot);
        self.px.extend(foot);
        let h = self.px.len() / (self.w * 4);
        (self.px, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 200;
    /// Something like a page of text: lines of letters with room between them.
    fn page(h: usize) -> Vec<u8> {
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 24
        };
        let mut px = vec![250u8; W * h * 4];
        for line in 0..h / 20 {
            if line % 9 == 8 {
                continue;
            }
            let long = 60 + rnd() as usize % 120;
            for y in 4..15 {
                for x in 8..long {
                    if rnd() > 120 {
                        let i = ((line * 20 + y) * W + x) * 4;
                        px[i..i + 3].fill(rnd() as u8 / 3);
                    }
                }
            }
        }
        px
    }
    fn seen(p: &[u8], at: usize, h: usize, head: usize, foot: usize) -> Vec<u8> {
        let mut v = p[at * W * 4..(at + h) * W * 4].to_vec();
        for y in 0..head {
            for x in 0..W {
                v[(y * W + x) * 4..(y * W + x) * 4 + 3].fill(if (x / 7 + y / 5) % 2 == 0 { 40 } else { 90 });
            }
        }
        for y in h - foot..h {
            for x in 0..W {
                v[(y * W + x) * 4..(y * W + x) * 4 + 3].fill(if (x / 9 + y / 4) % 2 == 0 { 20 } else { 200 });
            }
        }
        v
    }
    #[test]
    fn a_page_comes_out_whole() {
        let p = page(3000);
        let mut r = Roll::new(seen(&p, 0, 400, 0, 0), W, 400);
        let mut at = 0;
        for by in [120, 120, 0, 97, 240, 120, 13, 120] {
            at += by;
            assert_eq!(r.add(&seen(&p, at, 400, 0, 0)), if by == 0 { Step::Still } else { Step::More(by) });
        }
        let (px, h) = r.done();
        assert_eq!(h, 400 + at);
        assert!(px == p[..h * W * 4]);
    }
    #[test]
    fn bars_that_stay_are_there_once() {
        let p = page(2000);
        let mut r = Roll::new(seen(&p, 0, 400, 50, 30), W, 400);
        for n in 1..=5 {
            assert_eq!(r.add(&seen(&p, n * 110, 400, 50, 30)), Step::More(110));
        }
        let (px, h) = r.done();
        assert_eq!(h, 950);
        let whole = seen(&p, 0, 950, 50, 30);
        let wrong = px.chunks(W * 4).zip(whole.chunks(W * 4)).filter(|(a, b)| a != b).count();
        assert!(wrong <= 24, "{wrong}");
    }
    #[test]
    fn what_stays_at_the_side_does_not_confuse_it() {
        let p = page(3000);
        // A third of it is a picture that does not move.
        let look = |at: usize| {
            let mut s = seen(&p, at, 400, 0, 0);
            for (i, px) in s.chunks_mut(4).enumerate().filter(|(i, _)| i % W < W / 3) {
                px[..3].fill((i / W * 5 % 251) as u8);
            }
            s
        };
        let mut r = Roll::new(look(0), W, 400);
        for n in 1..=6 {
            assert_eq!(r.add(&look(n * 210)), Step::More(210));
        }
    }
    #[test]
    fn something_else_is_noticed() {
        let p = page(3000);
        let mut r = Roll::new(seen(&p, 0, 400, 0, 0), W, 400);
        let other: Vec<u8> = seen(&p, 1500, 400, 0, 0).iter().map(|b| 255 - b).collect();
        assert_eq!(r.add(&other), Step::Lost);
        assert_eq!(r.add(&seen(&p, 0, 400, 0, 0)), Step::Still);
        assert_eq!(r.height(), 400);
    }
}
