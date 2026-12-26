//! Turning a photo without touching the picture: JPEG files have a note about how the camera was held.

const TAG: u16 = 0x0112;

/// What the note says after a quarter turn. Pictures seen in a mirror have numbers of their own.
fn next(o: u16, right: bool) -> u16 {
    let ring: [u16; 4] = if matches!(o, 2 | 4 | 5 | 7) { [2, 7, 4, 5] } else { [1, 6, 3, 8] };
    let at = ring.iter().position(|x| *x == o).unwrap_or(0);
    ring[(at + if right { 1 } else { 3 }) % 4]
}

/// The numbers in a TIFF block, whichever end they begin with.
struct Tiff {
    b: Vec<u8>,
    big: bool,
}
impl Tiff {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.b.get(at..at + 2)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<usize> {
        let b = self.b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as usize)
    }
    fn b16(&self, v: u16) -> [u8; 2] {
        if self.big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }
    fn b32(&self, v: u32) -> [u8; 4] {
        if self.big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }
    fn turn(mut self, right: bool) -> Option<Vec<u8>> {
        let dir = self.u32(4)?;
        let n = self.u16(dir)? as usize;
        let entries = dir + 2;
        let end = entries + n * 12;
        self.b.get(..end + 4)?;
        for i in 0..n {
            let at = entries + i * 12;
            if self.u16(at)? == TAG {
                let new = self.b16(next(self.u16(at + 8)?, right));
                self.b[at + 8..at + 10].copy_from_slice(&new);
                return Some(self.b);
            }
        }
        // There is no such note yet. The list moves to the end with one line more; everything it points at stays where it is.
        let first = (0..n).find(|i| self.u16(entries + i * 12).is_some_and(|t| t > TAG)).unwrap_or(n);
        let mut line = [0u8; 12];
        line[..2].copy_from_slice(&self.b16(TAG));
        line[2..4].copy_from_slice(&self.b16(3));
        line[4..8].copy_from_slice(&self.b32(1));
        line[8..10].copy_from_slice(&self.b16(next(1, right)));
        let split = entries + first * 12;
        let list = [&self.b16(n as u16 + 1)[..], &self.b[entries..split], &line, &self.b[split..end + 4]].concat();
        if self.b.len() % 2 == 1 {
            self.b.push(0);
        }
        let at = self.b32(self.b.len() as u32);
        self.b[4..8].copy_from_slice(&at);
        self.b.extend(list);
        Some(self.b)
    }
}

/// A JPEG file, turned to the right or to the left. `None` when it is none, or a broken one.
pub fn turn(jpeg: &[u8], right: bool) -> Option<Vec<u8>> {
    if !jpeg.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    // Where a new note goes: at the beginning, but after the mark that some programs want to see first.
    let mut fresh = 2;
    let mut at = 2;
    while *jpeg.get(at)? == 0xff {
        let kind = *jpeg.get(at + 1)?;
        let len = u16::from_be_bytes(jpeg.get(at + 2..at + 4)?.try_into().ok()?) as usize;
        let end = at + 2 + len;
        if len < 2 || end > jpeg.len() {
            return None;
        }
        let body = &jpeg[at + 4..end];
        match kind {
            0xe0 => fresh = end,
            0xe1 if body.starts_with(b"Exif\0\0") => {
                let t = &body[6..];
                let big = match t.get(..4)? {
                    b"MM\0*" => true,
                    b"II*\0" => false,
                    _ => return None,
                };
                return put(jpeg, at, end, &Tiff { b: t.to_vec(), big }.turn(right)?);
            }
            // The picture begins.
            0xda => break,
            _ => {}
        }
        at = end;
    }
    let t = Tiff { b: vec![b'I', b'I', b'*', 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0], big: false };
    put(jpeg, fresh, fresh, &t.turn(right)?)
}
fn put(jpeg: &[u8], from: usize, to: usize, tiff: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(tiff.len() + 8).ok()?;
    Some([&jpeg[..from], &[0xff, 0xe1], &len.to_be_bytes(), b"Exif\0\0", tiff, &jpeg[to..]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    const END: [u8; 6] = [0xff, 0xda, 0, 2, 7, 7];
    fn held(j: &[u8]) -> u16 {
        // The first list of the first note.
        let i = j.windows(6).position(|w| w == b"Exif\0\0").unwrap() + 6;
        let t = Tiff { b: j[i..].to_vec(), big: j[i] == b'M' };
        let d = t.u32(4).unwrap();
        let mut found = (0..t.u16(d).unwrap() as usize).map(|n| d + 2 + n * 12).filter(|a| t.u16(*a) == Some(TAG));
        t.u16(found.next().unwrap() + 8).unwrap()
    }
    #[test]
    fn four_turns_and_back() {
        let plain = [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2][..], &END].concat();
        let mut j = plain.clone();
        let mut seen = vec![];
        for _ in 0..4 {
            j = turn(&j, true).unwrap();
            seen.push(held(&j));
        }
        assert_eq!(seen, [6, 3, 8, 1]);
        assert_eq!(held(&turn(&j, false).unwrap()), 8);
        assert!(j.starts_with(&plain[..8]) && j.ends_with(&END));
        assert_eq!((next(2, true), next(7, true), next(2, false), next(99, true)), (7, 4, 5, 6));
    }
    #[test]
    fn other_notes_stay() {
        // Two lines, one before and one after; the second points at a text at the end.
        let mut t = vec![b'M', b'M', 0, b'*', 0, 0, 0, 8, 0, 2];
        t.extend([0x01, 0x00, 0, 3, 0, 0, 0, 1, 0, 9, 0, 0]);
        t.extend([0x01, 0x31, 0, 2, 0, 0, 0, 5, 0, 0, 0, 38]);
        t.extend([0, 0, 0, 0]);
        t.extend(b"abcd\0");
        let j = [&[0xff, 0xd8, 0xff, 0xe1][..], &(t.len() as u16 + 8).to_be_bytes(), b"Exif\0\0", &t, &END].concat();
        let k = turn(&j, true).unwrap();
        assert_eq!(held(&k), 6);
        let i = k.windows(6).position(|w| w == b"Exif\0\0").unwrap() + 6;
        let t = Tiff { b: k[i..].to_vec(), big: true };
        let d = t.u32(4).unwrap();
        assert_eq!((0..3).map(|n| t.u16(d + 2 + n * 12).unwrap()).collect::<Vec<_>>(), [0x100, TAG, 0x131]);
        assert_eq!(&t.b[t.u32(d + 2 + 24 + 8).unwrap()..][..4], b"abcd");
        assert!(k.ends_with(&END));
    }
    #[test]
    fn rubbish_is_left_alone() {
        for r in [&b""[..], b"no", &[0xff, 0xd8, 0xff], &[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff, 1], &[0xff, 0xd8, 0xff, 0xe1, 0, 12, b'E', b'x', b'i', b'f', 0, 0, b'I', b'I', b'*', 0, 9, 9]] {
            assert_eq!(turn(r, true), None);
        }
    }
}
