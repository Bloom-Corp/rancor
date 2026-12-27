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

/// Ctrl, Alt, Shift and the Windows key, as bits.
pub const WITH: [&str; 4] = ["Ctrl", "Alt", "Shift", "Win"];
/// What to show of a key that was pressed while the screen is filmed: shortcuts, and keys that do something. What is
/// typed is never shown, as it might be a password. `letter`: what is printed on the key.
pub fn caps(vk: u16, with: u8, letter: Option<char>) -> Option<Vec<String>> {
    let name = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0x1b => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "←",
        0x26 => "↑",
        0x27 => "→",
        0x28 => "↓",
        0x2c => "Print",
        0x2d => "Insert",
        0x2e => "Delete",
        _ => "",
    };
    // Shift alone only makes letters large.
    let short = with & 0b1011 != 0;
    let last = match vk {
        0x70..=0x87 => format!("F{}", vk - 0x6f),
        0x20 if !short => return None,
        _ if !name.is_empty() => name.to_string(),
        _ if !short => return None,
        _ => letter.filter(|c| !c.is_control() && !c.is_whitespace())?.to_uppercase().collect(),
    };
    let mut v: Vec<String> = WITH.iter().enumerate().filter(|(i, _)| with & 1 << i != 0).map(|w| w.1.to_string()).collect();
    v.push(last);
    Some(v)
}
/// Where the camera is at first: the lower right corner of what is filmed, `side` large.
pub fn dock(area: Rect, side: f32, gap: f32) -> (f32, f32) {
    let at = |from: f32, to: f32| (to - side - gap).max(from);
    (at(area.x, area.right()).round(), at(area.y, area.bottom()).round())
}

/// So many seconds are kept in memory for whoever wants them afterwards.
pub const KEPT: i64 = 30;
/// A picture of a film as the encoder made it.
#[derive(Clone)]
pub struct Picture {
    /// In ten millionths of a second.
    pub at: i64,
    /// It needs none of those before it.
    pub whole: bool,
    pub bytes: std::sync::Arc<[u8]>,
}
/// The last moments of a film, in memory.
#[derive(Clone, Default)]
pub struct Tape {
    pub size: (u32, u32),
    /// The first one is a whole one.
    pub pictures: std::collections::VecDeque<Picture>,
    /// When, in samples, and what was heard, for both ears in turn.
    pub sounds: std::collections::VecDeque<(i64, std::sync::Arc<[i16]>)>,
    head: Vec<u8>,
}
/// The parts of an encoded picture: what each is, and where it lies with the mark before it.
fn parts(v: &[u8]) -> Vec<(u8, std::ops::Range<usize>)> {
    let marks: Vec<usize> = v.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|m| m.0).collect();
    let start = |i: usize| if i > 0 && v[i - 1] == 0 { i - 1 } else { i };
    let end = |n: usize| marks.get(n + 1).map_or(v.len(), |i| start(*i));
    marks.iter().enumerate().filter_map(|(n, i)| Some((v.get(i + 3)? & 31, start(*i)..end(n)))).collect()
}
impl Tape {
    pub fn picture(&mut self, at: i64, v: &[u8]) {
        // Whole pictures are rare, and what they are is said at the beginning.
        let all = parts(&v[..v.len().min(400)]);
        let whole = all.iter().any(|p| p.0 == 5);
        if all.iter().any(|p| p.0 == 7) {
            self.head = all.iter().filter(|p| matches!(p.0, 7 | 8)).flat_map(|p| v[p.1.clone()].iter().copied()).collect();
        }
        if !whole && self.pictures.is_empty() {
            return;
        }
        self.pictures.push_back(Picture { at, whole, bytes: v.into() });
        // The oldest go, up to a whole one, as long as enough is left after it.
        if whole {
            let old = at - KEPT * 10_000_000;
            while let Some(next) = self.pictures.iter().enumerate().skip(1).find(|p| p.1.whole).filter(|p| p.1.at <= old).map(|p| p.0) {
                self.pictures.drain(..next);
            }
            let from = (self.pictures.front().map_or(0, |p| p.at) as i128 * RATE as i128 / 10_000_000) as i64;
            while self.sounds.front().is_some_and(|s| s.0 + s.1.len() as i64 / 2 <= from) {
                self.sounds.pop_front();
            }
        }
    }
    pub fn sound(&mut self, at: i64, v: &[i16]) {
        if !self.pictures.is_empty() {
            self.sounds.push_back((at, v.into()));
        }
    }
    /// What a player has to know before the first picture.
    pub fn head(&self) -> Option<Vec<u8>> {
        (!self.pictures.is_empty() && !self.head.is_empty()).then(|| self.head.clone())
    }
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
    fn keys_show_what_they_do_and_never_what_is_typed() {
        let v = |vk, with, c| caps(vk, with, c).map(|v| v.join("+"));
        assert_eq!(v(0x53, 1, Some('s')).as_deref(), Some("Ctrl+S"));
        assert_eq!(v(0x53, 0b1100, Some('s')).as_deref(), Some("Shift+Win+S"));
        assert_eq!((v(0x53, 0, Some('s')), v(0x53, 4, Some('s')), v(0x20, 0, None)), (None, None, None));
        assert_eq!(v(0x0d, 0, None).as_deref(), Some("Enter"));
        assert_eq!(v(0x74, 4, None).as_deref(), Some("Shift+F5"));
        assert_eq!(v(0x11, 1, None), None, "a modifier alone is nothing yet");
        assert_eq!(dock(rect(100.0, 0.0, 800.0, 600.0), 200.0, 10.0), (690.0, 390.0));
    }
    #[test]
    fn only_the_last_moments_are_kept() {
        let mut t = Tape::default();
        let sec = 10_000_000;
        let whole = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9];
        let rest = [0, 0, 0, 1, 0x41, 7];
        t.picture(0, &rest);
        assert!(t.pictures.is_empty() && t.head().is_none(), "nothing can begin with half a picture");
        for i in 0..400 {
            t.picture(i * sec / 4, if i % 8 == 0 { &whole } else { &rest });
            t.sound(i * RATE / 4, &[1; 24_000]);
        }
        assert_eq!(t.head().unwrap(), whole[..13]);
        let (first, last) = (t.pictures.front().unwrap(), t.pictures.back().unwrap());
        assert!(first.whole);
        let long = (last.at - first.at) / sec;
        assert!((KEPT..KEPT + 4).contains(&long), "{long}");
        let from = first.at * RATE / sec;
        assert!(t.sounds.front().unwrap().0 <= from && t.sounds.front().unwrap().0 + RATE > from);
    }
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
