//! Somebody who shakes the mouse is looking for the pointer.
use std::collections::VecDeque;

/// Only what happened lately counts, in milliseconds.
const LATELY: u64 = 620;
/// How often it has to turn round, and how far each way.
const TURNS: usize = 4;
const LEAST: f32 = 60.0;

#[derive(Default)]
pub struct Shake {
    at: Option<(f32, f32)>,
    /// Where it is going now, sideways and up or down: since where, and which way.
    ways: [(f32, f32); 2],
    /// When it turned round, for both.
    turns: [VecDeque<u64>; 2],
}

impl Shake {
    /// The pointer is here now, in pixels; `true` while it is being shaken.
    pub fn at(&mut self, now: u64, x: f32, y: f32) -> bool {
        let Some(old) = self.at.replace((x, y)) else {
            self.ways = [(x, 0.0), (y, 0.0)];
            return false;
        };
        let mut shaken = false;
        for (n, (a, b)) in [(old.0, x), (old.1, y)].into_iter().enumerate() {
            let (from, way) = &mut self.ways[n];
            let d = b - a;
            if d != 0.0 && d.signum() != *way {
                // It counts only if it went some way before.
                if (a - *from).abs() >= LEAST && *way != 0.0 {
                    self.turns[n].push_back(now);
                } else if (a - *from).abs() > 6.0 {
                    self.turns[n].clear();
                }
                (*from, *way) = (a, d.signum());
            }
            while self.turns[n].front().is_some_and(|t| now.saturating_sub(*t) > LATELY) {
                self.turns[n].pop_front();
            }
            shaken |= self.turns[n].len() >= TURNS;
        }
        shaken
    }
    pub fn forget(&mut self) {
        *self = Shake::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Go through these places, some milliseconds apart.
    fn go(all: impl Iterator<Item = (f32, f32)>, every: u64) -> bool {
        let mut s = Shake::default();
        all.enumerate().any(|(i, (x, y))| s.at(i as u64 * every, x, y))
    }
    #[test]
    fn shaking_is_seen() {
        let wave = |i: i32| (900.0 + 180.0 * (i as f32 * 0.6).sin(), 500.0 + 9.0 * (i as f32 * 0.3).cos());
        assert!(go((0..60).map(wave), 10));
        assert!(go((0..60).map(wave).map(|(x, y)| (y, x)), 10));
    }
    #[test]
    fn using_the_mouse_is_not() {
        // Straight across, slowly to and fro, around in a circle, a hand that trembles.
        assert!(!go((0..200).map(|i| (i as f32 * 10.0, 300.0)), 8));
        assert!(!go((0..400).map(|i| (900.0 + 200.0 * (i as f32 * 0.04).sin(), 0.0)), 10));
        assert!(!go((0..400).map(|i| (900.0 + 200.0 * (i as f32 * 0.1).cos(), 500.0 + 200.0 * (i as f32 * 0.1).sin())), 10));
        assert!(!go((0..400).map(|i| (900.0 + 15.0 * (i as f32 * 0.9).sin(), 0.0)), 10));
    }
    #[test]
    fn it_is_over_when_it_is() {
        let mut s = Shake::default();
        let all: Vec<bool> = (0..60).map(|i| s.at(i * 10, 900.0 + 180.0 * (i as f32 * 0.6).sin(), 0.0)).collect();
        assert_eq!(all.last(), Some(&true));
        assert!(!s.at(1400, 905.0, 0.0));
    }
}
