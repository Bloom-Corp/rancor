//! A library of music and films: what is known about each, how songs make albums, and what plays next.
use crate::order::Order as _;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tune {
    pub path: String,
    pub size: u64,
    pub modified: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Whose album it is, if that is not the one who sings.
    pub of: String,
    pub disc: u16,
    pub track: u16,
    pub year: u16,
    pub secs: u32,
    pub film: bool,
    /// The name of a picture beside it that is its cover.
    pub pic: String,
}
impl Tune {
    pub fn line(&self) -> String {
        let c = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.path,
            self.size,
            self.modified,
            self.disc,
            self.track,
            self.year,
            self.secs,
            self.film as u8,
            c(&self.title),
            c(&self.artist),
            c(&self.album),
            c(&self.of),
            self.pic
        )
    }
    pub fn read(l: &str) -> Option<Tune> {
        let v: Vec<&str> = l.split('\t').collect();
        let [path, size, modified, disc, track, year, secs, film, title, artist, album, of, pic] = v[..] else { return None };
        Some(Tune {
            path: path.into(),
            size: size.parse().ok()?,
            modified: modified.parse().ok()?,
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            of: of.into(),
            disc: disc.parse().ok()?,
            track: track.parse().ok()?,
            year: year.parse().ok()?,
            secs: secs.parse().ok()?,
            film: film == "1",
            pic: pic.into(),
        })
    }
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('\\').map_or("", |p| p.0)
    }
    /// What nobody has written down is taken from the names of the file and its folders.
    pub fn guess(&mut self) {
        let name = self.path.rsplit('\\').next().unwrap_or("");
        let stem = name.rsplit_once('.').map_or(name, |p| p.0);
        if self.film {
            // What is written into films is seldom their name.
            self.title = film_name(stem);
        } else if self.title.trim().is_empty() {
            // `03 - Artist - Title`, `03. Title`, `Artist - Title`.
            let digits = stem.chars().take_while(|c| c.is_ascii_digit()).count();
            let rest = stem[digits..].trim_start_matches(['.', ')', '_', '-', ' ']);
            let numbered = (1..=3).contains(&digits) && !rest.is_empty() && rest.len() < stem.len() - digits;
            if numbered && self.track == 0 {
                self.track = stem[..digits].parse().unwrap_or(0);
            }
            let rest = if numbered { rest } else { stem };
            let (artist, title) = rest.split_once(" - ").unwrap_or(("", rest));
            self.title = title.replace('_', " ").trim().into();
            if self.artist.is_empty() {
                self.artist = artist.trim().into();
            }
        }
    }
    /// Whose it is, for sorting and for its album.
    pub fn owner(&self) -> &str {
        if self.of.is_empty() {
            &self.artist
        } else {
            &self.of
        }
    }
}

/// `The.Long.Film.2019.1080p.x264` is The Long Film (2019).
pub fn film_name(stem: &str) -> String {
    let spaced = if stem.contains(' ') { stem.to_string() } else { stem.replace(['.', '_'], " ") };
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let tech = |w: &str| {
        let w = w.trim_matches(['[', ']', '(', ')', '-']).to_lowercase();
        let first = w.split('-').next().unwrap_or("");
        matches!(
            first,
            "480p"
                | "576p"
                | "720p"
                | "1080p"
                | "1080i"
                | "2160p"
                | "4k"
                | "uhd"
                | "hdr"
                | "hdr10"
                | "x264"
                | "x265"
                | "h264"
                | "h265"
                | "hevc"
                | "bluray"
                | "brrip"
                | "bdrip"
                | "webrip"
                | "web"
                | "hdtv"
                | "dvdrip"
                | "remux"
                | "xvid"
                | "aac"
                | "ac3"
                | "dts"
        )
    };
    let year = |w: &str| w.trim_matches(['[', ']', '(', ')']).parse::<u16>().ok().filter(|y| (1900..2100).contains(y));
    let end = words.iter().skip(1).position(|w| tech(w)).map_or(words.len(), |i| i + 1);
    // Only with such a tail is the last number before it surely a year.
    let bare = end < words.len();
    let at = words[..end].iter().rposition(|w| year(w).is_some()).filter(|i| *i > 0 && (bare || words[*i].starts_with(['(', '['])));
    match at {
        Some(i) => format!("{} ({})", words[..i].join(" "), year(words[i]).unwrap()),
        None => words[..end].join(" "),
    }
}
/// Season and episode: `S02E05`, `2x05`.
pub fn episode(name: &str) -> Option<(u16, u16)> {
    let l = name.to_lowercase();
    let v: Vec<&str> = l.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    v.into_iter().find_map(|w| {
        let (a, b) = match w.strip_prefix('s') {
            Some(r) => r.split_once('e')?,
            None => w.split_once('x').filter(|p| p.0.len() < 3 && p.1.len() < 4)?,
        };
        let b = b.split('e').next()?;
        Some((a.parse().ok()?, b.parse().ok()?))
    })
}

