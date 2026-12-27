//! What typing in Start finds.
use crate::notes::Jot;
use crate::state::*;
use crate::ui::g;
use crate::views::start::ROWS;
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::removal::Remove;
use rancor_core::snap::Mode;
use rancor_core::{calc, convert, quickadd, search};

/// The score of searching the web, below everything on this computer.
const WEB: i32 = 40;

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = more(st, id);
    h
}
/// Everything besides opening it. An open app comes forward when chosen, so another window has to be asked for.
fn more(st: &State, id: &str) -> Vec<(char, &'static str, Act)> {
    let mut v = vec![];
    if st.tasks.iter().any(|t| t.id == id && !t.windows.is_empty()) {
        v.push((g::NEW_WINDOW, tr("New window"), Act::NewWindow(id.into())));
    }
    v.extend(with_app(st, id).concat());
    v
}
/// How the Enter key is written.
pub use crate::ui::ENTER;
/// The keys that do one of the actions of a result.
pub fn keys(glyph: char, act: &Act) -> &'static [&'static str] {
    match act {
        Act::Admin(_) | Act::Run(_, true) => &["Ctrl", "Shift", ENTER],
        Act::NewWindow(_) => &["Shift", ENTER],
        Act::Copy(_) => &["Ctrl", "Shift", "C"],
        _ if glyph == g::FOLDER => &["Ctrl", ENTER],
        _ => &[],
    }
}
/// What these keys do with a result; `key` is what is held together with Ctrl and Shift.
pub fn by_keys(h: &Hit, ctrl: bool, shift: bool, key: &str) -> Option<Act> {
    let held: Vec<&str> = [(ctrl, "Ctrl"), (shift, "Shift"), (true, key)].iter().filter(|k| k.0).map(|k| k.1).collect();
    h.more.iter().find(|m| keys(m.0, &m.2) == held).map(|m| m.2.clone())
}
/// What choosing a result does, in a word.
pub fn verb(h: &Hit) -> &'static str {
    match h.act {
        Act::Copy(_) => tr("Copy"),
        Act::Timer(_) | Act::Awake(Some(_)) => tr("Start"),
        Act::Paste(_) => tr("Paste"),
        Act::Run(..) => tr("Open"),
        Act::Session(_) | Act::Layout(_) | Act::Eject(_) | Act::Focus | Act::ColorPicker | Act::Film | Act::Deafen | Act::Awake(None) | Act::Set(_) | Act::Float(_) | Act::Snap(_) => tr("Run"),
        _ => tr("Open"),
    }
}
/// A folder the way people think of it: from their own folder on, without the drive. The middle of a long way there is left
/// out, because the end of it tells more.
fn folder(dir: &str, home: &str) -> String {
    let Some(rest) = dir.strip_prefix(home).filter(|r| !home.is_empty() && r.starts_with('\\')) else { return dir.into() };
    let parts: Vec<&str> = rest[1..].split('\\').collect();
    match parts[..] {
        [first, .., a, b] if parts.len() > 4 => [first, "…", a, b].join(" › "),
        _ => parts.join(" › "),
    }
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let all: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(more(st, id)) } else { None }).collect();
    for (h, new) in st.results.iter_mut().zip(all) {
        h.more = new.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &rancor_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = folder(&dir, &std::env::var("USERPROFILE").unwrap_or_default());
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

/// A line to be started as it is.
fn line(q: &str, sub: &str, score: i32) -> Hit {
    let place = rancor_core::run::is_place(q);
    let mut h = hit(q, sub, IconRef::Glyph(if place { g::FOLDER } else { g::PROMPT }), tr("Run"), Act::Run(q.into(), false), score);
    if !place {
        h.more = vec![(g::SHIELD, tr("Run as administrator"), Act::Run(q.into(), true))];
    }
    h.more.push((g::COPY, tr("Copy"), Act::Copy(q.into())));
    h
}
/// What to show while somebody types something to be started: that, and what was started before.
pub fn runs(_: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    let mut v = vec![];
    if !q.is_empty() {
        let first = q.split(' ').next().unwrap_or(q);
        v.push(line(q, &rancor_platform::runs::program(first).unwrap_or_default(), 1000));
    }
    let low = q.to_lowercase();
    let old = rancor_platform::runs::recent().into_iter().filter(|l| l.to_lowercase().starts_with(&low) && !l.eq_ignore_ascii_case(q));
    v.extend(old.take(ROWS).enumerate().map(|(i, l)| line(&l, tr("Started before"), 50 - i as i32)));
    v
}
/// A program somebody knows by the name of its file, or a place.
fn typed(st: &State, q: &str) -> Option<Hit> {
    use rancor_platform::runs;
    if rancor_core::run::is_place(q) {
        return Some(line(q, tr("Open"), 985));
    }
    let (first, rest) = q.split_once(' ').unwrap_or((q, ""));
    // With words after it, it is rather a question.
    let told = rest.is_empty() || rest.starts_with(['-', '/']) || first.ends_with(".exe");
    let path = (first.len() > 2 && told).then(|| runs::program(first)).flatten()?;
    let known = st.apps.iter().any(|a| a.target.eq_ignore_ascii_case(&path) || a.name.eq_ignore_ascii_case(first));
    let main = runs::windowed(&path) || ["cmd", "powershell", "pwsh", "wsl"].contains(&first);
    (!known).then(|| line(q, &path, if main { 90 } else { WEB - 2 }))
}

/// The files somebody means by "this": those that are chosen in Explorer, or that were copied last.
fn these(st: &State) -> Vec<String> {
    if !st.picked.is_empty() {
        return st.picked.clone();
    }
    let last = st.stash.items.iter().find(|i| matches!(i.kind, rancor_core::stash::StashKind::Files(_)));
    match last.filter(|i| rancor_platform::util::now() - i.at < 30 * 60).map(|i| &i.kind) {
        Some(rancor_core::stash::StashKind::Files(v)) => v.clone(),
        _ => vec![],
    }
}
/// Something that was asked for in words. It says what was understood, so nothing happens that nobody meant.
pub fn plain(st: &State, q: &str) -> Option<Hit> {
    use crate::craft::{self, Craft};
    use crate::ring::{called, tr_name, Do};
    use rancor_core::media;
    use rancor_core::plain::{understand, Kind, Place, Wish};
    use rancor_platform::folder::{known, Known, Make};
    let all = &st.cfg.profiles.all;
    let names: Vec<_> = all.iter().filter(|_| st.cfg.profiles.on).map(|p| (p.name.as_str(), p.kind)).collect();
    let wish = understand(q, rancor_core::date::minutes(st.now), &names)?;
    let long = |m: i64| rancor_core::date::exact(m * 60);
    let clock = |m: i64| st.clock(rancor_core::date::minutes(st.now + m * 60));
    let with = |glyph: char, says: String, d: Do| {
        let files = these(st);
        if files.is_empty() {
            return hit(&says, tr("Copy or select the files in Explorer first"), IconRef::Glyph(glyph), tr("Command"), Act::None, 980);
        }
        hit(&says, &called(&files), IconRef::Glyph(glyph), tr("Command"), Act::With(d, files), 980)
    };
    let to = |p: Place| match p {
        Place::Desktop => (tr("Desktop"), known(Known::Desktop)),
        Place::Documents => (tr("Documents"), known(Known::Documents)),
        Place::Downloads => (tr("Downloads"), known(Known::Downloads)),
        Place::Pictures => (tr("Pictures"), known(Known::Pictures)),
    };
    let command = |glyph: char, says: &str, sub: &str, act: Act| hit(says, sub, IconRef::Glyph(glyph), tr("Command"), act, 980);
    Some(match wish {
        Wish::Quiet(Some(m)) => command(g::MOON, &tr("Quiet until {}").replace("{}", &clock(m)), &long(m), Act::QuietFor(m * 60)),
        Wish::Quiet(None) if st.cfg.alerts.do_not_disturb => return None,
        Wish::Quiet(None) => command(g::MOON, tr("Do not disturb"), "", Act::Quiet),
        Wish::Loud if st.cfg.alerts.do_not_disturb || st.hush.is_some() => command(g::BELL, tr("Notifications may interrupt again"), "", Act::Quiet),
        Wish::Loud => return None,
        Wish::Awake(Some(m)) => command(g::CUP, &tr("Stay awake until {}").replace("{}", &clock(m)), &long(m), Act::Awake(Some(m * 60))),
        Wish::Awake(None) => command(g::CUP, tr("Stay awake"), "", Act::Awake(Some(i64::MAX))),
        Wish::Sleepy => command(g::CUP, tr("Let the computer sleep"), "", Act::Awake(None)),
        Wish::Timer(s) => command(g::TIMER, &format!("{} {}", tr("Timer"), rancor_core::date::exact(s)), "", Act::Timer(s)),
        Wish::Below(n) => with(
            g::SMALLER,
            tr("Make smaller than {}").replace("{}", &size_name(n)),
            Do::Craft(craft::typed(craft::Ask::Size, &format!("{}kb", n / 1000), &these(st)).unwrap_or(Craft::Make(Make::Below(n)))),
        ),
        Wish::Within(n) => with(g::SMALLER, tr("No side longer than {}").replace("{}", &format!("{n} px")), Do::Craft(Craft::Make(Make::Within(n)))),
        Wish::Into(k) => {
            let film = |k| Craft::Film(craft::Reel::To(k));
            let (name, c) = match k {
                Kind::Jpeg => ("JPEG", Craft::Make(Make::Jpeg)),
                Kind::Png => ("PNG", Craft::Make(Make::Png)),
                Kind::Heic => ("HEIC", Craft::Make(Make::Heic)),
                Kind::Pdf => ("PDF", Craft::Make(Make::Pdf)),
                Kind::Webp => ("WebP", Craft::Make(Make::Webp)),
                Kind::Gif => ("GIF", film(media::Kind::Gif)),
                Kind::Mp4 => ("MP4", film(media::Kind::Mp4)),
                Kind::Mp3 => ("MP3", film(media::Kind::Mp3)),
                Kind::Wav => ("WAV", film(media::Kind::Wav)),
                Kind::Flac => ("FLAC", film(media::Kind::Flac)),
                Kind::Sound => (tr("Only the sound"), film(media::Kind::M4a)),
            };
            with(g::PICTURE, tr("Convert to {}").replace("{}", name), Do::Craft(c))
        }
        Wish::Join => {
            let files = these(st);
            let paper = files.iter().any(|f| f.to_lowercase().ends_with(".pdf"));
            with(g::LINK, tr("Put together").into(), Do::Craft(if paper { Craft::Paper(craft::Page::Merge) } else { Craft::Join }))
        }
        Wish::Cutout => with(g::CUTOUT, tr("Cut out").into(), Do::Craft(Craft::Make(Make::Cutout))),
        Wish::Safe => with(g::SHIELD, tr("Safe to share").into(), Do::Craft(Craft::Safe)),
        Wish::Zip => with('\u{F012}', tr("Zip").into(), Do::Zip),
        Wish::Unzip => with(g::OPEN, tr("Unpack").into(), Do::Unzip),
        Wish::Rename => with(g::EDIT, tr("Rename").into(), Do::Rename),
        Wish::Move(p) => {
            let (name, dir) = to(p);
            with(g::FOLDER, tr("Move to {}").replace("{}", name), Do::Move(dir?))
        }
        Wish::Copy(p) => {
            let (name, dir) = to(p);
            with(g::COPY, tr("Copy to {}").replace("{}", name), Do::Copy(dir?))
        }
        Wish::Profile(n) => {
            let p = all.get(n)?;
            if st.profile.as_ref().is_some_and(|w| w.1 == p.name) {
                return None;
            }
            command(crate::profile::glyph(p.kind), &format!("{}: {}", tr("Profile"), tr_name(&p.name)), tr("Everything ready for it"), Act::Profile(p.name.clone()))
        }
        Wish::Leave => {
            let (k, name) = st.profile.as_ref()?;
            command(crate::profile::glyph(*k), &format!("{}: {}", tr("Leave the profile"), tr_name(name)), tr("Everything goes back to how it was"), Act::Profile(name.clone()))
        }
        Wish::Volume(n) => command(g::SPEAKER, &format!("{} {n}%", tr("Volume")), "", Act::Loud(n)),
        Wish::Bright(n) => command(g::SUN, &format!("{} {n}%", tr("Brightness")), "", Act::Bright(n)),
        Wish::Dim => command(g::NIGHT, tr("Dim the rest"), tr("Everything but the window in front"), Act::Dim),
        Wish::Draw => command(g::EDIT, tr("Draw on the screen"), "", Act::Sketch),
        Wish::CleanKeys => command(g::KEYBOARD, tr("Clean the keyboard"), tr("The keys rest for two minutes"), Act::Clean),
        Wish::Desktop => command(g::SCREEN, tr("Show the desktop"), "", Act::Desktop),
    })
}
fn size_name(n: u64) -> String {
    let (v, unit) = if n >= 1_000_000 { (n as f64 / 1e6, "MB") } else { (n as f64 / 1e3, "KB") };
    format!("{} {unit}", (v * 10.0).round() / 10.0)
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q) {
        let s = calc::local(&calc::show(x));
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    if let Some(a) = convert::convert(q, st.rates.as_ref()).filter(|_| v.is_empty()) {
        let s = calc::local(&a.text);
        v.push(hit(&s, &calc::local(&a.sub), IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace('\u{202f}', "")), 1000));
    } else if !st.cfg.search.rates && convert::about_money(q) {
        v.push(hit(tr("Convert currencies"), tr("Turn this on in the settings"), IconRef::Glyph(g::CALC), tr("Settings"), Act::Open(What::Settings(Page::Search)), 930));
    }
    if let Some((n, day, asked)) = convert::days(q, rancor_core::date::Date::of(st.now)) {
        let (date, n) = (format!("{} {}", rancor_core::i18n::long_date(day), day.y), rancor_core::i18n::plural(n.unsigned_abs(), "day", "days", ["dzień", "dni", "dni"]));
        let (a, b) = if asked { (date, n) } else { (n, date) };
        v.push(hit(&a, &b, IconRef::Glyph(g::CALENDAR), tr("Result"), Act::Copy(a.clone()), 1000));
    }
    if let Some((n, rest)) = st.addon_asked(q) {
        let (glyph, name) = crate::addons::face(n);
        let icon = || IconRef::Glyph(glyph);
        match st.addons.found.as_ref().filter(|f| f.0 == n && f.1 == rest) {
            Some((_, _, all)) if !all.is_empty() => v.extend(all.iter().enumerate().map(|(i, f)| {
                let a = f.open.clone().map(Act::Url).or(f.copy.clone().map(Act::Copy)).unwrap_or(Act::None);
                hit(&f.title, &f.detail, icon(), name, a, 1100 - i as i32)
            })),
            Some(_) => v.push(hit(tr("Nothing found"), st.addons.wrong.get(&n).map_or("", |e| e.as_str()), icon(), name, Act::None, 1100)),
            None => v.push(hit(st.addon(n).and_then(|c| c.search.as_ref()).map_or("", |s| s.title.as_str()), tr("One moment…"), icon(), name, Act::None, 1100)),
        }
    }
    v.extend(typed(st, q));
    v.extend(plain(st, q));
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && ["awake", "czuwaj"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{}: {}", tr("Stay awake"), rancor_core::date::exact(s)), "", IconRef::Glyph(g::CUP), tr("Command"), Act::Awake(Some(s)), 990));
        }
    }
    if words.len() > 1 && ["timer", "minutnik"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{} {}", tr("Timer"), rancor_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
        }
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    use crate::files::Which;
    let app = |w, with: &str| Act::Own(w, with.into());
    let commands: [(&'static str, char, Act); 47] = [
        ("App centre", g::DOWNLOAD, app(Which::Store, "")),
        ("New event", g::CALENDAR, app(Which::Calendar, "new")),
        ("New text", g::TEXT, app(Which::Text, "")),
        ("Record a voice memo", g::MIC, app(Which::Voice, "record")),
        ("Take a picture with the camera", g::CAMERA, app(Which::Camera, "photo")),
        ("Make a film with the camera", g::VIDEO, app(Which::Camera, "film")),
        ("Alarms", g::BELL, app(Which::Clock, "alarms")),
        ("Stopwatch", g::TIMER, app(Which::Clock, "stopwatch")),
        ("Calculator", g::CALC, app(Which::Sums, "")),
        ("Terminal", g::PROMPT, app(Which::Terminal, "")),
        ("Player", g::PLAY, app(Which::Player, "")),
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Snap(Mode::Area)),
        ("Float in a corner", g::FLOAT, Act::Float(None)),
        (if st.film.is_some() { "Stop the recording" } else { "Record the screen" }, g::VIDEO, Act::Film),
        ("Keep the last 30 seconds", g::VIDEO, Act::Replay),
        ("Click with the keyboard", g::KEYBOARD, Act::Letters),
        (if st.awake.is_some() { "Let the computer sleep" } else { "Stay awake" }, g::CUP, Act::Awake(if st.awake.is_some() { None } else { Some(i64::MAX) })),
        (if st.sound.deaf == Some(true) { "Turn the microphone on" } else { "Turn the microphone off" }, g::MIC, Act::Deafen),
        ("Do not disturb", g::MOON, Act::Set(std::rc::Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        (if st.pal.dark { "Light look" } else { "Dark look" }, g::BRUSH, {
            let to = if st.pal.dark { rancor_core::config::Theme::Light } else { rancor_core::config::Theme::Dark };
            Act::Set(std::rc::Rc::new(move |c| c.look.theme = to))
        }),
        ("Ring", g::MORE, Act::Ring),
        ("Profiles", g::PERSON, Act::Open(What::Profile)),
        ("Tidy JSON", g::CODE, Act::Tidy),
        ("Draw on the screen", g::EDIT, Act::Sketch),
        ("Board", g::BOARD, Act::Board),
        ("Shelf", g::SHELF, Act::Basket),
        ("Dim the rest", g::DIM, Act::Dim),
        ("Clean the keyboard", g::KEYBOARD, Act::Clean),
        ("Scrolling screenshot", g::LONG, Act::Snap(Mode::Long)),
        ("Copy text from the screen", g::TEXT, Act::Snap(Mode::Text)),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Notes", g::EDIT, Act::Open(What::Notes(0))),
        ("Emoji and signs", g::SMILE, Act::Open(What::Emoji)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Activity Monitor", g::SPEED, Act::Open(What::Activity)),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
        ("Uninstall programs", g::DELETE, Act::Open(What::Settings(Page::Apps))),
        ("Save the settings to a file", g::SAVE, Act::Backup(true)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() || matches!(act, Act::Deafen) && st.sound.deaf.is_none() || matches!(act, Act::Replay) && !st.replay {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), rancor_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    for d in &st.sticks {
        let name = tr("Eject {}").replace("{}", &crate::more::called(d.letter, &d.label));
        if let Some(s) = search::score(q, &name) {
            v.push(hit(&name, "", IconRef::Glyph(g::EJECT), tr("Command"), Act::Eject(d.letter), s));
        }
    }
    for (n, l) in st.layouts.iter().enumerate() {
        if let Some(s) = search::score(q, &l.name).max(search::score(q, tr("Layout")).map(|s| s - 20)) {
            v.push(hit(&l.name, tr("Window layout"), IconRef::Glyph(g::HALF[0]), tr("Command"), Act::Layout(n), s - 25));
        }
    }
    for p in Page::ALL {
        let (glyph, name) = crate::views::settings::page(p);
        if let Some(s) = search::score(q, name) {
            v.push(hit(name, tr("Rancor settings"), IconRef::Glyph(glyph), tr("Settings"), Act::Open(What::Settings(p)), s - 40));
        }
    }
    if let Some(t) = [tr("note"), "note"].iter().find_map(|w| q.get(..w.len()).filter(|s| s.eq_ignore_ascii_case(w)).and(q.get(w.len()..)?.strip_prefix(' '))) {
        if !t.trim().is_empty() {
            v.push(hit(t.trim(), tr("Write it down as a note"), IconRef::Glyph(g::EDIT), tr("Note"), Act::Jot(Jot::Add(t.trim().into())), 160));
        }
    }
    if q.chars().count() >= 3 {
        for n in st.jots.list(q).into_iter().filter_map(|i| st.jots.get(i)).filter(|n| !n.empty()).take(3) {
            let title: String = n.title().chars().take(90).collect();
            v.push(hit(&title, tr("Note"), IconRef::Glyph(g::EDIT), tr("Note"), Act::Open(What::Notes(n.id)), 58));
        }
        for i in st.stash.find(q, rancor_core::stash::Sort::Texts).into_iter().filter_map(|i| st.stash.get(i)).take(2) {
            let line: String = i.line().chars().take(90).collect();
            let mut h = hit(&line, tr("Copied before"), IconRef::Glyph(g::STASH), tr("Clipboard"), Act::Paste(i.id), 45);
            if let Some(u) = i.link() {
                h.more = vec![(g::GLOBE, tr("Open in the browser"), Act::Url(u.into()))];
            }
            v.push(h);
        }
    }
    for (i, n) in rancor_core::help::find(q).into_iter().filter(|_| q.chars().count() > 3).take(3) {
        // A question of several words is rather for the help than one word is.
        let s = n + if q.contains(' ') { 420 } else { 150 };
        v.push(hit(rancor_core::help::topics()[i].title, tr("Help"), IconRef::Glyph(g::HELP), tr("Help"), Act::Topic(i), s));
    }
    for (name, page) in crate::views::windows::EVERY.iter().flat_map(|g| g.1) {
        let url = format!("ms-settings:{page}");
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)).filter(|_| !PAGES.iter().any(|p| p.1 == url)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(g::SETTINGS), tr("Settings"), Act::Url(url), s - 50));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &format!("{} · {}", tr("Open window"), st.app_name(&id)), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    // Somebody who writes a whole question may mean it.
    let (asks, clear) = (q.trim_start_matches('?').trim(), q.starts_with('?') || q.ends_with('?'));
    if clear && asks.len() > 1 || words.len() > 1 {
        if let Some(m) = crate::files::chat::ready() {
            v.push(hit(
                &format!("{} “{asks}”", tr("Ask the assistant")),
                &m.name(),
                IconRef::Glyph(g::CHAT),
                tr("Assistant"),
                app(Which::Chat, &format!("ask {asks}")),
                if clear { 960 } else { WEB + 1 },
            ));
        }
    }
    let e = st.cfg.search.engine;
    v.push(hit(&format!("{} “{q}”", tr("Search the web for")), e.name(), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), WEB));
    sort(&mut v);
    v
}
pub fn sort(v: &mut Vec<Hit>) {
    v.order_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    // However much there is, the web stays within reach.
    if let Some(i) = v.iter().position(|h| h.score == WEB).filter(|i| *i >= ROWS) {
        let web = v.remove(i);
        v.insert(ROWS - 1, web);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = rancor_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, stark: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| rancor_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "Search the web for “how tall is the eiffel tower”");
        assert!(results(&st, "  ").is_empty());
        assert_eq!(first("10 km in miles"), "6.2137 mi");
        assert_eq!(first("50 usd to eur"), "Convert currencies");
        assert_eq!(first("awake 2h"), "Stay awake: 2h 0m");
        assert_eq!(first("microph"), "Microphone");
        assert_eq!(first("microphz"), "Search the web for “microphz”");
    }
    #[test]
    fn notes_are_found_and_written() {
        let mut st = state();
        let h = &results(&st, "note buy milk")[0];
        assert!(h.title == "buy milk" && matches!(&h.act, Act::Jot(Jot::Add(t)) if t == "buy milk"));
        let id = st.jots.add("Trip to the lake\nRent bikes", 5);
        assert!(results(&st, "bikes").iter().any(|h| matches!(h.act, Act::Open(What::Notes(n)) if n == id) && h.title == "Trip to the lake"));
        // Half a letter is no reason to fall over.
        results(&st, "notż x");
    }
    #[test]
    fn places_and_programs_can_be_typed() {
        let st = state();
        assert!(matches!(&results(&st, r"C:\Windows")[0].act, Act::Run(l, false) if l == r"C:\Windows"));
        assert!(results(&st, "cmd").iter().any(|h| matches!(&h.act, Act::Run(l, false) if l == "cmd")));
        // With admin rights by the same keys as everywhere.
        let h = &runs(&st, "cmd /k dir")[0];
        assert!(matches!(by_keys(h, true, true, ENTER), Some(Act::Run(l, true)) if l == "cmd /k dir"));
        // A question stays a question.
        assert!(!results(&st, "cmd or powershell").iter().any(|h| matches!(h.act, Act::Run(..))));
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    #[test]
    fn the_keys_shown_are_the_keys_that_work() {
        let mut st = state();
        st.apps[0].target = r"C:\Notes\n.exe".into();
        let h = app_hit(&st, "notepad", 0);
        assert!(matches!(by_keys(&h, true, true, ENTER), Some(Act::Admin(_))));
        assert!(matches!(by_keys(&h, true, false, ENTER), Some(Act::Reveal(_))));
        // Not open, so there is no other window to ask for.
        assert!(by_keys(&h, false, true, ENTER).is_none() && by_keys(&h, false, false, ENTER).is_none());
        let f = file_hit(&rancor_platform::files::Hit { name: "a.txt".into(), path: r"D:\a.txt".into(), folder: false });
        assert!(matches!(by_keys(&f, true, true, "C"), Some(Act::Copy(_))) && matches!(by_keys(&f, true, false, ENTER), Some(Act::Reveal(_))));
    }
    #[test]
    fn files_do_not_push_the_web_out() {
        let st = state();
        let mut v = results(&st, "zzzz");
        v.extend((0..9).map(|i| file_hit(&rancor_platform::files::Hit { name: format!("zzzz{i}"), path: format!(r"D:\zzzz{i}"), folder: false })));
        sort(&mut v);
        assert_eq!((v.len(), v[ROWS - 1].score), (10, WEB));
    }
    #[test]
    fn folders_start_at_home() {
        let home = r"C:\Users\Ann";
        assert_eq!(folder(r"C:\Users\Ann\Documents\Work", home), "Documents › Work");
        assert_eq!(folder(r"C:\Users\Anna\Documents", home), r"C:\Users\Anna\Documents");
        assert_eq!(folder(r"C:\Users\Ann\a\b\c\d\e", home), "a › … › d › e");
        assert_eq!(folder(home, home), home);
        assert_eq!(folder(r"D:\x", ""), r"D:\x");
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    // Only the word itself: `push_str("` ends the same way.
                    let own = s.split("tr(\"").collect::<Vec<_>>();
                    out.extend(own.windows(2).filter(|w| !w[0].ends_with(|c: char| c.is_alphanumeric() || c == '_')).filter_map(|w| Some(w[1][..w[1].find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        for (group, pages) in crate::views::windows::EVERY {
            all.push(group.to_string());
            all.extend(pages.iter().map(|p| p.0.to_string()));
        }
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !rancor_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
}
