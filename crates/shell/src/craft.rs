//! Everything that can be made of a file, in one place. The ring, the menus of Files and of the desktop and the preview
//! all offer this list, each in its own way. The file itself always stays as it is.
use crate::ui::g;
use rancor_core::i18n::tr;
use rancor_core::listing::{extension, Kind};
use rancor_core::media::{self, Order, Part};
use rancor_platform::folder::{Job, Make};
use rancor_platform::paper::{self, Book};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Craft {
    Make(Make),
    Turn(bool),
    Film(Reel),
    /// As it was set up in the preview.
    Order(Order),
    /// One after the other, in one file.
    Join,
    Paper(Page),
    /// Read the codes in a picture.
    Codes,
    /// Lay it out for the phone.
    Phone,
    /// To this phone or computer in the net at home.
    Send(String),
    /// Look at it with everything private covered.
    Safe,
    /// Open it where it can be changed.
    Edit,
    /// Something has to be typed first.
    Ask(Ask),
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reel {
    To(media::Kind),
    Below(u64),
    /// The shorter side.
    Short(u32),
    Speed(f32),
    Mute,
    Turn(u8),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Page {
    Merge,
    /// Every page a document of its own, or a picture.
    Split(bool),
    /// Only these, as they were typed.
    Some(String),
    Smaller,
    Words,
    /// With this password, or without one.
    Lock(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    Size,
    Pages,
    Lock,
}
/// As it is offered.
#[derive(Clone, Debug)]
pub enum Node {
    One(char, String, Craft),
    Many(char, String, Vec<Node>),
}
fn one(glyph: char, label: &str, c: Craft) -> Node {
    Node::One(glyph, label.into(), c)
}
fn many(glyph: char, label: &str, v: Vec<Node>) -> Node {
    Node::Many(glyph, label.into(), v)
}

/// What can be done with all of these at once. `bar`: the bar is there to ask for something that is typed.
pub fn offers(files: &[String], bar: bool) -> Vec<Node> {
    let ext = |e: &[&str]| files.iter().all(|f| e.contains(&extension(f).as_str()));
    let is = |k: Kind| !files.is_empty() && files.iter().all(|p| Kind::of(p, false) == k);
    let single = files.len() == 1;
    if is(Kind::Image) && !files.iter().any(|f| extension(f) == "svg") {
        let make = |label: &str, m| one(g::PICTURE, label, Craft::Make(m));
        let mut kinds = vec![];
        if !ext(&["jpg", "jpeg"]) {
            kinds.push(make("JPEG", Make::Jpeg));
        }
        if !ext(&["png"]) {
            kinds.push(make("PNG", Make::Png));
        }
        if !ext(&["webp"]) {
            kinds.push(make("WebP", Make::Webp));
        }
        if !ext(&["heic", "heif"]) && rancor_platform::image::heic() {
            kinds.push(make("HEIC", Make::Heic));
        }
        kinds.push(one(g::FILE, "PDF", Craft::Make(Make::Pdf)));
        let mut small: Vec<Node> = [500_000u64, 1_000_000, 2_000_000, 10_000_000].iter().map(|n| make(&amount(*n), Make::Below(*n))).collect();
        small.extend([2560, 1920, 1280].iter().map(|n| make(&format!("{n} px"), Make::Within(*n))));
        if bar {
            small.push(one(g::EDIT, tr("Your size…"), Craft::Ask(Ask::Size)));
        }
        let mut v = vec![many(g::PICTURE, tr("Convert"), kinds), many(g::SMALLER, tr("Smaller"), small)];
        if ext(&["jpg", "jpeg", "png", "bmp"]) {
            v.push(many(g::REFRESH, tr("Turn"), vec![one('\u{E7AD}', tr("To the right"), Craft::Turn(true)), one('\u{E7A7}', tr("To the left"), Craft::Turn(false))]));
        }
        v.push(one(g::CUTOUT, tr("Cut out"), Craft::Make(Make::Cutout)));
        if single {
            v.push(one(g::SHIELD, tr("Safe to share"), Craft::Safe));
            v.push(one(g::QR, tr("Read a code"), Craft::Codes));
        } else {
            v.push(one(g::GRID, tr("One sheet"), Craft::Make(Make::Sheet)));
        }
        return v;
    }
    let film = |glyph, label: &str, r| one(glyph, label, Craft::Film(r));
    let speeds = || [0.5f32, 1.25, 1.5, 2.0, 4.0].iter().map(|s| film(g::FORWARD, &format!("{s}×"), Reel::Speed(*s))).collect::<Vec<_>>();
    let (video, audio) = (is(Kind::Video), is(Kind::Audio));
    if video {
        let mut kinds = vec![];
        if !ext(&["mp4"]) {
            kinds.push(film(g::VIDEO, "MP4", Reel::To(media::Kind::Mp4)));
        }
        kinds.push(film(g::PICTURE, "GIF", Reel::To(media::Kind::Gif)));
        kinds.push(film(g::MUSIC, tr("Only the sound"), Reel::To(media::Kind::M4a)));
        kinds.push(film(g::MUSIC, "MP3", Reel::To(media::Kind::Mp3)));
        let mut small: Vec<Node> = [10_000_000u64, 25_000_000, 100_000_000].iter().map(|n| film(g::VIDEO, &amount(*n), Reel::Below(*n))).collect();
        small.extend([1080, 720, 480].iter().map(|n| film(g::VIDEO, &format!("{n}p"), Reel::Short(*n))));
        if bar {
            small.insert(0, one(g::EDIT, tr("Your size…"), Craft::Ask(Ask::Size)));
        }
        let mut v = vec![many(g::VIDEO, tr("Convert"), kinds), many(g::SMALLER, tr("Smaller"), small)];
        if single {
            v.push(one(g::CUT, tr("Trim and crop"), Craft::Edit));
        } else {
            v.push(one(g::LINK, tr("Join"), Craft::Join));
        }
        v.push(many(g::FORWARD, tr("Speed"), speeds()));
        v.push(many(g::REFRESH, tr("Turn"), vec![film('\u{E7AD}', tr("To the right"), Reel::Turn(1)), film('\u{E7A7}', tr("To the left"), Reel::Turn(3))]));
        v.push(film(g::MUTE, tr("Without sound"), Reel::Mute));
        return v;
    }
    if audio && !ext(&["mid"]) {
        let kinds = [("MP3", media::Kind::Mp3, "mp3"), ("M4A", media::Kind::M4a, "m4a"), ("WAV", media::Kind::Wav, "wav"), ("FLAC", media::Kind::Flac, "flac")];
        let kinds = kinds.iter().filter(|k| !ext(&[k.2])).map(|k| film(g::MUSIC, k.0, Reel::To(k.1))).collect();
        let mut small: Vec<Node> = [5_000_000u64, 10_000_000, 25_000_000].iter().map(|n| film(g::MUSIC, &amount(*n), Reel::Below(*n))).collect();
        if bar {
            small.push(one(g::EDIT, tr("Your size…"), Craft::Ask(Ask::Size)));
        }
        let mut v = vec![many(g::MUSIC, tr("Convert"), kinds), many(g::SMALLER, tr("Smaller"), small)];
        v.push(if single { one(g::CUT, tr("Trim"), Craft::Edit) } else { one(g::LINK, tr("Join"), Craft::Join) });
        v.push(many(g::FORWARD, tr("Speed"), speeds()));
        return v;
    }
    // Pictures may be put between the pages of documents.
    let pages = files.iter().filter(|f| extension(f) == "pdf").count();
    let paper = |glyph, label: &str, p| one(glyph, label, Craft::Paper(p));
    if pages == files.len() && pages > 0 {
        let mut v = vec![];
        if single {
            v.push(one(g::EDIT, tr("Pages and signature"), Craft::Edit));
        } else {
            v.push(paper(g::LINK, tr("Put together"), Page::Merge));
        }
        let mut apart = vec![paper(g::FILE, tr("Every page"), Page::Split(false)), paper(g::PICTURE, tr("As pictures"), Page::Split(true))];
        if bar && single {
            apart.push(one(g::EDIT, tr("Some pages…"), Craft::Ask(Ask::Pages)));
        }
        v.push(many(g::CUT, tr("Take apart"), apart));
        v.push(paper(g::SMALLER, tr("Smaller"), Page::Smaller));
        v.push(paper(g::SEARCH, tr("Make searchable"), Page::Words));
        if bar {
            v.push(one(g::LOCK, tr("Password…"), Craft::Ask(Ask::Lock)));
        }
        return v;
    }
    if pages > 0 && files.iter().all(|f| extension(f) == "pdf" || Kind::of(f, false) == Kind::Image) {
        return vec![paper(g::LINK, tr("Put together"), Page::Merge)];
    }
    vec![]
}
/// A size as people say it.
pub fn amount(n: u64) -> String {
    if n < 1_000_000 {
        format!("{} KB", n / 1000)
    } else {
        format!("{} MB", n / 1_000_000)
    }
}

/// A sound stays the kind of sound it is, where we can write that. Films become what everybody can play.
pub fn own(f: &str) -> media::Kind {
    match extension(f).as_str() {
        _ if Kind::of(f, false) != Kind::Audio => media::Kind::Mp4,
        "mp3" => media::Kind::Mp3,
        "wav" => media::Kind::Wav,
        "flac" => media::Kind::Flac,
        _ => media::Kind::M4a,
    }
}

/// What has to be done for it, with a sign and a word for it. `key` opens locked documents. Nothing: this is not a job.
pub fn job(c: &Craft, files: &[String], key: &str) -> Option<(char, &'static str, Job)> {
    let first = files.first()?;
    let v = files.to_vec();
    let films = |r: Reel| -> Job {
        let one = |f: &String| {
            let mut o = Order { parts: vec![Part::whole(f)], kind: own(f), ..Default::default() };
            match r {
                Reel::To(k) => o.kind = k,
                Reel::Below(n) => {
                    o.below = n;
                    // What loses nothing cannot be told how large to be.
                    if matches!(o.kind, media::Kind::Wav | media::Kind::Flac) {
                        o.kind = media::Kind::M4a;
                    }
                }
                Reel::Short(n) => o.short = n,
                Reel::Speed(s) => o.speed = s,
                Reel::Mute => o.mute = true,
                Reel::Turn(q) => o.turn = q,
            }
            o
        };
        Job::Remake(files.iter().map(one).collect())
    };
    let book = |f: &String| Book { files: vec![(f.clone(), key.into())], ..Default::default() };
    let each = |f: &dyn Fn(Book) -> Book| Job::Paper(files.iter().map(|p| (f(book(p)), p.clone())).collect());
    Some(match c {
        Craft::Make(Make::Cutout) => (g::CUTOUT, tr("Cutting out"), Job::Make(Make::Cutout, v)),
        Craft::Make(m) => (g::PICTURE, tr("Converting"), Job::Make(*m, v)),
        Craft::Turn(right) => (g::REFRESH, tr("Turning"), Job::Turn(v, *right)),
        Craft::Film(r) => (if Kind::of(first, false) == Kind::Audio { g::MUSIC } else { g::VIDEO }, tr("Converting"), films(*r)),
        Craft::Order(o) => (if o.kind.pictures() { g::VIDEO } else { g::MUSIC }, tr("Converting"), Job::Remake(vec![o.clone()])),
        Craft::Join => {
            let sound = Kind::of(first, false) == Kind::Audio;
            let kind = if sound { media::Kind::M4a } else { media::Kind::Mp4 };
            (g::LINK, tr("Joining"), Job::Remake(vec![Order { parts: files.iter().map(|f| Part::whole(f)).collect(), kind, ..Default::default() }]))
        }
        Craft::Paper(p) => match p {
            Page::Merge => (g::LINK, tr("Putting together"), Job::Paper(vec![(Book { files: files.iter().map(|f| (f.clone(), key.into())).collect(), ..Default::default() }, first.clone())])),
            Page::Split(drawn) => (g::CUT, tr("Taking apart"), Job::Split(first.clone(), key.into(), *drawn)),
            Page::Some(s) => {
                let n = paper::pages(first, key).ok()?;
                let sheets = paper::chosen(s, n)?.into_iter().map(|page| paper::Sheet { page, ..Default::default() }).collect();
                (g::CUT, tr("Taking apart"), Job::Paper(vec![(Book { sheets, ..book(first) }, first.clone())]))
            }
            Page::Smaller => (g::SMALLER, tr("Making it smaller"), each(&|b| Book { lean: true, ..b })),
            Page::Words => (g::SEARCH, tr("Reading the pages"), each(&|b| Book { words: true, ..b })),
            Page::Lock(k) => (g::LOCK, if k.is_empty() { tr("Unlocking") } else { tr("Locking") }, each(&|b| Book { lock: Some(k.clone()), ..b })),
        },
        Craft::Codes | Craft::Phone | Craft::Send(_) | Craft::Safe | Craft::Edit | Craft::Ask(_) => return None,
    })
}
/// What was typed for it. Nothing: that makes no sense.
pub fn typed(a: Ask, t: &str, files: &[String]) -> Option<Craft> {
    let t = t.trim();
    Some(match a {
        Ask::Size => {
            let n = media::bytes(t).filter(|n| *n >= 10_000)?;
            if files.iter().all(|f| Kind::of(f, false) == Kind::Image) {
                Craft::Make(Make::Below(n))
            } else {
                Craft::Film(Reel::Below(n))
            }
        }
        Ask::Pages => {
            // How many there are is seen when it is done; whether it makes sense already now.
            paper::chosen(t, 100_000).filter(|v| v.len() <= 100_000)?;
            Craft::Paper(Page::Some(t.into()))
        }
        Ask::Lock => Craft::Paper(Page::Lock(t.into())),
    })
}
/// Is this better left to the bar? There it is seen how far it is, it can be stopped and taken back.
pub fn long(c: &Craft) -> bool {
    !matches!(c, Craft::Turn(_) | Craft::Safe | Craft::Edit) && !matches!(c, Craft::Make(m) if !matches!(m, Make::Cutout | Make::Sheet | Make::Below(_)))
}
/// Ask the bar to do it. `false`: there is none.
pub fn hand(c: &Craft, files: &[String]) -> bool {
    serde_json::to_string(&(c, files)).is_ok_and(|s| crate::win::tell(&s))
}
/// How it is said to the preview what to open a file for. No path begins like this.
pub const EDIT: &str = "edit|";
pub const SAFE: &str = "safe|";

#[cfg(test)]
mod tests {
    use super::*;
    fn all(v: &[Node], out: &mut Vec<(String, Craft)>) {
        for n in v {
            match n {
                Node::One(_, l, c) => out.push((l.clone(), c.clone())),
                Node::Many(_, l, k) => {
                    assert!((2..=8).contains(&k.len()), "{l}: {}", k.len());
                    all(k, out);
                }
            }
        }
    }
    #[test]
    fn everything_offered_can_be_done() {
        let f = |n: &str| format!(r"C:\x\{n}");
        let sets = [
            vec![f("a.png")],
            vec![f("a.png"), f("b.jpg")],
            vec![f("a.mov")],
            vec![f("a.mp4"), f("b.mkv")],
            vec![f("a.wav")],
            vec![f("a.mp3"), f("b.ogg")],
            vec![f("a.pdf")],
            vec![f("a.pdf"), f("b.pdf")],
            vec![f("a.pdf"), f("b.png")],
        ];
        for files in sets {
            let v = offers(&files, true);
            assert!(!v.is_empty() && v.len() <= 8, "{files:?}");
            let mut flat = vec![];
            all(&v, &mut flat);
            for (l, c) in flat {
                assert_eq!(serde_json::from_str::<Craft>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
                let here = matches!(c, Craft::Codes | Craft::Safe | Craft::Edit | Craft::Send(_) | Craft::Ask(_));
                assert_eq!(job(&c, &files, "").is_none(), here, "{l}");
            }
        }
        assert!(offers(&[f("a.txt")], true).is_empty() && offers(&[], true).is_empty() && offers(&[f("a.svg")], true).is_empty());
        assert!(offers(&[f("a.pdf"), f("b.txt")], true).is_empty());
    }
    #[test]
    fn a_sound_stays_what_it_is() {
        let Some((_, _, Job::Remake(v))) = job(&Craft::Film(Reel::Speed(2.0)), &["a.mp3".into(), "b.ogg".into(), "c.wav".into()], "") else { panic!() };
        assert_eq!(v.iter().map(|o| o.kind).collect::<Vec<_>>(), [media::Kind::Mp3, media::Kind::M4a, media::Kind::Wav]);
        let Some((_, _, Job::Remake(v))) = job(&Craft::Film(Reel::Below(5_000_000)), &["c.wav".into()], "") else { panic!() };
        assert_eq!((v[0].kind, v[0].below), (media::Kind::M4a, 5_000_000));
    }
    #[test]
    fn what_is_typed_makes_sense() {
        let film = ["a.mp4".to_string()];
        assert_eq!(typed(Ask::Size, "8 MB", &film), Some(Craft::Film(Reel::Below(8_000_000))));
        assert_eq!(typed(Ask::Size, "300 kb", &["a.png".into()]), Some(Craft::Make(Make::Below(300_000))));
        assert_eq!(typed(Ask::Size, "small", &film), None);
        assert_eq!(typed(Ask::Pages, "1-3, 8", &[]), Some(Craft::Paper(Page::Some("1-3, 8".into()))));
        assert_eq!(typed(Ask::Pages, "one", &[]), None);
    }
}
