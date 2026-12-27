//! What somebody asks for in plain words, in English or in Polish: "quiet until 3", "make this smaller than 10 MB",
//! "otwórz moje rzeczy do pracy". Only patterns, no guessing: whatever is not understood is simply searched for.
use crate::profile::For;
use crate::search::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Heic,
    Pdf,
    Webp,
    Gif,
    Mp4,
    Mp3,
    Wav,
    Flac,
    /// Whatever sound is in it.
    Sound,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Desktop,
    Documents,
    Downloads,
    Pictures,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Nobody interrupts, for so many minutes, or until told otherwise.
    Quiet(Option<i64>),
    Loud,
    /// The computer does not go to sleep.
    Awake(Option<i64>),
    /// It may again.
    Sleepy,
    Timer(i64),
    /// Do something with the files that are chosen: make them smaller than so many bytes, or than so many pixels.
    Below(u64),
    Within(u32),
    Into(Kind),
    /// All of them in one: films, sounds, documents.
    Join,
    /// What the picture is about, without the rest.
    Cutout,
    /// Hide what nobody else should read.
    Safe,
    Zip,
    Unzip,
    Rename,
    Move(Place),
    Copy(Place),
    /// A profile, by what it is for or by its place among those that were given.
    Profile(usize),
    Leave,
    Volume(u8),
    Bright(u8),
    Dim,
    Draw,
    CleanKeys,
    Desktop,
}

