//! The notes of a camera in a photo: when, where and how it was taken. Turning a photo without touching
//! the picture: JPEG files have a note about how the camera was held.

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

/// What the camera wrote about a photo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Local time where it was taken, in seconds.
    pub taken: Option<i64>,
    /// How the camera was held, 1 to 8.
    pub held: u16,
    /// North and east.
    pub place: Option<(f32, f32)>,
    pub camera: String,
    pub lens: String,
    /// Parts of a second, f-number, sensitivity, millimetres.
    pub shutter: Option<f64>,
    pub opening: Option<f64>,
    pub iso: Option<u32>,
    pub focal: Option<f64>,
}
impl Tiff {
    /// The lines of a list: what it is about, its kind, how many, and where the value stands.
    fn list(&self, dir: usize) -> Vec<(u16, u16, usize, usize)> {
        let n = self.u16(dir).unwrap_or(0).min(400) as usize;
        let one = |i: usize| {
            let at = dir + 2 + i * 12;
            let (tag, kind, count) = (self.u16(at)?, self.u16(at + 2)?, self.u32(at + 4)?);
            let size = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8].get(kind as usize)? * count;
            Some((tag, kind, count, if size > 4 { self.u32(at + 8)? } else { at + 8 }))
        };
        (0..n).filter_map(one).collect()
    }
    fn part(&self, at: usize) -> Option<f64> {
        let (a, b) = (self.u32(at)?, self.u32(at + 4)?);
        (b != 0).then(|| a as f64 / b as f64)
    }
    fn words(&self, at: usize, n: usize) -> String {
        let b = self.b.get(at..at.saturating_add(n)).unwrap_or(&[]);
        String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).trim().into()
    }
    fn facts(&self) -> Option<Facts> {
        let mut f = Facts { held: 1, ..Default::default() };
        let (mut make, mut model, mut plain) = (String::new(), String::new(), None);
        let mut more = vec![];
        for (tag, _, n, at) in self.list(self.u32(4)?) {
            match tag {
                TAG => f.held = self.u16(at)?,
                0x010f => make = self.words(at, n),
                0x0110 => model = self.words(at, n),
                0x0132 => plain = moment(&self.words(at, n)),
                0x8769 | 0x8825 => more.push((tag, self.u32(at)?)),
                _ => {}
            }
        }
        for (what, dir) in more {
            let (mut n, mut e, mut south, mut west) = (None, None, false, false);
            let grad = |at: usize| Some(self.part(at)? + self.part(at + 8)? / 60.0 + self.part(at + 16).unwrap_or(0.0) / 3600.0);
            for (tag, _, count, at) in self.list(dir) {
                match (what, tag) {
                    (0x8769, 0x9003) => f.taken = moment(&self.words(at, count)),
                    (0x8769, 0x9004) => f.taken = f.taken.or_else(|| moment(&self.words(at, count))),
                    (0x8769, 0x829a) => f.shutter = self.part(at),
                    (0x8769, 0x829d) => f.opening = self.part(at),
                    (0x8769, 0x8827) => f.iso = self.u16(at).map(|v| v as u32),
                    (0x8769, 0x920a) => f.focal = self.part(at),
                    (0x8769, 0xa434) => f.lens = self.words(at, count),
                    (0x8825, 1) => south = self.words(at, 1) == "S",
                    (0x8825, 2) if count >= 3 => n = grad(at),
                    (0x8825, 3) => west = self.words(at, 1) == "W",
                    (0x8825, 4) if count >= 3 => e = grad(at),
                    _ => {}
                }
            }
            if let (Some(n), Some(e)) = (n, e) {
                let v = ((if south { -n } else { n }) as f32, (if west { -e } else { e }) as f32);
                // Cameras that do not know write zeros.
                f.place = Some(v).filter(|v| v.0.abs() <= 90.0 && v.1.abs() <= 180.0 && *v != (0.0, 0.0));
            }
        }
        f.taken = f.taken.or(plain);
        f.camera = if model.to_lowercase().starts_with(make.split(' ').next().unwrap_or("").to_lowercase().as_str()) { model } else { format!("{make} {model}").trim().into() };
        Some(f)
    }
}
/// `2026:12:27 10:15:00` as seconds.
fn moment(s: &str) -> Option<i64> {
    let mut n = s.split(|c: char| !c.is_ascii_digit()).map(|p| p.parse::<i64>().ok());
    let mut next = || n.next().flatten();
    when(next()?, next()?, next()?, next()?, next()?, next().unwrap_or(0))
}
fn when(y: i64, m: i64, d: i64, h: i64, min: i64, s: i64) -> Option<i64> {
    if !(1826..=2200).contains(&y) || !(1..=12).contains(&m) || h > 23 || min > 59 || s > 60 {
        return None;
    }
    let first = crate::date::Date::new(y as i32, m as u8, 1);
    (1..=first.month_len() as i64).contains(&d).then(|| (first.days() + d - 1) * 86400 + h * 3600 + min * 60 + s)
}
/// The facts of a photo, from the beginning of its file.
pub fn facts(b: &[u8]) -> Option<Facts> {
    let mut from = 0;
    // JPEG says where it is; in the others it is found by its first letters.
    while let Some(i) = b[from..].windows(10).position(|w| &w[..6] == b"Exif\0\0" && matches!(&w[6..], b"MM\0*" | b"II*\0")) {
        let t = &b[from + i + 6..];
        let f = Tiff { b: t[..t.len().min(200_000)].to_vec(), big: t[0] == b'M' }.facts();
        if f.is_some() {
            return f;
        }
        from += i + 6;
    }
    // Raw photos are such a list from their first letter on.
    (b.starts_with(b"II*\0") || b.starts_with(b"MM\0*")).then(|| Tiff { b: b.to_vec(), big: b[0] == b'M' }.facts()).flatten()
}
/// The moment in the name of a file, as phones and programs for screenshots write it.
pub fn named(name: &str) -> Option<i64> {
    let b: Vec<char> = name.chars().collect();
    let mut runs: Vec<String> = vec![];
    let mut i = 0;
    while i < b.len() {
        let n = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n > 0 {
            runs.push(b[i..i + n].iter().collect());
        }
        i += n.max(1);
    }
    let num = |s: &str| s.parse::<i64>().ok();
    for (i, r) in runs.iter().enumerate() {
        let rest = |k: usize| runs.get(i + k).map(String::as_str).unwrap_or("");
        let time = |s: [&str; 3]| match s {
            [a, ..] if a.len() >= 6 => (num(&a[..2]).unwrap_or(0), num(&a[2..4]).unwrap_or(0), num(&a[4..6]).unwrap_or(0)),
            [a, b, c] if a.len() == 2 && b.len() == 2 => (num(a).unwrap_or(0), num(b).unwrap_or(0), num(c).filter(|_| c.len() == 2).unwrap_or(0)),
            _ => (12, 0, 0),
        };
        let found = match r.len() {
            8 | 14 => Some(((&r[..4], &r[4..6], &r[6..8]), if r.len() == 14 { time([&r[8..], "", ""]) } else { time([rest(1), rest(2), rest(3)]) })),
            4 if rest(1).len() == 2 && rest(2).len() == 2 => Some(((r.as_str(), rest(1), rest(2)), time([rest(3), rest(4), rest(5)]))),
            _ => None,
        };
        if let Some(t) = found.and_then(|((y, m, d), t)| when(num(y).filter(|y| *y > 1970)?, num(m)?, num(d)?, t.0, t.1, t.2)) {
            return Some(t);
        }
    }
    None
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
    #[test]
    fn what_a_camera_writes() {
        // One list that points at two others.
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        let line = |t: &mut Vec<u8>, tag: u16, kind: u16, n: u32, v: u32| {
            t.extend(tag.to_le_bytes());
            t.extend(kind.to_le_bytes());
            t.extend(n.to_le_bytes());
            t.extend(v.to_le_bytes());
        };
        t.extend(5u16.to_le_bytes());
        line(&mut t, 0x010f, 2, 6, 200);
        line(&mut t, 0x0110, 2, 10, 210);
        line(&mut t, TAG, 3, 1, 6);
        line(&mut t, 0x8769, 4, 1, 80);
        line(&mut t, 0x8825, 4, 1, 120);
        t.resize(80, 0);
        t.extend(2u16.to_le_bytes());
        line(&mut t, 0x9003, 2, 20, 230);
        line(&mut t, 0x829d, 5, 1, 260);
        t.resize(120, 0);
        t.extend(4u16.to_le_bytes());
        line(&mut t, 1, 2, 2, b'N' as u32);
        line(&mut t, 2, 5, 3, 270);
        line(&mut t, 3, 2, 2, b'W' as u32);
        line(&mut t, 4, 5, 3, 300);
        t.resize(200, 0);
        t.extend(b"Apple\0");
        t.resize(210, 0);
        t.extend(b"iPhone 17\0");
        t.resize(230, 0);
        t.extend(b"2026:10:12 14:30:05\0");
        t.resize(260, 0);
        for v in [18u32, 10, 0] {
            t.extend(v.to_le_bytes());
        }
        t.truncate(268);
        t.resize(270, 0);
        for v in [50u32, 1, 30, 1, 0, 1] {
            t.extend(v.to_le_bytes());
        }
        t.resize(300, 0);
        for v in [19u32, 1, 45, 1, 0, 1] {
            t.extend(v.to_le_bytes());
        }
        let j = [&[0xff, 0xd8, 0xff, 0xe1][..], &(t.len() as u16 + 8).to_be_bytes(), b"Exif\0\0", &t, &END].concat();
        let f = facts(&j).unwrap();
        assert_eq!((f.camera.as_str(), f.held, f.opening), ("Apple iPhone 17", 6, Some(1.8)));
        assert_eq!(f.place, Some((50.5, -19.75)));
        assert_eq!(crate::date::exact(f.taken.unwrap()), crate::date::exact(named("IMG_20261012_143005.jpg").unwrap()));
        // Cut off anywhere, it is never a crash.
        (0..j.len()).for_each(|n| _ = facts(&j[..n]));
    }
    #[test]
    fn dates_in_names() {
        let d = |s: &str| named(s).map(|t| (crate::date::Date::of(t).key(), t.rem_euclid(86400)));
        let at = |k: &str, h: i64, m: i64, s: i64| Some((k.to_string(), h * 3600 + m * 60 + s));
        assert_eq!(d("Screenshot 2026-10-12 143022.png"), at("2026-10-12", 14, 30, 22));
        assert_eq!(d("PXL_20261012_143022123.jpg"), at("2026-10-12", 14, 30, 22));
        assert_eq!(d("IMG-20261012-WA0001.jpg"), at("2026-10-12", 12, 0, 0));
        assert_eq!(d("2026-10-12 14.30.22.jpg"), at("2026-10-12", 14, 30, 22));
        assert_eq!(d("20261012143022.mp4"), at("2026-10-12", 14, 30, 22));
        for s in ["DSC_0012.jpg", "12345678.jpg", "20261345.jpg", "a.png", "2026.png"] {
            assert_eq!(d(s), None, "{s}");
        }
    }
}
