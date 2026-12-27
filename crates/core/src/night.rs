//! The night light of Windows: how it is written down. Windows has no way in for programs, only these two small
//! records its own settings write. Whatever does not look like them exactly is left alone.
//!
//! A record is a head, the time it was written, how long the rest is, and the rest, which begins like the head.

const HEAD: [u8; 10] = [0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6];
const MID: [u8; 3] = [0x2a, 0x2b, 0x0e];
const REST: [u8; 4] = [0x43, 0x42, 1, 0];
/// The coldest and the warmest it can be, in kelvin.
pub const WARM: (u32, u32) = (6500, 1200);

fn long(mut v: u64) -> Vec<u8> {
    let mut out = vec![];
    while v > 127 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
    out
}
/// A number and how many bytes it takes.
fn number(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, x) in b.iter().take(9).enumerate() {
        v |= ((x & 127) as u64) << (7 * i);
        if x & 128 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}
/// What is in it, after the second head.
fn inside(b: &[u8]) -> Option<(u64, &[u8], &[u8])> {
    let b = b.strip_prefix(&HEAD)?;
    let (when, n) = number(b)?;
    let b = b[n..].strip_prefix(&MID)?;
    let (len, n) = number(b)?;
    let (all, end) = b[n..].split_at_checked(len as usize)?;
    Some((when, all.strip_prefix(&REST)?, end))
}
fn put(when: u64, all: &[u8], end: &[u8]) -> Vec<u8> {
    [&HEAD[..], &long(when), &MID, &long(all.len() as u64 + 4), &REST, all, end].concat()
}
/// Whether it is on now, from the record of its state.
pub fn on(b: &[u8]) -> Option<bool> {
    inside(b).map(|x| x.1.starts_with(&[0x10, 0]))
}
/// The same record with it on or off. `now`: seconds since 1970; an older record is not looked at.
pub fn set(b: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let (when, all, end) = inside(b)?;
    let bare = all.strip_prefix(&[0x10, 0]).unwrap_or(all);
    let all = if on { [&[0x10, 0], bare].concat() } else { bare.to_vec() };
    Some(put(now.max(when + 1), &all, end))
}
/// Where the warmth stands, and where it would, for which its neighbours have to be known.
fn warmth_at(all: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i < all.len() {
        match all[i..] {
            // It is on by the clock.
            [2, 1, ..] => i += 2,
            // With the sun, not at set times.
            [0xc2, 0x0a, _, ..] => i += 3,
            // A time of the day: hours and minutes, each only when it is not zero.
            [0xca, 0x14 | 0x1e | 0x32 | 0x3c, ..] if all[i + 1] < 0x28 => {
                i += 2;
                while *all.get(i)? != 0 {
                    i += 2;
                }
                i += 1;
            }
            [0xcf, 0x28, ..] => return number(&all[i + 2..]).map(|n| (i, i + 2 + n.1)),
            _ => return Some((i, i)),
        }
    }
    None
}
/// How warm it is, in kelvin, from the record of its settings.
pub fn warmth(b: &[u8]) -> Option<u32> {
    let all = inside(b)?.1;
    let (a, z) = warmth_at(all)?;
    if a == z {
        // As it comes.
        return Some(4832);
    }
    let v = number(&all[a + 2..])?.0;
    Some((v / 2) as u32)
}
pub fn set_warmth(b: &[u8], kelvin: u32, now: u64) -> Option<Vec<u8>> {
    let (when, all, end) = inside(b)?;
    let (a, z) = warmth_at(all)?;
    let k = kelvin.clamp(WARM.1, WARM.0) as u64 * 2;
    let all = [&all[..a], &[0xcf, 0x28], &long(k), &all[z..]].concat();
    Some(put(now.max(when + 1), &all, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    const OFF: [u8; 24] = [67, 66, 1, 0, 10, 2, 1, 0, 42, 6, 228, 246, 209, 205, 6, 42, 43, 14, 5, 67, 66, 1, 0, 0];
    const HOW: [u8; 40] = [67, 66, 1, 0, 10, 2, 1, 0, 42, 6, 159, 143, 132, 200, 6, 42, 43, 14, 21, 67, 66, 1, 0, 202, 20, 14, 21, 0, 202, 30, 14, 7, 0, 202, 50, 0, 202, 60, 0, 0];
    #[test]
    fn on_and_off() {
        let with_end = [&OFF[..], &[0, 0, 0, 0]].concat();
        assert_eq!(on(&with_end), Some(false));
        let b = set(&with_end, true, 1_773_500_000).unwrap();
        assert_eq!(on(&b), Some(true));
        assert_eq!(b[18], 7);
        assert_eq!(&b[b.len() - 4..], &[0; 4]);
        let c = set(&b, false, 0).unwrap();
        assert_eq!(on(&c), Some(false));
        assert_eq!(c.len(), with_end.len());
        // Each one is newer than the one before.
        assert!(inside(&c).unwrap().0 > inside(&b).unwrap().0);
    }
    #[test]
    fn how_warm() {
        assert_eq!(warmth(&HOW), Some(4832));
        let b = set_warmth(&HOW, 3400, 1_773_500_000).unwrap();
        assert_eq!(warmth(&b), Some(3400));
        let c = set_warmth(&b, 9000, 1_773_500_001).unwrap();
        assert_eq!(warmth(&c), Some(6500));
        assert!(c.windows(2).any(|w| w == [202, 60]));
        assert_eq!(c.len(), HOW.len() + 4);
    }
    #[test]
    fn anything_else_is_left_alone() {
        for b in [&[][..], &[0; 40], &OFF[..20], &HOW[..30]] {
            assert_eq!(on(b), None);
            assert_eq!(set(b, true, 1), None);
            assert_eq!(set_warmth(b, 3000, 1), None);
        }
    }
}