/// Without accents, and without the article in front: how a name is looked for and put in order.
pub fn plain(s: &str) -> String {
    let s: String = s.trim().to_lowercase().chars().map(crate::search::fold).collect();
    s.strip_prefix("the ").map_or(s.clone(), String::from)
}
pub fn fits(t: &Tune, typed: &str) -> bool {
    let all = plain(&format!("{} {} {} {}", t.title, t.artist, t.album, t.of));
    plain(typed).split_whitespace().all(|w| all.contains(w))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub title: String,
    pub artist: String,
    pub year: u16,
    pub tunes: Vec<u32>,
}
/// The albums of these songs, by the name of whoever made them and then by year.
pub fn albums(all: &[Tune], of: impl Iterator<Item = u32>) -> Vec<Album> {
    let mut map: std::collections::HashMap<(String, String), Album> = Default::default();
    for i in of {
        let t = &all[i as usize];
        if t.film || t.album.trim().is_empty() {
            continue;
        }
        // Songs of many artists in one folder are one album, even if nobody has written whose it is.
        let whose = if t.of.is_empty() { t.folder().to_lowercase() } else { plain(&t.of) };
        let a = map.entry((plain(&t.album), whose)).or_insert_with(|| Album { title: t.album.clone(), artist: t.owner().into(), year: t.year, tunes: vec![] });
        if t.of.is_empty() && plain(&a.artist) != plain(&t.artist) {
            a.artist.clear();
        }
        a.year = a.year.max(t.year);
        a.tunes.push(i);
    }
    let mut v: Vec<Album> = map.into_values().collect();
    for a in &mut v {
        a.tunes.order_by(|x, y| {
            let k = |i: &u32| {
                let t = &all[*i as usize];
                (t.disc, t.track, t.path.clone())
            };
            k(x).cmp(&k(y))
        });
    }
    // Those of several artists come at the end.
    v.order_key(|a| (a.artist.is_empty(), plain(&a.artist), a.year, plain(&a.title)));
    v
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Again {
    #[default]
    No,
    All,
    One,
}
/// What plays, and what comes then.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    /// In the order in which they are played.
    pub list: Vec<String>,
    pub at: usize,
    pub again: Again,
    pub mixed: bool,
    /// As it was before it was mixed.
    before: Vec<String>,
}
impl Queue {
    pub fn now(&self) -> Option<&str> {
        self.list.get(self.at).map(|s| s.as_str())
    }
    /// These from now on, beginning with one of them.
    pub fn play(&mut self, v: Vec<String>, at: usize, seed: u64) {
        (self.list, self.at) = (v, at);
        self.before.clear();
        if self.mixed {
            self.mixed = false;
            self.mix(seed);
        }
    }
    /// Mix what is there, or put it in order again. What plays goes on.
    pub fn mix(&mut self, seed: u64) {
        self.mixed = !self.mixed;
        let now = self.now().map(String::from);
        if self.mixed {
            self.before = self.list.clone();
            if self.at < self.list.len() {
                self.list.swap(0, self.at);
            }
            let mut r = seed | 1;
            for i in (2..self.list.len()).rev() {
                // Xorshift is random enough for songs.
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                self.list.swap(i, 1 + (r % i as u64) as usize);
            }
            self.at = 0;
        } else {
            let old = std::mem::take(&mut self.before);
            // What was added or taken away meanwhile stays so.
            let mut left = self.list.clone();
            let mut v: Vec<String> = vec![];
            for o in old {
                if let Some(i) = left.iter().position(|l| *l == o) {
                    v.push(left.remove(i));
                }
            }
            v.append(&mut left);
            self.list = v;
            self.at = now.and_then(|n| self.list.iter().position(|l| *l == n)).unwrap_or(0);
        }
    }
    /// The place of the one that comes by itself.
    pub fn after(&self) -> Option<usize> {
        match self.again {
            Again::One => Some(self.at),
            _ if self.at + 1 < self.list.len() => Some(self.at + 1),
            Again::All if !self.list.is_empty() => Some(0),
            _ => None,
        }
    }
    /// The one somebody asks for with a button.
    pub fn step(&self, by: i32) -> Option<usize> {
        let n = self.list.len() as i32;
        let to = self.at as i32 + by;
        if n == 0 {
            None
        } else if self.again == Again::No {
            (0..n).contains(&to).then_some(to as usize)
        } else {
            Some(to.rem_euclid(n) as usize)
        }
    }
    pub fn next(&mut self, v: Vec<String>) {
        let at = if self.list.is_empty() { 0 } else { self.at + 1 };
        self.list.splice(at..at, v);
    }
    pub fn add(&mut self, v: Vec<String>) {
        self.list.extend(v);
    }
    pub fn take(&mut self, i: usize) {
        if i < self.list.len() {
            self.list.remove(i);
            if i < self.at {
                self.at -= 1;
            }
        }
    }
    pub fn carry(&mut self, from: usize, to: usize) {
        if from >= self.list.len() || to >= self.list.len() {
            return;
        }
        let x = self.list.remove(from);
        self.list.insert(to, x);
        self.at = match self.at {
            a if a == from => to,
            a if from < a && to >= a => a - 1,
            a if from > a && to <= a => a + 1,
            a => a,
        };
    }
}

