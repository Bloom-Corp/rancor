//! Making a film of the screen: how large and how good it is, and where the pieces of sound belong.
use crate::{rect, Rect};

/// Samples in a second, of each of the two channels.
pub const RATE: i64 = 48_000;
/// Pictures in a second, at most.
pub const PICTURES: u32 = 60;

/// A part of the screen that can be made into a film: its sides are even, and not longer than what the encoder takes.
pub fn even(r: Rect, screen: (f32, f32)) -> Rect {
    let r = crate::snap::whole(r, screen);
    let side = |v: f32| ((v as u32 / 2 * 2).max(16)) as f32;
    let (w, h) = (side(r.w), side(r.h));
    rect(r.x.min((screen.0 - w).max(0.0)), r.y.min((screen.1 - h).max(0.0)), w, h)
}
/// How large the film of it is. Some encoders fall over when there is too little to encode, so something small gets a border.
pub fn frame(w: u32, h: u32) -> (u32, u32) {
    (w.max(256), h.max(192))
}
/// Bits in a second that such a film needs, so that letters stay sharp.
pub fn bits(w: u32, h: u32) -> u32 {
    let n = w as u64 * h as u64 * PICTURES as u64 * 9 / 100;
    n.clamp(3_000_000, 45_000_000) as u32
}

/// Sound comes in pieces from several places, each with the time it was heard; it leaves as one row without gaps.
#[derive(Default)]
pub struct Row {
    /// The first sample that has not left yet.
    from: i64,
    all: std::collections::VecDeque<[f32; 2]>,
    /// Where the next piece of each place goes on.
    next: Vec<i64>,
}
impl Row {
    pub fn new(places: usize) -> Row {
        Row { next: vec![0; places], ..Default::default() }
    }
    /// A piece from one place, heard `at` samples after the beginning.
    pub fn add(&mut self, place: usize, at: i64, piece: &[[f32; 2]]) {
        // The clock and the sound card never quite agree. A small difference is not a gap.
        let at = if (at - self.next[place]).abs() < RATE / 25 { self.next[place] } else { at };
        self.next[place] = at + piece.len() as i64;
        for (i, p) in piece.iter().enumerate() {
            let i = at + i as i64 - self.from;
            if i < 0 {
                continue;
            }
            let i = i as usize;
            if i >= self.all.len() {
                // Something may be wrong with the time; do not fill the memory with it.
                if i > 30 * RATE as usize {
                    return;
                }
                self.all.resize(i + 1, [0.0; 2]);
            }
            self.all[i][0] += p[0];
            self.all[i][1] += p[1];
        }
    }
    /// Everything up to there, with silence where nothing was heard. And where it begins.
    pub fn take(&mut self, to: i64) -> (i64, Vec<i16>) {
        let (from, n) = (self.from, (to - self.from).max(0) as usize);
        let mut out = Vec::with_capacity(n * 2);
        for _ in 0..n {
            let s = self.all.pop_front().unwrap_or_default();
            out.extend(s.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16));
        }
        self.from += n as i64;
        (from, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn even_and_on_the_screen() {
        let s = (1921.0, 1080.0);
        assert_eq!(even(rect(10.0, 10.0, 301.0, 201.0), s), rect(10.0, 10.0, 300.0, 200.0));
        assert_eq!(even(rect(1900.0, 1070.0, 9.0, 9.0), s), rect(1900.0, 1064.0, 16.0, 16.0));
        assert_eq!((frame(640, 120), frame(16, 16), frame(1920, 1080)), ((640, 192), (256, 192), (1920, 1080)));
        assert_eq!(even(rect(0.0, 0.0, 1921.0, 1080.0), s), rect(0.0, 0.0, 1920.0, 1080.0));
        assert!(bits(1920, 1080) > 10_000_000 && bits(64, 64) == 3_000_000 && bits(7680, 4320) == 45_000_000);
    }
    #[test]
    fn sound_lies_where_it_was_heard() {
        let mut r = Row::new(2);
        r.add(0, 3, &[[0.5, 0.5]; 2]);
        // A little off the clock: it goes on where the last piece ended.
        r.add(0, 9, &[[0.25, 0.0]; 2]);
        r.add(1, 0, &[[0.75, 0.0]; 4]);
        // The first piece was near the beginning, so it is at the beginning.
        let (at, v) = r.take(6);
        let left: Vec<i16> = v.iter().step_by(2).copied().collect();
        assert_eq!((at, left), (0, vec![32767, 32767, 32767, 32767, 0, 0]));
        // After a silence the time counts.
        r.add(0, 10_000, &[[0.5, 0.5]]);
        let (at, v) = r.take(10_002);
        assert_eq!((at, v.len()), (6, 9996 * 2));
        assert_eq!((v[v.len() - 6], v[v.len() - 4], v[v.len() - 2]), (0, 16383, 0));
        // What comes too late is not heard any more.
        r.add(1, 5000, &[[1.0, 1.0]; 10]);
        assert!(r.take(10_100).1.iter().all(|v| *v == 0));
    }
}