/// Small letters without marks, numbers apart from what follows them.
fn words(q: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut last = ' ';
    for c in q.chars().filter(|c| !matches!(c, '\'' | '’')).map(fold) {
        let inside = matches!(c, ':' | '.' | ',') && last.is_ascii_digit();
        if !c.is_alphanumeric() && !inside {
            last = ' ';
            continue;
        }
        // "10mb" is two words, and so is "5pm".
        let split = last == ' ' || (last.is_ascii_digit() || matches!(last, ':' | '.' | ',')) != (c.is_ascii_digit() || inside);
        if split {
            out.push(String::new());
        }
        out.last_mut().unwrap().push(c);
        last = c;
    }
    out.iter_mut().for_each(|w| *w = w.trim_end_matches([':', '.', ',']).into());
    out.retain(|w| !w.is_empty());
    // Names of files are one word again.
    let mut i = 0;
    while i + 1 < out.len() {
        if out[i] == "mp" && matches!(out[i + 1].as_str(), "3" | "4") {
            let n = out.remove(i + 1);
            out[i].push_str(&n);
        }
        i += 1;
    }
    out
}
fn number(w: &str) -> Option<f64> {
    let n = match w {
        "a" | "an" | "one" | "jeden" | "jedna" | "jedno" => 1.0,
        "two" | "dwa" | "dwie" | "couple" => 2.0,
        "three" | "trzy" => 3.0,
        "four" | "cztery" => 4.0,
        "five" | "piec" => 5.0,
        "ten" | "dziesiec" => 10.0,
        "fifteen" | "pietnascie" | "kwadrans" => 15.0,
        "twenty" | "dwadziescia" => 20.0,
        "thirty" | "trzydziesci" => 30.0,
        _ => return w.replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0),
    };
    Some(n)
}
fn unit(w: &str) -> Option<f64> {
    match w {
        "m" | "min" | "mins" | "minute" | "minutes" | "minut" | "minuty" | "minute_" | "minuta" => Some(1.0),
        "h" | "hr" | "hrs" | "hour" | "hours" | "godz" | "godzine" | "godziny" | "godzin" | "godzina" => Some(60.0),
        _ => None,
    }
}
/// How long, in minutes: "2 hours 15 min", "half an hour", "godzinę", "kwadrans".
fn long(w: &[&str]) -> Option<i64> {
    let (mut sum, mut i, mut any) = (0.0, 0, false);
    while i < w.len() {
        match (w[i], w.get(i + 1).copied()) {
            ("half" | "pol", Some(n)) => {
                let skip = if n == "an" || n == "a" { 2 } else { 1 };
                if let Some(u) = w.get(i + skip).and_then(|u| unit(u)) {
                    (sum, any) = (sum + u / 2.0, true);
                    i += skip;
                }
            }
            ("kwadrans", _) => (sum, any) = (sum + 15.0, true),
            (n, Some(u)) if number(n).is_some() && unit(u).is_some() => {
                (sum, any) = (sum + number(n)? * unit(u)?, true);
                i += 1;
            }
            // "for hour", "przez godzinę"
            (u, _) if !any && matches!(u, "godzine" | "hour" | "minute" | "minute_") => (sum, any) = (sum + unit(u)?, true),
            _ => {}
        }
        i += 1;
    }
    (any && (1.0..=7.0 * 24.0 * 60.0).contains(&sum)).then_some(sum.round() as i64)
}
/// From now until then, in minutes: "until 3", "till 5 pm", "do 15:30", "until tomorrow".
fn until(w: &[&str], now: i64) -> Option<i64> {
    let i = w.iter().position(|w| matches!(*w, "until" | "till" | "til" | "do"))?;
    let rest: Vec<&str> = w[i + 1..].iter().copied().filter(|w| !matches!(*w, "the" | "godz" | "godziny" | "o" | "clock")).collect();
    let first = *rest.first()?;
    let next = |at: i64| (at - now - 1).rem_euclid(1440) + 1;
    match first {
        "tomorrow" | "jutra" | "morning" | "rana" => return Some(next(7 * 60)),
        "noon" | "poludnia" => return Some(next(12 * 60)),
        "evening" | "tonight" | "wieczora" => return Some(next(18 * 60)),
        "midnight" | "polnocy" => return Some(next(0)),
        _ => {}
    }
    let (h, m) = match first.split_once([':', '.']) {
        Some((h, m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        None => (first.parse::<i64>().ok()?, 0),
    };
    if h > 24 || m > 59 {
        return None;
    }
    match rest.get(1).copied() {
        Some("pm") if h <= 12 => Some(next((h % 12 + 12) * 60 + m)),
        Some("am") if h <= 12 => Some(next(h % 12 * 60 + m)),
        // Without a word about it, the next time a clock with hands shows that.
        _ if (1..=12).contains(&h) && !first.starts_with('0') => Some(next(h % 12 * 60 + m).min(next((h % 12 + 12) * 60 + m))),
        _ => Some(next(h % 24 * 60 + m)),
    }
}
fn size(w: &[&str]) -> Option<Wish> {
    w.windows(2).find_map(|p| {
        let n = number(p[0]).filter(|n| *n > 0.0 && p[0].starts_with(|c: char| c.is_ascii_digit()))?;
        match p[1] {
            "kb" | "k" => Some(Wish::Below((n * 1e3) as u64)),
            "mb" | "mega" | "megabytes" | "megabajtow" | "megabajty" => Some(Wish::Below((n * 1e6) as u64)),
            "px" | "pixels" | "pikseli" | "pixel" => Some(Wish::Within(n as u32)),
            _ => None,
        }
    })
}
fn kind(w: &str) -> Option<Kind> {
    match w {
        "jpg" | "jpeg" => Some(Kind::Jpeg),
        "png" => Some(Kind::Png),
        "heic" | "heif" => Some(Kind::Heic),
        "pdf" => Some(Kind::Pdf),
        "webp" => Some(Kind::Webp),
        "gif" => Some(Kind::Gif),
        "mp4" => Some(Kind::Mp4),
        "mp3" => Some(Kind::Mp3),
        "wav" => Some(Kind::Wav),
        "flac" => Some(Kind::Flac),
        "sound" | "audio" | "dzwiek" => Some(Kind::Sound),
        _ => None,
    }
}
fn place(w: &[&str]) -> Option<Place> {
    w.iter().find_map(|w| match *w {
        "desktop" | "pulpit" => Some(Place::Desktop),
        "documents" | "dokumentow" | "dokumenty" => Some(Place::Documents),
        "downloads" | "pobranych" | "pobrane" => Some(Place::Downloads),
        "pictures" | "photos" | "obrazow" | "obrazy" | "zdjec" => Some(Place::Pictures),
        _ => None,
    })
}

/// `now`: minutes after midnight. `profiles`: their names and what they are for.
pub fn understand(q: &str, now: i64, profiles: &[(&str, For)]) -> Option<Wish> {
    let own = words(q);
    let w: Vec<&str> = own.iter().map(|w| w.as_str()).collect();
    if w.len() > 14 {
        return None;
    }
    let has = |all: &[&str]| w.iter().any(|x| all.contains(x));
    let begins = |all: &[&str]| w.first().is_some_and(|x| all.contains(x));
    // Two words that stand together.
    let pair = |a: &[&str], b: &[&str]| w.windows(2).any(|p| a.contains(&p[0]) && b.contains(&p[1]));
    let time = || until(&w, now).or_else(|| long(&w));

    let polite = has(&["quiet", "silence", "hush", "cisza", "cicho", "ciszy"]) || pair(&["not", "dont"], &["disturb"]) || pair(&["nie"], &["przeszkadzaj", "przeszkadzac"]);
    if polite && (has(&["off", "end", "stop", "koniec", "wylacz", "over", "no"]) && !pair(&["do"], &["not"])) {
        return Some(Wish::Loud);
    }
    if polite {
        let t = time();
        // Alone it is the name of a switch, which is found anyway.
        return (t.is_some() || begins(&["be", "badz", "please"])).then_some(Wish::Quiet(t));
    }
    if has(&["awake", "czuwaj"]) || (pair(&["dont", "not"], &["sleep"]) || pair(&["nie"], &["usypiaj", "zasypiaj", "spij"])) {
        return (w.len() > 1).then(|| Wish::Awake(time()));
    }
    if pair(&["can", "may", "mozesz"], &["sleep", "spac", "zasnac"]) || w.windows(3).any(|p| p[1..] == ["can", "sleep"]) {
        return Some(Wish::Sleepy);
    }
    let these = has(&[
        "this", "these", "it", "them", "to", "te", "ten", "tego", "file", "files", "photo", "photos", "picture", "pictures", "plik", "pliki", "film", "films", "video", "videos", "filmy", "pdf",
        "pdfs", "zdjecie", "zdjecia", "obraz", "obrazek",
    ]);
    let shrink = has(&["smaller", "shrink", "compress", "under", "below", "resize", "mniejszy", "mniejsze", "mniejsza", "zmniejsz", "skompresuj", "ponizej"]);
    if shrink {
        if let Some(s) = size(&w) {
            return Some(s);
        }
    }
    if begins(&["convert", "change", "turn", "make", "save", "zamien", "przerob", "zapisz", "konwertuj"]) && these {
        let after = w.iter().position(|w| matches!(*w, "to" | "into" | "as" | "a" | "na" | "do" | "w" | "jako")).map_or(0, |i| i + 1);
        if let Some(k) = w[after..].iter().find_map(|w| kind(w)) {
            return Some(Wish::Into(k));
        }
    }
    if has(&["background", "tlo", "tla"]) && has(&["remove", "cut", "usun", "wytnij", "without", "bez"]) || begins(&["cut", "wytnij"]) && has(&["out"]) {
        return Some(Wish::Cutout);
    }
    if these && w.len() <= 5 {
        match w[0] {
            "join" | "merge" | "combine" | "polacz" | "scal" => return Some(Wish::Join),
            "hide" | "cover" | "censor" | "blur" | "zakryj" | "zamaz" if has(&["faces", "face", "private", "numbers", "twarz", "twarze", "dane"]) => return Some(Wish::Safe),
            _ => {}
        }
    }
    if these && w.len() <= 4 {
        match w[0] {
            "zip" | "spakuj" | "pack" => return Some(Wish::Zip),
            "unzip" | "unpack" | "extract" | "rozpakuj" => return Some(Wish::Unzip),
            "rename" => return Some(Wish::Rename),
            _ => {}
        }
        if pair(&["zmien"], &["nazwe"]) {
            return Some(Wish::Rename);
        }
    }
    if these {
        if let Some(p) = place(&w) {
            if begins(&["move", "przenies", "put", "wrzuc"]) {
                return Some(Wish::Move(p));
            }
            if begins(&["copy", "skopiuj", "kopiuj"]) {
                return Some(Wish::Copy(p));
            }
        }
    }
    if begins(&["volume", "glosnosc", "brightness", "jasnosc"]) || begins(&["set", "ustaw"]) && has(&["volume", "glosnosc", "brightness", "jasnosc"]) {
        let n = w.iter().find_map(|w| w.parse::<u8>().ok()).filter(|n| *n <= 100)?;
        return Some(if has(&["volume", "glosnosc"]) { Wish::Volume(n) } else { Wish::Bright(n) });
    }
    if begins(&["wake", "remind", "przypomnij", "obudz"]) || begins(&["set", "start", "ustaw"]) && has(&["timer", "minutnik"]) {
        return long(&w).map(|m| Wish::Timer(m * 60));
    }
    if has(&["keyboard", "keys", "klawiature", "klawiatury"]) && has(&["clean", "wipe", "wyczysc", "wyczyscic", "czyszczenie", "umyj"]) {
        return Some(Wish::CleanKeys);
    }
    if has(&["draw", "rysuj", "pisz", "write"]) && has(&["screen", "ekranie"]) {
        return Some(Wish::Draw);
    }
    if has(&["dim", "darken", "przyciemnij"]) && w.len() > 1 {
        return Some(Wish::Dim);
    }
    if has(&["show", "pokaz"]) && has(&["desktop", "pulpit"]) || begins(&["hide", "minimize", "schowaj", "zminimalizuj"]) && has(&["everything", "all", "wszystko", "wszystkie"]) {
        return Some(Wish::Desktop);
    }
    profile(&w, profiles)
}
/// "work mode", "open my work stuff", "time to play", "tryb praca", "koniec pracy".
fn profile(w: &[&str], all: &[(&str, For)]) -> Option<Wish> {
    let has = |v: &[&str]| w.iter().any(|x| v.contains(x));
    let what = |k: For| -> &'static [&'static str] {
        match k {
            For::Work => &["work", "working", "praca", "pracy", "prace", "pracowac"],
            For::Gaming => &["gaming", "game", "games", "play", "gra", "gry", "grania", "grac", "granie"],
            For::Dev => &["dev", "coding", "code", "programming", "programowania", "programowac", "kodowania", "programowanie"],
            For::Hybrid => &["hybrid", "hybryda", "hybrydowy"],
        }
    };
    let about = |i: &(&str, For)| {
        let name = words(i.0);
        !name.is_empty() && w.windows(name.len()).any(|x| x.iter().zip(&name).all(|(a, b)| *a == b))
    };
    let ends = has(&["leave", "end", "stop", "exit", "quit", "done", "finish", "koniec", "skoncz", "wylacz", "zakoncz"]);
    let asks = has(&["mode", "profile", "stuff", "things", "time", "start", "switch", "ready", "tryb", "profil", "rzeczy", "czas", "przelacz", "zacznij"]);
    if !ends && !asks || w.len() < 2 {
        return None;
    }
    let i = all.iter().position(about).or_else(|| all.iter().position(|p| has(what(p.1))));
    match i {
        Some(_) if ends => Some(Wish::Leave),
        Some(i) => Some(Wish::Profile(i)),
        None if ends && has(&["profile", "mode", "profil", "tryb"]) => Some(Wish::Leave),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [(&str, For); 5] = [("Work", For::Work), ("Gaming", For::Gaming), ("Dev", For::Dev), ("Hybrid", For::Hybrid), ("Night shift", For::Work)];
    fn at(q: &str, h: i64, m: i64) -> Option<Wish> {
        understand(q, h * 60 + m, &ALL)
    }
    fn all(v: &[(&str, Wish)]) {
        // It is 14:10.
        for (q, w) in v {
            assert_eq!(at(q, 14, 10).as_ref(), Some(w), "{q}");
        }
    }
    #[test]
    fn quiet_for_a_while() {
        all(&[
            ("quiet until 3", Wish::Quiet(Some(50))),
            ("quiet until 3 pm", Wish::Quiet(Some(50))),
            ("quiet until 3am", Wish::Quiet(Some(770))),
            ("Quiet till 15:30!", Wish::Quiet(Some(80))),
            ("be quiet for half an hour", Wish::Quiet(Some(30))),
            ("do not disturb for 2 hours", Wish::Quiet(Some(120))),
            ("don't disturb me until tomorrow", Wish::Quiet(Some(1010))),
            ("be quiet", Wish::Quiet(None)),
            ("cisza do 16", Wish::Quiet(Some(110))),
            ("nie przeszkadzaj przez godzinę", Wish::Quiet(Some(60))),
            ("cisza przez 45 minut", Wish::Quiet(Some(45))),
            ("nie przeszkadzać do wieczora", Wish::Quiet(Some(230))),
            ("quiet off", Wish::Loud),
            ("koniec ciszy", Wish::Loud),
        ]);
        // The next time a clock shows it.
        assert_eq!(at("quiet until 3", 23, 0), Some(Wish::Quiet(Some(240))));
        assert_eq!(at("cisza do 7:30", 23, 0), Some(Wish::Quiet(Some(510))));
    }
    #[test]
    fn awake_and_the_time() {
        all(&[
            ("stay awake for 2 hours", Wish::Awake(Some(120))),
            ("stay awake until 18:00", Wish::Awake(Some(230))),
            ("don't sleep", Wish::Awake(None)),
            ("nie usypiaj przez 1,5 godziny", Wish::Awake(Some(90))),
            ("nie zasypiaj", Wish::Awake(None)),
            ("you can sleep", Wish::Sleepy),
            ("możesz spać", Wish::Sleepy),
            ("remind me in 10 minutes", Wish::Timer(600)),
            ("set a timer for 1 hour 15 min", Wish::Timer(4500)),
            ("przypomnij mi za kwadrans", Wish::Timer(900)),
        ]);
    }
    #[test]
    fn with_these_files() {
        all(&[
            ("make this smaller than 10 MB", Wish::Below(10_000_000)),
            ("make these photos smaller than 1.5mb", Wish::Below(1_500_000)),
            ("shrink this to 500 kb", Wish::Below(500_000)),
            ("resize it to 1920 px", Wish::Within(1920)),
            ("zmniejsz to do 2 MB", Wish::Below(2_000_000)),
            ("zmniejsz zdjęcia do 1280 pikseli", Wish::Within(1280)),
            ("convert this to jpg", Wish::Into(Kind::Jpeg)),
            ("turn these into a pdf", Wish::Into(Kind::Pdf)),
            ("save this as png", Wish::Into(Kind::Png)),
            ("zamień to na heic", Wish::Into(Kind::Heic)),
            ("convert this to gif", Wish::Into(Kind::Gif)),
            ("zamień ten film na mp3", Wish::Into(Kind::Mp3)),
            ("merge these pdfs", Wish::Join),
            ("połącz te filmy", Wish::Join),
            ("remove the background", Wish::Cutout),
            ("usuń tło", Wish::Cutout),
            ("cover faces in this", Wish::Safe),
            ("zip these files", Wish::Zip),
            ("spakuj to", Wish::Zip),
            ("unzip this", Wish::Unzip),
            ("rozpakuj ten plik", Wish::Unzip),
            ("rename this", Wish::Rename),
            ("zmień nazwę tego pliku", Wish::Rename),
            ("move this to downloads", Wish::Move(Place::Downloads)),
            ("copy these to the desktop", Wish::Copy(Place::Desktop)),
            ("przenieś te pliki do dokumentów", Wish::Move(Place::Documents)),
        ]);
    }
    #[test]
    fn what_i_am_about_to_do() {
        all(&[
            ("open my work stuff", Wish::Profile(0)),
            ("work mode", Wish::Profile(0)),
            ("time to play", Wish::Profile(1)),
            ("switch to dev", Wish::Profile(2)),
            ("start coding", Wish::Profile(2)),
            ("night shift mode", Wish::Profile(4)),
            ("otwórz moje rzeczy do pracy", Wish::Profile(0)),
            ("tryb gry", Wish::Profile(1)),
            ("leave work mode", Wish::Leave),
            ("koniec pracy", Wish::Leave),
        ]);
    }
    #[test]
    fn the_rest() {
        all(&[
            ("volume 40", Wish::Volume(40)),
            ("set the volume to 15%", Wish::Volume(15)),
            ("głośność 70", Wish::Volume(70)),
            ("brightness 60", Wish::Bright(60)),
            ("jasność 100", Wish::Bright(100)),
            ("dim everything else", Wish::Dim),
            ("przyciemnij resztę", Wish::Dim),
            ("draw on the screen", Wish::Draw),
            ("rysuj po ekranie", Wish::Draw),
            ("clean my keyboard", Wish::CleanKeys),
            ("wyczyść klawiaturę", Wish::CleanKeys),
            ("show desktop", Wish::Desktop),
            ("hide everything", Wish::Desktop),
            ("pokaż pulpit", Wish::Desktop),
        ]);
    }
    #[test]
    fn everything_else_is_only_searched_for() {
        for q in [
            "",
            "quiet",
            "work",
            "steam",
            "photoshop",
            "game",
            "a",
            "until",
            "the quiet place",
            "volume",
            "volume 900",
            "how to convert miles",
            "convert 5 km to miles",
            "10 mb",
            "to do list",
            "word",
            "make",
            "photos",
            "zip",
            "make this",
            "move on",
            "sleep",
            "dim",
            "keyboard",
            "draw",
            "timer",
            "desktop",
            "end",
            "stop",
            "visual studio code",
            "cisza",
            "praca",
            "do",
            "nie",
            "quiet until 99",
            "remind me",
        ] {
            assert_eq!(at(q, 14, 10), None, "{q}");
        }
    }
}
