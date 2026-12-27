//! Something new out of films and sounds: what is asked for, how large and how good it becomes so that it fits, which
//! part of the picture is seen when, and sound that goes faster without going higher.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};

/// Samples in a second, of each of the two channels.
pub const RATE: u32 = 48_000;

/// What it becomes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Mp4,
    Gif,
    M4a,
    Mp3,
    Wav,
    Flac,
}
impl Kind {
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Mp4 => "mp4",
            Kind::Gif => "gif",
            Kind::M4a => "m4a",
            Kind::Mp3 => "mp3",
            Kind::Wav => "wav",
            Kind::Flac => "flac",
        }
    }
    pub fn pictures(self) -> bool {
        matches!(self, Kind::Mp4 | Kind::Gif)
    }
}
/// A film or a sound, or a part of one, in seconds. Until zero: until its end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub path: String,
    #[serde(default)]
    pub from: f64,
    #[serde(default)]
    pub until: f64,
}
impl Part {
    pub fn whole(path: &str) -> Part {
        Part { path: path.into(), ..Default::default() }
    }
}
/// For a while the picture comes closer to a place in it. Times in seconds of the film, places as parts of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zoom {
    pub from: f64,
    pub until: f64,
    pub x: f32,
    pub y: f32,
    /// How many times as large.
    pub by: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// One after the other.
    pub parts: Vec<Part>,
    pub to: String,
    pub kind: Kind,
    /// The part of the picture that stays: left, top, width and height as parts of it.
    pub crop: Option<[f32; 4]>,
    /// Quarters to the right.
    pub turn: u8,
    pub speed: f32,
    /// The shorter side has no more pixels than this; zero: as it is.
    pub short: u32,
    /// No more bytes than this; zero: as many as it takes.
    pub below: u64,
    pub mute: bool,
    pub zooms: Vec<Zoom>,
}
impl Default for Order {
    fn default() -> Order {
        Order { parts: vec![], to: String::new(), kind: Kind::Mp4, crop: None, turn: 0, speed: 1.0, short: 0, below: 0, mute: false, zooms: vec![] }
    }
}
/// What is known about a film before anything is done with it. Its size is the one it is seen in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub secs: f64,
    /// Zero by zero: there is nothing to see.
    pub size: (u32, u32),
    pub fps: f32,
    pub sound: bool,
    /// Bits in a second it has now, all in all; zero: not known.
    pub bits: u32,
}
/// How it is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub size: (u32, u32),
    pub fps: f32,
    /// Bits in a second.
    pub video: u32,
    pub audio: u32,
}

/// Bits for a dot of a picture below which it falls apart into squares.
const LEAST: f64 = 0.055;
const GOOD: f64 = 0.12;
const SHORTS: [u32; 7] = [1440, 1080, 720, 540, 432, 360, 240];

fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}
/// The size of what is seen of a picture, after cropping and turning.
pub fn seen(size: (u32, u32), crop: Option<[f32; 4]>, turn: u8) -> (f64, f64) {
    let c = crop.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (w, h) = (size.0 as f64 * c[2] as f64, size.1 as f64 * c[3] as f64);
    if turn % 2 == 1 {
        (h, w)
    } else {
        (w, h)
    }
}
/// `secs`: how long the new one is. `None`: it cannot be made that small.
pub fn plan(o: &Order, f: &Facts, secs: f64) -> Option<Plan> {
    let secs = secs.max(0.1);
    let (w, h) = seen(f.size, o.crop, o.turn);
    let short = w.min(h);
    // The encoders of old computers end at 4K.
    let own = (4096.0 / w.max(h)).min(2304.0 / short).min(1.0);
    let k = if o.short > 0 { (o.short as f64 / short).min(own) } else { own };
    let fps = if f.fps > 1.0 { (f.fps * o.speed.max(1.0)).min(60.0) } else { 30.0 };
    if o.kind == Kind::Gif {
        let k = k.min(480.0 / w).min(480.0 / h);
        return Some(Plan { size: (even(w * k), even(h * k)), fps: fps.min(15.0), video: 0, audio: 0 });
    }
    let sound = f.sound && !o.mute;
    if !o.kind.pictures() {
        return sound.then_some(Plan { size: (0, 0), fps: 0.0, video: 0, audio: audio_for(o.below, secs)? });
    }
    let sized = |k: f64| (even(w * k), even(h * k));
    let dots = |s: (u32, u32), fps: f32| s.0 as f64 * s.1 as f64 * fps as f64;
    let bits = |s, fps| (dots(s, fps) * GOOD).clamp(400_000.0, 40_000_000.0) as u32;
    let full = sized(k);
    let audio = if sound { 160_000 } else { 0 };
    if o.below == 0 {
        // Made new it does not get better, so it need not get much larger either.
        let most = if f.bits > 0 { (f.bits as f64 * 1.25 * o.speed.max(1.0) as f64).max(600_000.0) as u32 } else { u32::MAX };
        return Some(Plan { size: full, fps, video: bits(full, fps).min(most), audio });
    }
    // What the file itself needs besides pictures and sound, and a little to spare.
    let all = (o.below as f64 * 0.965 - 6_000.0) * 8.0 / secs;
    let audio = if !sound {
        0
    } else if all > 1_500_000.0 {
        160_000
    } else {
        96_000
    };
    let left = all - audio as f64;
    if left < 60_000.0 {
        return None;
    }
    // First fewer pictures, then smaller ones, until each of them has enough.
    let mut ways = vec![(full, fps)];
    if fps > 31.0 {
        ways.push((full, 30.0));
    }
    ways.extend(SHORTS.iter().filter(|s| (**s as f64) < short * k).map(|s| (sized(*s as f64 / short), fps.min(30.0))));
    ways.push((sized((240.0 / short).min(k)), fps.min(15.0)));
    let (size, fps) = ways.iter().copied().find(|(s, f)| left / dots(*s, *f) >= LEAST).unwrap_or(*ways.last()?);
    if left / dots(size, fps) < LEAST / 3.0 {
        return None;
    }
    Some(Plan { size, fps, video: (left as u32).min(bits(size, fps).max(2_000_000)), audio })
}
/// What Windows has for sound, and the most of it that fits.
fn audio_for(below: u64, secs: f64) -> Option<u32> {
    const HAS: [u32; 4] = [192_000, 160_000, 128_000, 96_000];
    if below == 0 {
        return Some(192_000);
    }
    HAS.into_iter().find(|b| *b as f64 / 8.0 * secs * 1.02 + 6_000.0 <= below as f64)
}

/// A size as it is typed: `25`, `25 MB`, `1,5 gb`, `800k`. A bare number means megabytes.
pub fn bytes(s: &str) -> Option<u64> {
    let s = s.trim().to_lowercase().replace(',', ".");
    let n = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ' ').unwrap_or(s.len());
    let v: f64 = s[..n].trim().parse().ok()?;
    let by = match s[n..].trim() {
        "" | "m" | "mb" | "mib" => 1e6,
        "k" | "kb" | "kib" => 1e3,
        "g" | "gb" | "gib" => 1e9,
        _ => return None,
    };
    let b = v * by;
    (20_000.0..1e12).contains(&b).then_some(b as u64)
}

/// How long it takes to come closer, and to go back.
const WAY: f64 = 0.65;
/// What is seen of the picture at that moment, as parts of it.
pub fn view(zooms: &[Zoom], t: f64) -> Rect {
    let near = |z: &Zoom| {
        let way = WAY.min((z.until - z.from).max(0.01) / 2.0);
        let v = ((t - z.from) / way).min((z.until - t) / way).clamp(0.0, 1.0) as f32;
        v * v * v * (v * (v * 6.0 - 15.0) + 10.0)
    };
    // Where one goes over into the next, the nearer one counts.
    let Some((z, v)) = zooms.iter().map(|z| (z, near(z))).filter(|x| x.1 > 0.0).max_by(|a, b| a.1.total_cmp(&b.1)) else { return rect(0.0, 0.0, 1.0, 1.0) };
    let k = 1.0 + (z.by.max(1.0) - 1.0) * v;
    let s = 1.0 / k;
    // It never shows what is beyond the edge.
    let at = |c: f32| (c - s / 2.0).clamp(0.0, 1.0 - s);
    let whole = |c: f32| at(c) * v + (1.0 - s) / 2.0 * (1.0 - v);
    rect(whole(z.x).clamp(0.0, 1.0 - s), whole(z.y).clamp(0.0, 1.0 - s), s, s)
}
/// Clicks become zooms: those that are close in time belong together, and it looks at where most of them are.
/// `clicks`: when and where, in order.
pub fn zooms(clicks: &[(f64, f32, f32)], secs: f64) -> Vec<Zoom> {
    let mut out: Vec<Zoom> = vec![];
    let mut n = 0.0;
    for (t, x, y) in clicks.iter().copied().filter(|c| c.0 < secs) {
        if let Some(z) = out.last_mut().filter(|z| t < z.until + 1.2 && (z.x - x).abs() < 0.3 && (z.y - y).abs() < 0.3) {
            n += 1.0;
            (z.x, z.y) = (z.x + (x - z.x) / n, z.y + (y - z.y) / n);
            z.until = (t + 1.8).min(secs);
            continue;
        }
        n = 1.0;
        let from = (t - WAY - 0.1).max(out.last().map_or(0.0, |z| z.until));
        out.push(Zoom { from, until: (t + 1.8).min(secs), x, y, by: 1.8 });
    }
    out.retain(|z| z.until - z.from > 0.8);
    out
}

