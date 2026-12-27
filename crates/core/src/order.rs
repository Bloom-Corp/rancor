//! Putting lists in order. It does the same as `sort` and its family, and things that are equal stay as they were; but the part
//! that is long is in the program once, and not once for every kind of list.
use std::cmp::Ordering;

pub trait Order<T> {
    fn order(&mut self)
    where
        T: Ord;
    fn order_by(&mut self, f: impl FnMut(&T, &T) -> Ordering);
    /// The key of each thing is asked for once.
    fn order_key<K: Ord>(&mut self, f: impl FnMut(&T) -> K);
}
impl<T> Order<T> for [T] {
    fn order(&mut self)
    where
        T: Ord,
    {
        self.order_by(T::cmp);
    }
    fn order_by(&mut self, mut f: impl FnMut(&T, &T) -> Ordering) {
        let at = places(self.len(), &mut |a, b| f(&self[a as usize], &self[b as usize]));
        put(self, at);
    }
    fn order_key<K: Ord>(&mut self, f: impl FnMut(&T) -> K) {
        let keys: Vec<K> = self.iter().map(f).collect();
        put(self, places(keys.len(), &mut |a, b| keys[a as usize].cmp(&keys[b as usize])));
    }
}
/// Which one goes to each place.
#[inline(never)]
fn places(n: usize, f: &mut dyn FnMut(u32, u32) -> Ordering) -> Vec<u32> {
    let mut v: Vec<u32> = (0..n as u32).collect();
    v.sort_by(|a, b| f(*a, *b));
    v
}
/// Each move is made once: from the first one that is wrong to the one it comes from, and so on, until it is round.
fn put<T>(v: &mut [T], mut at: Vec<u32>) {
    for i in 0..v.len() {
        let mut to = i;
        loop {
            let from = std::mem::replace(&mut at[to], to as u32) as usize;
            if from == i || from == to {
                break;
            }
            v.swap(to, from);
            to = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_same_as_sort() {
        let mut x = 7u32;
        for n in [0usize, 1, 2, 3, 10, 100, 5000] {
            let mut next = || {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                x >> 16
            };
            // Few different keys, so that many are equal.
            let v: Vec<(u32, String)> = (0..n).map(|i| (next() % 50, i.to_string())).collect();
            let (mut a, mut b, mut c) = (v.clone(), v.clone(), v.clone());
            a.sort_by_key(|p| p.0);
            b.order_key(|p| p.0);
            c.order_by(|p, q| p.0.cmp(&q.0));
            assert!(a == b && a == c);
            let (mut a, mut b) = (v.clone(), v);
            a.sort();
            b.order();
            assert_eq!(a, b);
        }
        let mut turned: Vec<u32> = (1..2000).chain([0]).collect();
        turned.order();
        assert!(turned.windows(2).all(|w| w[0] < w[1]));
    }
}
