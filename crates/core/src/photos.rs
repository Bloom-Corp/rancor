//! A library of photos: what is known about each, how they are put together, and where each stands on the wall.
use crate::date::Date;
use crate::i18n::{capital, long_date, month};
use crate::order::Order as _;
use crate::search::fold;
use crate::{places, rect, Rect};
use std::ops::Range;

/// A photo or a film.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub path: String,
    pub size: u64,
    /// Local seconds, as all times here.
    pub modified: i64,
    pub taken: i64,
    pub w: u16,
    pub h: u16,
    /// Of a film; a photo has none.
    pub secs: u32,
    pub film: bool,
    pub place: Option<(f32, f32)>,
    /// Its middle colour, shown until the small picture is there.
    pub hue: u32,
    /// Where its small picture is kept, and how long that is; nothing if it has none yet.
    pub kept: (u64, u32),
    /// It cannot be read.
    pub bad: bool,
}
impl Shot {
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('\\').map_or("", |p| p.0)
    }
    /// One line of the file with all of them.
    pub fn line(&self) -> String {
        let at = self.place.map_or(String::new(), |p| format!("{:.5},{:.5}", p.0, p.1));
        let kind = self.film as u8 + self.bad as u8 * 2;
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{kind}\t{at}\t{:x}\t{}\t{}", self.path, self.size, self.modified, self.taken, self.w, self.h, self.secs, self.hue, self.kept.0, self.kept.1)
    }
    pub fn read(l: &str) -> Option<Shot> {
        let mut p = l.split('\t');
        let path = p.next()?.to_string();
        let mut n = |radix: u32| i64::from_str_radix(p.next()?, radix).ok();
        let (size, modified, taken, w, h, secs, kind) = (n(10)?, n(10)?, n(10)?, n(10)?, n(10)?, n(10)?, n(10)?);
        let place = p.next()?.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        let mut n = |radix: u32| i64::from_str_radix(p.next()?, radix).ok();
        let (hue, from, len) = (n(16)?, n(10)?, n(10)?);
        Some(Shot {
            path,
            size: size as u64,
            modified,
            taken,
            w: w as u16,
            h: h as u16,
            secs: secs as u32,
            film: kind & 1 == 1,
            place,
            hue: hue as u32,
            kept: (from as u64, len as u32),
            bad: kind & 2 == 2,
        })
    }
    pub fn screenshot(&self) -> bool {
        let l = self.path.to_lowercase();
        ["screenshot", "zrzut ekranu", "zrzuty ekranu", "screen shot", "bildschirmfoto"].iter().any(|w| l.contains(w))
    }
}