/// Sound that goes faster or slower and stays as high as it was: short pieces of it are laid over each other where they
/// fit best.
pub struct Stretch {
    speed: f64,
    /// What came in and is still needed; it begins at sample `from`.
    row: Vec<[f32; 2]>,
    from: usize,
    /// Where the next piece is taken, in what came in.
    at: f64,
    /// The end of the last piece, which fades into the next one.
    tail: Vec<[f32; 2]>,
}
const PIECE: usize = 1920;
const OVER: usize = 480;
const SEEK: usize = 480;
impl Stretch {
    pub fn new(speed: f32) -> Stretch {
        Stretch { speed: speed.clamp(0.25, 8.0) as f64, row: vec![], from: 0, at: 0.0, tail: vec![] }
    }
    pub fn plain(&self) -> bool {
        (self.speed - 1.0).abs() < 0.001
    }
    /// More of it comes in, and what is ready goes out. `end`: that was all.
    pub fn take(&mut self, v: &[[f32; 2]], end: bool) -> Vec<[f32; 2]> {
        if self.plain() {
            return v.to_vec();
        }
        self.row.extend_from_slice(v);
        let mut out = vec![];
        loop {
            let at = self.at as usize - self.from;
            if at + SEEK + PIECE > self.row.len() {
                break;
            }
            let best = if self.tail.is_empty() { at } else { at + self.fit(at) };
            for i in 0..PIECE - OVER {
                let new = self.row[best + i];
                out.push(match self.tail.get(i) {
                    Some(old) => {
                        let k = i as f32 / OVER as f32;
                        [old[0] + (new[0] - old[0]) * k, old[1] + (new[1] - old[1]) * k]
                    }
                    None => new,
                });
            }
            self.tail = self.row[best + PIECE - OVER..best + PIECE].to_vec();
            self.at += (PIECE - OVER) as f64 * self.speed;
            let gone = (self.at as usize - self.from).min(self.row.len());
            self.row.drain(..gone);
            self.from += gone;
        }
        if end {
            out.append(&mut self.tail);
            self.row.clear();
        }
        out
    }
    /// So many samples further on it sounds most like what the last piece ended with.
    fn fit(&self, at: usize) -> usize {
        let like = |d: usize| -> f32 {
            let (mut a, mut b) = (0.0, 1e-6);
            for i in (0..OVER).step_by(4) {
                let (x, y) = (self.tail[i], self.row[at + d + i]);
                let (x, y) = (x[0] + x[1], y[0] + y[1]);
                a += x * y;
                b += y * y;
            }
            a / b.sqrt()
        };
        let best = |r: &mut dyn Iterator<Item = usize>| r.map(|d| (d, like(d))).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0);
        let near = best(&mut (0..SEEK).step_by(8));
        best(&mut (near.saturating_sub(7)..(near + 8).min(SEEK)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PHONE: Facts = Facts { secs: 60.0, size: (1920, 1080), fps: 60.0, sound: true, bits: 0 };

    #[test]
    fn it_fits_under_the_size_that_was_typed() {
        for mb in [3u64, 8, 10, 25, 50, 200] {
            let o = Order { below: mb * 1_000_000, ..Default::default() };
            let p = plan(&o, &PHONE, 60.0).unwrap();
            let all = (p.video + p.audio) as f64 / 8.0 * 60.0;
            assert!(all < o.below as f64, "{mb}: {p:?}");
            assert!(p.size.0.is_multiple_of(2) && p.size.1.is_multiple_of(2) && p.size.0 <= 1920);
        }
        let of = |mb: u64| plan(&Order { below: mb * 1_000_000, ..Default::default() }, &PHONE, 60.0).unwrap();
        assert!(of(8).size.1 < of(25).size.1 && of(200).size == (1920, 1080) && of(200).fps == 60.0);
        // An hour does not go into one megabyte.
        assert_eq!(plan(&Order { below: 1_000_000, ..Default::default() }, &PHONE, 3600.0), None);
        // One that is small already does not become larger.
        let small = Facts { size: (320, 180), fps: 30.0, ..PHONE };
        assert_eq!(plan(&Order { below: 100_000_000, ..Default::default() }, &small, 10.0).unwrap().size, (320, 180));
    }
    #[test]
    fn cropped_turned_and_smaller() {
        let o = Order { crop: Some([0.0, 0.0, 0.5, 1.0]), turn: 1, short: 540, ..Default::default() };
        assert_eq!(plan(&o, &PHONE, 5.0).unwrap().size, (608, 540));
        let g = plan(&Order { kind: Kind::Gif, ..Default::default() }, &PHONE, 5.0).unwrap();
        assert_eq!((g.size, g.fps), ((480, 270), 15.0));
        let s = Order { kind: Kind::M4a, below: 1_000_000, ..Default::default() };
        assert_eq!(plan(&s, &PHONE, 60.0).unwrap().audio, 128_000);
        assert_eq!(plan(&s, &Facts { sound: false, ..PHONE }, 60.0), None);
    }
    #[test]
    fn sizes_as_people_type_them() {
        let v = ["25", "25 MB", "1,5 gb", "800k", " 10mb ", "x", "0", "5 cats", ""].map(bytes);
        assert_eq!(v, [Some(25_000_000), Some(25_000_000), Some(1_500_000_000), Some(800_000), Some(10_000_000), None, None, None, None]);
    }
    #[test]
    fn it_comes_closer_and_goes_back() {
        let z = [Zoom { from: 1.0, until: 5.0, x: 0.9, y: 0.5, by: 2.0 }];
        let all = rect(0.0, 0.0, 1.0, 1.0);
        assert_eq!((view(&z, 0.5), view(&z, 1.0), view(&z, 6.0)), (all, all, all));
        assert_eq!(view(&z, 3.0), rect(0.5, 0.25, 0.5, 0.5));
        let mut last = 1.0;
        for i in 0..100 {
            let v = view(&z, i as f64 / 20.0);
            assert!((v.w - last).abs() < 0.08 && v.x >= 0.0 && v.right() <= 1.0001, "{v:?}");
            last = v.w;
        }
    }
    #[test]
    fn clicks_that_belong_together_are_one_zoom() {
        let v = zooms(&[(2.0, 0.2, 0.2), (3.0, 0.3, 0.2), (9.0, 0.8, 0.8), (99.0, 0.5, 0.5)], 12.0);
        assert_eq!(v.len(), 2);
        assert!((v[0].x - 0.25).abs() < 1e-4 && v[0].until == 4.8 && v[1].from > 8.0);
        assert!(zooms(&[], 5.0).is_empty());
    }
    #[test]
    fn faster_sound_is_as_high_as_before() {
        let hz = 440.0;
        let v: Vec<[f32; 2]> = (0..96_000).map(|i| [(i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin(); 2]).collect();
        for speed in [0.5f32, 1.5, 2.0, 4.0] {
            let mut s = Stretch::new(speed);
            let mut out = vec![];
            for c in v.chunks(1000) {
                out.extend(s.take(c, false));
            }
            out.extend(s.take(&[], true));
            let want = 96_000.0 / speed;
            assert!((out.len() as f32 - want).abs() < 4000.0, "{speed}: {} {want}", out.len());
            let m = &out[2000..out.len() - 2000];
            let ups = m.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count() as f32;
            let heard = ups * RATE as f32 / m.len() as f32;
            assert!((heard - hz).abs() < 12.0, "{speed}: {heard}");
            assert!(m.windows(2).all(|w| (w[0][0] - w[1][0]).abs() < 0.12), "{speed}: it clicks");
        }
        assert_eq!(Stretch::new(1.0).take(&v[..10], true), v[..10]);
    }
}