/// Words below a film: from when, until when, and what.
pub type Said = Vec<(f64, f64, String)>;
/// Subtitles as SRT or WebVTT.
pub fn subtitles(s: &str) -> Said {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let time = |t: &str| {
        let t = t.trim().split(' ').next()?.replace(',', ".");
        t.split(':').try_fold(0.0, |a, p| Some(a * 60.0 + p.parse::<f64>().ok()?))
    };
    let mut out = vec![];
    for block in s.split("\n\n") {
        let mut lines = block.lines();
        let Some((a, b)) = lines.by_ref().find_map(|l| l.split_once("-->")) else { continue };
        let (Some(a), Some(b)) = (time(a), time(b)) else { continue };
        let text: Vec<String> = lines.map(untagged).filter(|l| !l.is_empty()).collect();
        if !text.is_empty() {
            out.push((a, b, text.join("\n")));
        }
    }
    out.order_by(|a, b| a.0.total_cmp(&b.0));
    out
}
fn untagged(l: &str) -> String {
    let (mut s, mut deep) = (String::new(), 0);
    for c in l.chars() {
        match c {
            '<' | '{' => deep += 1,
            '>' | '}' if deep > 0 => deep -= 1,
            _ if deep == 0 => s.push(c),
            _ => {}
        }
    }
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").trim().into()
}
pub fn said(v: &Said, at: f64) -> Option<&str> {
    let i = v.partition_point(|s| s.0 <= at);
    v[..i].iter().rev().take(4).find(|s| s.1 > at).map(|s| s.2.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(path: &str, title: &str, artist: &str, album: &str, track: u16) -> Tune {
        Tune { path: path.into(), title: title.into(), artist: artist.into(), album: album.into(), track, ..Default::default() }
    }
    #[test]
    fn names_say_enough() {
        let g = |p: &str, film| {
            let mut x = Tune { path: format!("C:\\m\\{p}"), film, ..Default::default() };
            x.guess();
            (x.track, x.artist, x.title)
        };
        assert_eq!(g("03 - Kayah - Prawy do lewego.mp3", false), (3, "Kayah".into(), "Prawy do lewego".into()));
        assert_eq!(g("07. Song_two.flac", false), (7, "".into(), "Song two".into()));
        assert_eq!(g("1979.mp3", false), (0, "".into(), "1979".into()));
        assert_eq!(g("99 Luftballons.mp3", false).2, "Luftballons");
        assert_eq!(g("2001 - A Space Odyssey.mkv", true), (0, "".into(), "2001 - A Space Odyssey".into()));
        assert_eq!(film_name("The.Long.Film.2019.1080p.WEB-DL.x264-ABC"), "The Long Film (2019)");
        assert_eq!(film_name("Blade Runner 2049 (2017) [1080p]"), "Blade Runner 2049 (2017)");
        assert_eq!(film_name("holiday in 2019"), "holiday in 2019");
        assert_eq!(film_name("IMG_1234"), "IMG 1234");
        assert_eq!((episode("Show.S02E05.mkv"), episode("show 1x12 name"), episode("film 1920x1080")), (Some((2, 5)), Some((1, 12)), None));
        let x = Tune { year: 1999, secs: 200, film: true, ..t("C:\\a.mp3", "a\tb", "c", "d", 4) };
        assert_eq!(Tune::read(&x.line()), Some(Tune { title: "a b".into(), ..x }));
    }
    #[test]
    fn songs_make_albums() {
        let mut v = vec![
            t("C:\\a\\2.mp3", "two", "The Band", "One", 2),
            t("C:\\a\\1.mp3", "one", "The Band", "One", 1),
            t("C:\\mix\\1.mp3", "x", "Abba", "Hits", 1),
            t("C:\\mix\\2.mp3", "y", "Queen", "Hits", 2),
            t("C:\\l\\1.mp3", "loose", "Z", "", 0),
        ];
        v.push(Tune { of: "Abba".into(), ..t("C:\\b\\1.mp3", "b", "Abba feat. X", "Gold", 1) });
        let a = albums(&v, 0..v.len() as u32);
        assert_eq!(
            a.iter().map(|a| (a.title.as_str(), a.artist.as_str(), a.tunes.clone())).collect::<Vec<_>>(),
            [("Gold", "Abba", vec![5]), ("One", "The Band", vec![1, 0]), ("Hits", "", vec![2, 3])]
        );
        assert!(fits(&v[0], "band TWO") && !fits(&v[0], "three"));
    }
    #[test]
    fn what_comes_next() {
        let l = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        let mut q = Queue::default();
        q.play(l("abcdef"), 2, 1);
        assert_eq!((q.now(), q.after(), q.step(-1), q.step(9)), (Some("c"), Some(3), Some(1), None));
        q.mix(77);
        assert_eq!((q.now(), q.at), (Some("c"), 0));
        let mut s = q.list.clone();
        assert_ne!(s, l("cabdef"));
        s.order();
        assert_eq!(s, l("abcdef"));
        q.next(l("x"));
        assert_eq!(q.list[1], "x");
        q.mix(0);
        assert_eq!((q.list.clone(), q.now()), (l("abcdefx"), Some("c")));
        q.at = 6;
        assert_eq!(q.after(), None);
        q.again = Again::All;
        assert_eq!((q.after(), q.step(1)), (Some(0), Some(0)));
        q.again = Again::One;
        assert_eq!(q.after(), Some(6));
        q.carry(0, 6);
        assert_eq!((q.now(), q.at), (Some("x"), 5));
        q.take(0);
        assert_eq!((q.now(), q.at), (Some("x"), 4));
    }
    #[test]
    fn words_below_a_film() {
        let s = subtitles("1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hello</i>\r\nthere\r\n\r\n2\r\n00:01:00,000 --> 00:01:02,000\r\nBye {\\an8}\r\n");
        assert_eq!(s, [(1.5, 3.0, "Hello\nthere".into()), (60.0, 62.0, "Bye".into())]);
        assert_eq!((said(&s, 2.0), said(&s, 3.5), said(&s, 61.0)), (Some("Hello\nthere"), None, Some("Bye")));
        assert_eq!(subtitles("WEBVTT\n\n01:02.000 --> 01:03.000 align:start\nHi\n")[0].0, 62.0);
    }
}