/// Does it fit everything that was typed? `extra`: the names of its place.
pub fn fits(s: &Shot, typed: &str, extra: &str) -> bool {
    let d = Date::of(s.taken);
    let film = if s.film { "video film wideo" } else { "photo foto zdjęcie" };
    let all: String =
        format!("{} {} {} {} {film} {extra} {:02}.{:02}.{}", s.path, month(d.m), crate::i18n::month_short(d.m), d.y, d.d, d.m, d.y).chars().map(fold).flat_map(char::to_lowercase).collect();
    let typed: String = typed.chars().map(fold).flat_map(char::to_lowercase).collect();
    typed.split_whitespace().all(|w| all.contains(w))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Day,
    Month,
    Year,
}
impl Span {
    /// Two moments with the same number belong together.
    pub fn key(self, t: i64) -> i64 {
        let d = Date::of(t);
        match self {
            Span::Day => d.days(),
            Span::Month => d.y as i64 * 12 + d.m as i64 - 1,
            Span::Year => d.y as i64,
        }
    }
    pub fn title(self, t: i64, now: i64) -> String {
        let d = Date::of(t);
        let far = Date::of(now).days() - d.days();
        match self {
            Span::Day if far == 0 => crate::i18n::tr("Today").into(),
            Span::Day if far == 1 => crate::i18n::tr("Yesterday").into(),
            Span::Day if d.y == Date::of(now).y => capital(&long_date(d)),
            Span::Day => format!("{}{} {}", capital(&long_date(d)), if crate::i18n::polish() { "" } else { "," }, d.y),
            Span::Month => format!("{} {}", capital(month(d.m)), d.y),
            Span::Year => d.y.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: i64,
    pub from: usize,
    pub to: usize,
    pub y: f32,
}
/// Photos in squares, one row below the other, with a line above each group.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wall {
    pub groups: Vec<Group>,
    pub cols: usize,
    pub cell: f32,
    pub gap: f32,
    pub head: f32,
    pub x: f32,
    pub high: f32,
}
impl Wall {
    /// `keys`: which group each photo belongs to, in the order they are shown. `want`: about how wide a square is to be.
    pub fn new(keys: impl Iterator<Item = i64>, x: f32, w: f32, want: f32, gap: f32, head: f32, y: f32) -> Wall {
        let cols = ((w + gap) / (want + gap)).round().max(1.0) as usize;
        let cell = (w + gap) / cols as f32 - gap;
        let mut v = Wall { groups: vec![], cols, cell, gap, head, x, high: 0.0 };
        for (i, k) in keys.enumerate() {
            match v.groups.last_mut() {
                Some(g) if g.key == k => g.to = i + 1,
                _ => v.groups.push(Group { key: k, from: i, to: i + 1, y: 0.0 }),
            }
        }
        let mut at = y;
        for g in &mut v.groups {
            g.y = at;
            at += head + (g.to - g.from).div_ceil(cols) as f32 * (cell + gap) + 14.0;
        }
        v.high = at;
        v
    }
    /// How many photos it was laid out for.
    pub fn len(&self) -> usize {
        self.groups.last().map_or(0, |g| g.to)
    }
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
    pub fn group(&self, i: usize) -> Option<&Group> {
        self.groups.get(self.groups.partition_point(|g| g.to <= i))
    }
    /// Nothing at all for a photo that came after the wall was laid out.
    pub fn of(&self, i: usize) -> Rect {
        let Some(g) = self.group(i) else { return Rect::default() };
        let n = i - g.from;
        rect(self.x + (n % self.cols) as f32 * (self.cell + self.gap), g.y + self.head + (n / self.cols) as f32 * (self.cell + self.gap), self.cell, self.cell)
    }
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        let g = &self.groups[self.groups.partition_point(|g| g.y <= y).checked_sub(1)?];
        let row = ((y - g.y - self.head) / (self.cell + self.gap)).floor();
        let col = ((x - self.x) / (self.cell + self.gap)).floor();
        if row < 0.0 || col < 0.0 || col as usize >= self.cols {
            return None;
        }
        let i = g.from + row as usize * self.cols + col as usize;
        (i < g.to && self.of(i).contains(x, y)).then_some(i)
    }
    /// The groups between two heights.
    pub fn heads(&self, from: f32, to: f32) -> Range<usize> {
        let a = self.groups.partition_point(|g| g.y <= from).saturating_sub(1);
        a..self.groups.partition_point(|g| g.y < to).max(a)
    }
    /// The photos of a group between two heights.
    pub fn between(&self, g: &Group, from: f32, to: f32) -> Range<usize> {
        let row = |y: f32| ((y - g.y - self.head) / (self.cell + self.gap)).max(0.0);
        let a = g.from + row(from).floor() as usize * self.cols;
        let b = g.from + row(to).ceil() as usize * self.cols;
        a.min(g.to)..b.clamp(a.min(g.to), g.to)
    }
    /// The photo one step away. Up and down keep the column as well as they can.
    pub fn step(&self, i: usize, dx: i32, dy: i32) -> usize {
        if dy == 0 {
            return (i as i64 + dx as i64).clamp(0, self.len().max(1) as i64 - 1) as usize;
        }
        let k = self.groups.partition_point(|g| g.to <= i);
        let Some(g) = self.groups.get(k) else { return i };
        let col = (i - g.from) % self.cols;
        if dy > 0 {
            if i - col + self.cols < g.to {
                return (i + self.cols).min(g.to - 1);
            }
            return self.groups.get(k + 1).map_or(i, |g| (g.from + col).min(g.to - 1));
        }
        if i >= g.from + self.cols {
            return i - self.cols;
        }
        let Some(p) = k.checked_sub(1).map(|k| &self.groups[k]) else { return i };
        let last = p.from + (p.to - p.from - 1) / self.cols * self.cols;
        (last + col).min(p.to - 1)
    }
}
/// The cities of some photos, those with most photos first, as one line.
pub fn whereabouts(cities: impl Iterator<Item = Option<u32>>) -> String {
    let mut n: Vec<(u32, usize)> = vec![];
    for c in cities.flatten() {
        match n.iter_mut().find(|x| x.0 == c) {
            Some(x) => x.1 += 1,
            None => n.push((c, 1)),
        }
    }
    n.order_key(|x| std::cmp::Reverse(x.1));
    let v: Vec<&str> = n.iter().take(3).map(|x| places::city(x.0)).collect();
    v.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shot() -> Shot {
        Shot {
            path: r"C:\Zdjęcia\Lato\a b.jpg".into(),
            size: 5,
            modified: 7,
            taken: Date::new(2026, 10, 12).at(870),
            w: 4000,
            h: 3000,
            place: Some((50.06, 19.94)),
            hue: 0xa0b0c0,
            kept: (9, 10),
            ..Default::default()
        }
    }
    #[test]
    fn a_line_and_back() {
        let s = shot();
        assert_eq!(Shot::read(&s.line()), Some(s.clone()));
        let f = Shot { film: true, secs: 61, bad: true, place: None, taken: -5, ..s };
        assert_eq!(Shot::read(&f.line()), Some(f));
        assert_eq!(Shot::read("a\tb"), None);
    }
    #[test]
    fn what_is_typed_is_found() {
        let s = shot();
        for t in ["lato", "zdjecia 2026", "krakow", "12.10", ""] {
            assert!(fits(&s, t, "Kraków Polska"), "{t}");
        }
        assert!(!fits(&s, "2025", ""));
    }
    #[test]
    fn every_photo_has_its_place() {
        let keys = [5, 5, 5, 5, 5, 4, 3, 3];
        let w = Wall::new(keys.into_iter(), 10.0, 316.0, 100.0, 8.0, 30.0, 0.0);
        assert_eq!((w.cols, w.cell, w.groups.len()), (3, 100.0, 3));
        for i in 0..keys.len() {
            let r = w.of(i);
            assert_eq!(w.at(r.cx(), r.cy()), Some(i));
            assert!(r.bottom() <= w.high);
        }
        assert_eq!(w.at(12.0, 5.0), None);
        assert_eq!((w.step(4, 0, 1), w.step(5, 0, 1), w.step(5, 0, -1), w.step(1, 0, 1), w.step(2, 0, 1)), (5, 6, 3, 4, 4));
        assert_eq!((w.step(7, 1, 0), w.step(0, -1, 0), w.step(0, 0, -1)), (7, 0, 0));
        let mut seen = vec![];
        for g in &w.groups[w.heads(0.0, w.high)] {
            seen.extend(w.between(g, 0.0, w.high));
        }
        assert_eq!(seen, (0..8).collect::<Vec<_>>());
        assert_eq!(w.between(&w.groups[0], 140.0, 200.0), 3..5);
    }
    #[test]
    fn a_wall_not_laid_out_yet_is_harmless() {
        for w in [Wall::default(), Wall::new([1, 1].into_iter(), 0.0, 300.0, 100.0, 8.0, 30.0, 0.0)] {
            assert_eq!(w.of(7), Rect::default());
            assert_eq!((w.step(7, 0, 1), w.step(7, 0, -1)), (7, 7));
            w.step(7, 1, 0);
            assert_eq!(w.at(5.0, 5.0), None);
            assert_eq!(w.heads(900.0, 950.0).len(), w.groups.len());
        }
    }
}
