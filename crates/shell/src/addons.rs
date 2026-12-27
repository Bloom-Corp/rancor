//! What others have written for Rancor. Each script runs in a process of its own that Windows keeps from everything
//! (see `rancor_platform::cage`). It starts when something of it is to be seen or used, and ends soon after. What it
//! wants from outside it has to ask for, and it only gets what its card says and the user has agreed to.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::*;
use crate::ui::g;
use crate::views::topic;
use rancor_core::addon::{self, Bad, Board, Card, Found, Kept, Name, Needs, View};
use rancor_core::config::Piece;
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::ring::Tool;
use rancor_core::store;
use rancor_platform::cage::{self, Cage};
use rancor_platform::{clipboard, util, web};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const CAGE: &str = "Rancor.AddOns";
/// How long one may think, how long it stays when there is nothing to do, and the longest line it may say.
const THINKS: Duration = Duration::from_secs(25);
const RESTS: Duration = Duration::from_secs(15);
const LINE: u64 = 4 << 20;

/// What can be pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Ad {
    /// Ask for the file; show what is in this one.
    Choose,
    Look(String),
    /// Yes, and no, to what the card says.
    Agree,
    Leave,
    Turn(Name),
    Remove(Name),
    /// Its script, in the text program.
    Edit(Name),
    /// A new one to begin with.
    Begin,
    /// A button of its widget.
    Press(Name, String),
    Ring(Name, Vec<String>),
    Refresh(Name),
}
/// For what it was asked.
#[derive(Clone, Debug, PartialEq)]
enum Want {
    Widget,
    Press,
    Ring,
    Search(String),
}
/// What comes out of the process.
pub enum Came {
    Done(u64, Result<Value, String>),
    /// It wants something only the main thread has: what, and where the answer goes.
    Asks(u64, Value, Say),
    Log(String),
    Broken(String),
    Over,
}
/// The line in, for everybody who has something to say to it.
pub type Say = Arc<Mutex<File>>;
fn tell(to: &Say, v: Value) {
    let _ = writeln!(to.lock().unwrap(), "{v}");
}
fn answer(to: &Say, n: u64, r: Result<Value, String>) {
    tell(
        to,
        match r {
            Ok(v) => json!({ "answer": n, "value": v }),
            Err(e) => json!({ "answer": n, "error": e }),
        },
    );
}

struct Live {
    /// Which start this is: an old one may still have something to say.
    run: u32,
    say: Say,
    _cage: Cage,
    waits: HashMap<u64, (Want, Instant)>,
    next: u64,
    /// The user has pressed something of it just now.
    hand: Option<Instant>,
    rest: Instant,
}
#[derive(Default)]
pub struct Runs {
    live: HashMap<Name, Live>,
    count: u32,
    /// When a widget was asked last.
    asked: HashMap<Name, Instant>,
}

/// For the views.
#[derive(Default)]
pub struct Shelf {
    /// Those there are, by name, with their cards.
    pub all: Vec<(Name, Card)>,
    /// Files that are none, and why.
    pub bad: Vec<(String, Bad)>,
    pub views: HashMap<Name, View>,
    pub wrong: HashMap<Name, String>,
    /// What one of them has found for these words.
    pub found: Option<(Name, String, Vec<Found>)>,
    /// The user reads this card right now: the card and the script.
    pub asks: Option<(Card, String)>,
}
impl Shelf {
    pub fn card(&self, n: Name) -> Option<&Card> {
        self.all.iter().find(|a| a.0 == n).map(|a| &a.1)
    }
}
impl State {
    /// It is there, switched on, and wants no more than was agreed to.
    pub fn addon(&self, n: Name) -> Option<&Card> {
        let k = self.cfg.addons.get(n.id()).filter(|k| k.on)?;
        self.addons.card(n).filter(|c| c.needs.within(&k.may))
    }
    /// The one whose word this search begins with, and what comes after that.
    pub fn addon_asked<'a>(&self, q: &'a str) -> Option<(Name, &'a str)> {
        let (word, rest) = q.trim_start().split_once(' ')?;
        let word = word.to_lowercase();
        self.addons.all.iter().find(|a| a.1.search.as_ref().is_some_and(|s| s.word == word) && self.addon(a.0).is_some()).map(|a| (a.0, rest.trim())).filter(|a| !a.1.is_empty())
    }
    /// Is there something to show for this widget?
    pub fn there(&self, p: Piece) -> bool {
        match p {
            Piece::AddOn(n) => self.addon(n).is_some_and(|c| c.widget.is_some()),
            _ => true,
        }
    }
    /// All widgets, with those of add-ons.
    pub fn pieces(&self) -> Vec<Piece> {
        Piece::ALL.into_iter().chain(self.addons.all.iter().map(|a| Piece::AddOn(a.0)).filter(|p| self.there(*p))).collect()
    }
}

/// Names and signs of them, for all who only have the number. They stay for as long as the program runs, so a name is
/// only kept again when it is another one.
static FACES: Mutex<BTreeMap<Name, (char, &'static str, &'static str)>> = Mutex::new(BTreeMap::new());
fn learn(n: Name, c: &Card) {
    let ring = c.ring.as_ref().map_or(c.name.as_str(), |r| r.title.as_str());
    let mut m = FACES.lock().unwrap();
    if m.get(&n).is_none_or(|f| f.1 != c.name || f.2 != ring || f.0 != glyph(&c.glyph)) {
        m.insert(n, (glyph(&c.glyph), c.name.clone().leak(), String::from(ring).leak()));
    }
}
pub fn face(n: Name) -> (char, &'static str) {
    FACES.lock().unwrap().get(&n).map_or((g::APPS, n.id()), |f| (f.0, f.1))
}
pub fn ring_face(n: Name) -> (char, &'static str) {
    FACES.lock().unwrap().get(&n).map_or((g::APPS, n.id()), |f| (f.0, f.2))
}
/// Signs by name, so that a card does not need numbers of a font.
pub const GLYPHS: [(&str, char); 40] = [
    ("star", '\u{E734}'),
    ("heart", '\u{EB51}'),
    ("globe", g::GLOBE),
    ("sun", g::SUN),
    ("moon", g::MOON),
    ("cloud", '\u{E753}'),
    ("clock", g::CLOCK),
    ("timer", g::TIMER),
    ("calendar", g::CALENDAR),
    ("bell", g::BELL),
    ("music", '\u{E8D6}'),
    ("play", g::PLAY),
    ("camera", g::CAMERA),
    ("picture", g::PICTURE),
    ("mic", g::MIC),
    ("text", g::TEXT),
    ("edit", g::EDIT),
    ("note", g::STASH),
    ("todo", g::TODO),
    ("check", g::CHECK),
    ("link", g::LINK),
    ("send", g::SEND),
    ("chat", g::CHAT),
    ("person", g::PERSON),
    ("phone", g::PHONE),
    ("home", g::HOME),
    ("place", g::PLACE),
    ("money", '\u{EAFD}'),
    ("chart", '\u{E9D9}'),
    ("calc", g::CALC),
    ("code", g::CODE),
    ("bolt", g::BOLT),
    ("cup", g::CUP),
    ("leaf", g::LEAF),
    ("key", g::KEY),
    ("lock", g::LOCK),
    ("folder", g::FOLDER),
    ("file", g::FILE),
    ("search", g::SEARCH),
    ("translate", g::TRANSLATE),
];
pub fn glyph(name: &str) -> char {
    GLYPHS.iter().find(|x| x.0 == name).map_or(g::APPS, |x| x.1)
}

pub fn dir() -> PathBuf {
    util::data_dir().join("addons")
}
fn script(n: Name) -> PathBuf {
    dir().join(format!("{}.{}", n.id(), addon::EXT))
}
fn kept(n: Name) -> PathBuf {
    dir().join(format!("{}.json", n.id()))
}
fn read(p: &std::path::Path) -> Result<(Card, String), Bad> {
    if p.metadata().is_ok_and(|m| m.len() as usize > addon::LONGEST) {
        return Err(Bad::Long);
    }
    let t = std::fs::read_to_string(p).map_err(|_| Bad::Card)?;
    Ok((Card::read(&t)?, t))
}
pub fn why(b: Bad) -> &'static str {
    match b {
        Bad::NoCard => tr("There is no card at its top, so it is no add-on"),
        Bad::Card => tr("Its card cannot be read, or something is missing in it"),
        Bad::Web => tr("It wants to talk to something that is never allowed"),
        Bad::Long => tr("It is too long"),
    }
}
/// What it may do once it is added, in words. Nothing: it can only think and show something.
pub fn wants(c: &Card) -> Vec<(char, String)> {
    let (n, mut v) = (&c.needs, vec![]);
    if c.ring.as_ref().is_some_and(|r| r.files) {
        v.push((g::FILE, tr("Reads the files you drop on it, and no others").into()));
    }
    if !n.web.is_empty() {
        v.push((g::GLOBE, format!("{}: {}", tr("Talks to"), n.web.join(", "))));
    }
    match n.clipboard {
        Board::No => {}
        Board::Write => v.push((g::COPY, tr("Puts something on the clipboard when you use it").into())),
        Board::Read => v.push((g::PASTE, tr("Sees what is on the clipboard when you use it, and can change it").into())),
    }
    if n.open {
        v.push((g::OPEN, tr("Opens pages in the browser when you use it").into()));
    }
    if n.tell {
        v.push((g::BELL, tr("Shows you messages").into()));
    }
    v
}

/// Ask the net for it. Only sealed, only where it was agreed to, also when a server sends it on.
fn fetch(may: &Needs, v: &Value) -> Result<Value, String> {
    let mut url = v["url"].as_str().unwrap_or("").to_string();
    let method = v["method"].as_str().unwrap_or("GET").to_uppercase();
    if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].contains(&method.as_str()) {
        return Err("no such method".into());
    }
    let mut heads: Vec<(String, String)> = vec![];
    for (k, x) in v["headers"].as_object().into_iter().flatten() {
        let x = x.as_str().unwrap_or("");
        let plain = !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !plain || x.len() > 8000 || x.chars().any(char::is_control) || ["host", "content-length", "transfer-encoding", "connection"].contains(&k.to_lowercase().as_str()) {
            return Err(format!("this header cannot be sent: {k}"));
        }
        heads.push((k.clone(), x.into()));
    }
    let body = match &v["body"] {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    };
    for _ in 0..4 {
        if !may.may(&url) {
            return Err(format!("not allowed: {url}. Only https, and only what the card names under needs.web"));
        }
        let h: Vec<(&str, &str)> = heads.iter().map(|h| (h.0.as_str(), h.1.as_str())).collect();
        let a = web::ask(&method, &url, &h, &body).map_err(|e| e.message())?;
        if (301..=308).contains(&a.code) && !a.to.is_empty() && (method == "GET" || method == "HEAD") {
            url = if a.to.starts_with('/') && !a.to.starts_with("//") { format!("https://{}{}", addon::host(&url).unwrap_or_default(), a.to) } else { a.to };
            continue;
        }
        if a.body.len() > addon::ANSWER {
            return Err("the answer is too long".into());
        }
        return Ok(json!({ "status": a.code, "text": a.body }));
    }
    Err("sent on too often".into())
}

/// Hear what it says until it has nothing more to say.
fn listen(n: Name, run: u32, may: Needs, out: File, say: Say, link: Link) {
    let mut out = BufReader::new(out);
    let send = |c| link.send(Msg::AddOn(n, run, c));
    let busy = Arc::new(AtomicU32::new(0));
    let (mut since, mut lines) = (Instant::now(), 0);
    let mut line = vec![];
    loop {
        line.clear();
        match (&mut out).take(LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            // More than anybody would read, or more often.
            Ok(k) if k as u64 == LINE => return send(Came::Broken("it says too much".into())),
            Ok(_) => {}
        }
        if since.elapsed() > Duration::from_secs(10) {
            (since, lines) = (Instant::now(), 0);
        }
        lines += 1;
        if lines > 3000 {
            return send(Came::Broken("it says too much".into()));
        }
        let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
        if let Some(d) = v["done"].as_u64() {
            send(Came::Done(
                d,
                match v["error"].as_str() {
                    Some(e) => Err(addon::line(e, 300)),
                    None => Ok(v["value"].clone()),
                },
            ));
        } else if let Some(q) = v["ask"].as_u64() {
            match v["what"].as_str().unwrap_or("") {
                "fetch" => {
                    if busy.fetch_add(1, Relaxed) >= 6 {
                        busy.fetch_sub(1, Relaxed);
                        answer(&say, q, Err("too many at once".into()));
                        continue;
                    }
                    let (say, may, busy) = (say.clone(), may.clone(), busy.clone());
                    util::thread("add-on", move || {
                        answer(&say, q, fetch(&may, &v));
                        busy.fetch_sub(1, Relaxed);
                    });
                }
                "get" => {
                    let all: BTreeMap<String, Value> = store::load(&kept(n));
                    answer(&say, q, Ok(all.get(v["name"].as_str().unwrap_or("")).cloned().unwrap_or_default()));
                }
                "set" => {
                    let mut all: BTreeMap<String, Value> = store::load(&kept(n));
                    let r = if addon::keep(&mut all, v["name"].as_str().unwrap_or(""), v["value"].clone()) {
                        store::save(&kept(n), &all).map(|_| Value::Null).map_err(|e| e.to_string())
                    } else {
                        Err("that is more than it may keep".into())
                    };
                    answer(&say, q, r);
                }
                _ => send(Came::Asks(q, v, say.clone())),
            }
        } else if let Some(e) = v["broken"].as_str() {
            return send(Came::Broken(addon::line(e, 300)));
        } else if let Some(l) = v["log"].as_str() {
            send(Came::Log(addon::line(l, 300)));
        }
    }
    send(Came::Over);
}

/// Names of files, and what is written in them if that is text.
fn files(v: &[String]) -> Value {
    let one = |p: &String| {
        let len = std::fs::metadata(p).map_or(0, |m| m.len());
        let text = (len <= 1 << 20).then(|| std::fs::read(p).ok()).flatten().and_then(|b| String::from_utf8(b).ok());
        json!({ "name": crate::ring::name(p), "size": len, "text": text })
    };
    json!({ "files": v.iter().take(20).filter(|p| std::path::Path::new(p).is_file()).map(one).collect::<Vec<_>>() })
}

impl App {
    /// See which there are.
    pub fn read_addons(&mut self) {
        let s = &mut self.st.addons;
        (s.all, s.bad) = Default::default();
        for f in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_none_or(|e| e != addon::EXT) {
                continue;
            }
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            match read(&p) {
                // The name of the file is what the settings know it by.
                Ok((c, _)) if c.id == stem => {
                    let n = Name::of(&c.id);
                    learn(n, &c);
                    s.all.push((n, c));
                }
                Ok(_) => s.bad.push((stem, Bad::Card)),
                Err(b) => s.bad.push((stem, b)),
            }
        }
        s.all.order_key(|a| a.1.name.to_lowercase());
        self.dirty |= topic::ALL;
        self.after(Tick::AddOns, 200);
    }
    /// Those on the desktop or in the open Notification Centre that can be seen.
    fn seen_addons(&self) -> Vec<Name> {
        let name = |p: &Piece| if let Piece::AddOn(n) = p { Some(*n) } else { None };
        let mut v: Vec<Name> = vec![];
        if self.visible && !self.game {
            v.extend(self.st.cfg.desktop.widgets.iter().filter_map(|w| name(&w.piece)));
        }
        if self.panel() == Some(&What::Centre) {
            v.extend(self.st.cfg.centre.widgets.iter().filter_map(name));
        }
        v.retain(|n| self.st.there(Piece::AddOn(*n)));
        v.order();
        v.dedup();
        v
    }
    /// Ask those whose time has come, end those that rest or think for too long, and say when to look again.
    pub fn look_after_addons(&mut self) {
        let now = Instant::now();
        let mut next: Option<Duration> = None;
        let mut soon = |d: Duration| next = Some(next.map_or(d, |n| n.min(d)));
        for n in self.seen_addons() {
            let every = Duration::from_secs(60 * self.st.addon(n).and_then(|c| c.widget.as_ref()).map_or(60, |w| w.every as u64));
            let gone = self.runs.asked.get(&n).map(|t| now - *t);
            if gone.is_none_or(|g| g >= every) {
                self.runs.asked.insert(n, now);
                self.addon_do(n, Want::Widget, Value::Null);
                soon(every);
            } else {
                soon(every - gone.unwrap_or_default());
            }
        }
        let mut late = vec![];
        for (n, l) in &self.runs.live {
            if let Some(first) = l.waits.values().map(|w| w.1).min() {
                if now - first >= THINKS {
                    late.push(*n);
                } else {
                    soon(THINKS - (now - first));
                }
            } else if now - l.rest < RESTS {
                soon(RESTS - (now - l.rest));
            }
        }
        for n in late {
            self.addon_failed(n, tr("It took too long").into());
        }
        self.runs.live.retain(|_, l| !l.waits.is_empty() || now - l.rest < RESTS);
        self.cancel(Tick::AddOns);
        if let Some(d) = next {
            self.after(Tick::AddOns, d.as_millis() as u64 + 30);
        }
    }
    fn addon_failed(&mut self, n: Name, e: String) {
        let by_hand = self.runs.live.remove(&n).is_some_and(|l| l.waits.values().any(|w| matches!(w.0, Want::Press | Want::Ring)));
        if by_hand {
            self.say(face(n).1, &e);
        }
        self.st.addons.wrong.insert(n, e);
        self.dirty |= topic::VIEW | topic::LIMITS;
    }
    fn addon_start(&mut self, n: Name) -> Result<(), String> {
        let may = self.st.addon(n).map(|c| c.needs.clone()).ok_or("it is off")?;
        let (card, code) = read(&script(n)).map_err(|b| why(b).to_string())?;
        // Somebody has changed the file since; what it wants now nobody has agreed to.
        if card.needs != may {
            self.read_addons();
            return Err(tr("It has changed and wants something else now").into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let (c, to, from) = cage::start(&exe.to_string_lossy(), "--add-on", CAGE).map_err(|e| e.message())?;
        let say: Say = Arc::new(Mutex::new(to));
        let polish = rancor_core::i18n::polish();
        tell(&say, json!({ "code": code, "about": { "language": if polish { "pl" } else { "en" }, "dark": self.st.pal.dark, "rancor": env!("CARGO_PKG_VERSION") } }));
        self.runs.count += 1;
        let run = self.runs.count;
        let (s, link) = (say.clone(), self.link.clone());
        util::thread("add-on", move || listen(n, run, may, from, s, link));
        self.runs.live.insert(n, Live { run, say, _cage: c, waits: HashMap::new(), next: 0, hand: None, rest: Instant::now() });
        Ok(())
    }
    fn addon_do(&mut self, n: Name, w: Want, v: Value) {
        if !self.runs.live.contains_key(&n) {
            if let Err(e) = self.addon_start(n) {
                return self.addon_failed(n, e);
            }
        }
        let Some(l) = self.runs.live.get_mut(&n) else { return };
        l.next += 1;
        let what = match w {
            Want::Widget => "widget",
            Want::Press => "press",
            Want::Ring => "ring",
            Want::Search(_) => "search",
        };
        if matches!(w, Want::Press | Want::Ring) {
            l.hand = Some(Instant::now());
        }
        tell(&l.say, json!({ "do": l.next, "what": what, "value": v }));
        l.waits.insert(l.next, (w, Instant::now()));
        self.after(Tick::AddOns, THINKS.as_millis() as u64);
    }
    pub fn addon_came(&mut self, n: Name, run: u32, c: Came) {
        let Some(l) = self.runs.live.get_mut(&n).filter(|l| l.run == run) else { return };
        match c {
            Came::Log(t) => {
                self.st.addons.wrong.insert(n, t);
                self.dirty |= topic::VIEW;
            }
            Came::Broken(e) => self.addon_failed(n, e),
            Came::Over if l.waits.is_empty() => _ = self.runs.live.remove(&n),
            Came::Over => self.addon_failed(n, tr("It has ended by itself").into()),
            Came::Asks(q, v, say) => {
                let r = self.addon_asks(n, &v);
                answer(&say, q, r);
            }
            Came::Done(d, r) => {
                let Some((w, _)) = l.waits.remove(&d) else { return };
                l.rest = Instant::now();
                match (&w, r) {
                    (Want::Widget, Ok(v)) => {
                        self.st.addons.wrong.remove(&n);
                        self.st.addons.views.insert(n, View::read(&v));
                        self.dirty |= topic::LIMITS | topic::NOTES;
                    }
                    (Want::Press | Want::Ring, Ok(v)) => {
                        if let Some(t) = v.as_str().filter(|t| !t.is_empty()) {
                            self.say(face(n).1, &addon::line(t, 200));
                        }
                        // What it shows may be different now.
                        if self.seen_addons().contains(&n) {
                            self.runs.asked.insert(n, Instant::now());
                            self.addon_do(n, Want::Widget, Value::Null);
                        }
                    }
                    (Want::Search(q), Ok(v)) => {
                        self.st.addons.found = Some((n, q.clone(), Found::read(&v)));
                        self.addon_answered(q);
                    }
                    (Want::Search(q), Err(e)) => {
                        self.st.addons.found = Some((n, q.clone(), vec![]));
                        self.st.addons.wrong.insert(n, e);
                        self.addon_answered(q);
                    }
                    (_, Err(e)) => {
                        if w != Want::Widget {
                            self.say(face(n).1, &e);
                        }
                        self.st.addons.wrong.insert(n, e);
                        self.dirty |= topic::VIEW | topic::LIMITS;
                    }
                }
                self.after(Tick::AddOns, RESTS.as_millis() as u64);
            }
        }
    }
    /// The list below the search, once more, if the same is still being looked for.
    fn addon_answered(&mut self, q: &str) {
        if self.panel() == Some(&What::Start) && self.st.addon_asked(self.st.draft(Field::Search)).is_some_and(|a| a.1 == q) {
            self.edited(Field::Search);
        }
    }
    fn addon_asks(&mut self, n: Name, v: &Value) -> Result<Value, String> {
        let may = self.st.addon(n).map(|c| c.needs.clone()).unwrap_or_default();
        // Nothing of this happens behind the user's back.
        let hand = self.runs.live.get(&n).and_then(|l| l.hand).is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        let only = |ok: bool, by_hand: bool| match (ok, by_hand && !hand) {
            (false, _) => Err("not allowed: the card does not say so".to_string()),
            (_, true) => Err("only right after the user has pressed something of it".to_string()),
            _ => Ok(()),
        };
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        match v["what"].as_str().unwrap_or("") {
            "read" => {
                only(may.clipboard == Board::Read, true)?;
                Ok(if self.run.hands_off { None } else { clipboard::text(self.link_host()) }.map(|t| t.chars().take(1 << 20).collect::<String>()).into())
            }
            "write" => {
                only(may.clipboard != Board::No, true)?;
                self.copy(&text("text"));
                Ok(Value::Null)
            }
            "open" => {
                only(may.open, true)?;
                let url = text("url");
                if addon::host(&url).is_none() {
                    return Err("only https pages can be opened".into());
                }
                if !self.run.hands_off {
                    util::thread("open", move || _ = util::open(&url));
                }
                Ok(Value::Null)
            }
            "tell" => {
                only(may.tell, false)?;
                // It says who speaks, so that nobody takes it for a message of Windows or of Rancor.
                self.say(&format!("{} · {}", face(n).1, addon::line(&text("title"), 60)), &addon::line(&text("text"), 200));
                Ok(Value::Null)
            }
            _ => Err("there is no such thing".into()),
        }
    }
    /// Something is typed that begins with the word of one.
    pub fn addon_search(&mut self) {
        let q = self.st.draft(Field::Search).to_string();
        let Some((n, rest)) = self.st.addon_asked(&q) else { return };
        if self.st.addons.found.as_ref().is_some_and(|f| f.0 == n && f.1 == rest) {
            return;
        }
        self.addon_do(n, Want::Search(rest.into()), rest.into());
    }

    fn addon_forget(&mut self, n: Name) {
        self.runs.live.remove(&n);
        self.runs.asked.remove(&n);
        let s = &mut self.st.addons;
        s.views.remove(&n);
        s.wrong.remove(&n);
        s.found = None;
    }
    /// A file was chosen, or one in the folder is to be read again: show what it says about itself.
    pub fn addon_file(&mut self, path: &str) {
        match read(std::path::Path::new(path)) {
            Ok(x) => {
                self.st.addons.asks = Some(x);
                if self.panel() != Some(&What::Settings(Page::AddOns)) {
                    self.open(What::Settings(Page::AddOns), None, None);
                }
            }
            Err(b) => self.say(tr("That is no add-on"), why(b)),
        }
        self.dirty |= topic::VIEW;
    }
    pub fn addon_act(&mut self, a: Ad) {
        self.dirty |= topic::VIEW;
        match a {
            Ad::Choose => {
                let link = self.link.clone();
                util::thread("add-on", move || {
                    if let Some(p) = crate::pick::file(crate::pick::Kind::Script) {
                        link.send(Msg::AddOnFile(p));
                    }
                });
            }
            Ad::Look(p) => self.addon_file(&p),
            Ad::Leave => self.st.addons.asks = None,
            Ad::Agree => {
                let Some((c, text)) = self.st.addons.asks.take() else { return };
                let n = Name::of(&c.id);
                // Exactly what was read, not what the file may say by now.
                if let Err(e) = store::write_atomic(&script(n), text.as_bytes()) {
                    return self.say(tr("That did not work"), &e.to_string());
                }
                self.addon_forget(n);
                self.read_addons();
                let new = self.st.cfg.addons.get(&c.id).is_none();
                self.set(|x| {
                    x.addons.all.retain(|k| k.id != c.id);
                    x.addons.all.push(Kept { id: c.id.clone(), on: true, may: c.needs.clone() });
                    if !new {
                        return;
                    }
                    if c.widget.is_some() && !x.centre.widgets.contains(&Piece::AddOn(n)) {
                        x.centre.widgets.insert(0, Piece::AddOn(n));
                    }
                    if c.ring.as_ref().is_some_and(|r| !r.files) && !x.ring.tools.contains(&Tool::AddOn(n)) {
                        x.ring.tools.push(Tool::AddOn(n));
                    }
                });
                let mut at = vec![];
                if c.widget.is_some() {
                    at.push(tr("in the Notification Centre and, if you like, on the desktop").to_string());
                }
                if c.ring.is_some() {
                    at.push(tr("in the ring").into());
                }
                if let Some(s) = &c.search {
                    at.push(format!("{} “{} …”", tr("in search with"), s.word));
                }
                self.say(&format!("{} {}", c.name, tr("is there")), &rancor_core::i18n::capital(&at.join(", ")));
            }
            Ad::Turn(n) => {
                self.addon_forget(n);
                self.set(|c| c.addons.all.iter_mut().filter(|k| k.id == n.id()).for_each(|k| k.on ^= true));
                self.dirty |= topic::ALL;
            }
            Ad::Remove(n) => {
                self.addon_forget(n);
                self.set(|c| {
                    c.addons.all.retain(|k| k.id != n.id());
                    c.centre.widgets.retain(|p| *p != Piece::AddOn(n));
                    c.desktop.widgets.retain(|p| p.piece != Piece::AddOn(n));
                    c.ring.tools.retain(|t| *t != Tool::AddOn(n));
                });
                let _ = std::fs::remove_file(kept(n));
                // Somebody may have written it: into the bin, not away.
                let p = script(n).to_string_lossy().into_owned();
                if self.run.hands_off || self.run.trial {
                    let _ = std::fs::remove_file(p);
                } else {
                    self.work(g::DELETE, tr("Removing"), rancor_platform::folder::Job::Bin(vec![p]));
                }
                self.st.addons.all.retain(|a| a.0 != n);
                self.dirty |= topic::ALL;
            }
            Ad::Edit(n) => {
                let p = script(n).to_string_lossy().into_owned();
                util::thread("app", move || _ = crate::files::app(crate::files::Which::Text, &p));
            }
            Ad::Begin => {
                let mut id = String::from("my-add-on");
                for k in 2..100 {
                    if !script(Name::of(&id)).exists() {
                        break;
                    }
                    id = format!("my-add-on-{k}");
                }
                let n = Name::of(&id);
                if store::write_atomic(&script(n), addon::SAMPLE.replacen("my-add-on", &id, 1).as_bytes()).is_ok() {
                    self.read_addons();
                    self.addon_act(Ad::Edit(n));
                }
            }
            Ad::Press(n, what) => self.addon_do(n, Want::Press, what.into()),
            Ad::Ring(n, list) => {
                if list.is_empty() {
                    return self.addon_do(n, Want::Ring, json!({ "files": [] }));
                }
                // Reading them may take a moment.
                let link = self.link.clone();
                util::thread("add-on", move || link.send(Msg::AddOnRing(n, files(&list))));
            }
            Ad::Refresh(n) => {
                self.runs.asked.insert(n, Instant::now());
                self.addon_do(n, Want::Widget, Value::Null);
            }
        }
    }
    pub fn addon_ring(&mut self, n: Name, v: Value) {
        self.addon_do(n, Want::Ring, v);
    }
    /// The settings about them have changed, perhaps from outside.
    pub fn addons_changed(&mut self) {
        let off: Vec<Name> = self.runs.live.keys().copied().filter(|n| self.st.addon(*n).is_none()).collect();
        off.into_iter().for_each(|n| self.addon_forget(n));
        self.after(Tick::AddOns, 100);
    }
}
#[cfg(feature = "pictures")]
pub fn sample(st: &mut State) {
    for (text, on, view) in [
        (include_str!("../../../addons/year.js"), true, json!({ "big": "98%", "small": "of 2026 is over", "part": 0.98, "lines": [["This month", "85%"], ["Today", "41%"], ["Days left", 5]] })),
        (include_str!("../../../addons/dictionary.js"), true, Value::Null),
        (include_str!("../../../addons/count-words.js"), true, Value::Null),
        (addon::SAMPLE, false, json!({ "big": "176", "small": "days to 2027-06-21", "lines": [["Weeks", 25], ["Language", "en"]], "buttons": [{ "text": "One day more", "press": "more" }] })),
    ] {
        let c = Card::read(text).unwrap();
        let n = Name::of(&c.id);
        learn(n, &c);
        if on || st.cfg.addons.all.len() > 3 {
            st.cfg.addons.all.push(Kept { id: c.id.clone(), on: true, may: c.needs.clone() });
        }
        st.addons.views.insert(n, View::read(&view));
        st.addons.all.push((n, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_net_only_where_it_was_agreed_to() {
        let may = Needs { web: vec!["api.example.com".into()], ..Default::default() };
        for u in ["https://evil.example.com/", "http://api.example.com/", "https://127.0.0.1/", "file:///c:/windows/win.ini"] {
            assert!(fetch(&may, &json!({ "url": u })).unwrap_err().starts_with("not allowed"), "{u}");
        }
        assert!(fetch(&may, &json!({ "url": "https://api.example.com/", "method": "TRACE" })).is_err());
        assert!(fetch(&may, &json!({ "url": "https://api.example.com/", "headers": { "Host": "x" } })).is_err());
        assert!(fetch(&may, &json!({ "url": "https://api.example.com/", "headers": { "A": "x\r\nB: y" } })).is_err());
    }
    /// The whole way through the wall, with the real program: `RANCOR_EXE` says where that is.
    #[test]
    fn through_the_wall_and_back() {
        let Ok(exe) = std::env::var("RANCOR_EXE") else { return };
        let t = Instant::now();
        let (c, to, from) = cage::start(&exe, "--add-on", CAGE).unwrap();
        let say: Say = Arc::new(Mutex::new(to));
        tell(&say, json!({ "code": addon::SAMPLE, "about": { "language": "en" } }));
        let mut lines = BufReader::new(from).lines().map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap());
        assert_eq!(lines.next().unwrap(), json!({ "ready": true }), "{:?}", c.ended());
        println!("ready after {:?}", t.elapsed());
        tell(&say, json!({ "do": 1, "what": "widget" }));
        let q = lines.next().unwrap();
        assert_eq!((q["what"].as_str(), q["name"].as_str()), (Some("get"), Some("day")));
        answer(&say, q["ask"].as_u64().unwrap(), Ok(Value::Null));
        let v = View::read(&lines.next().unwrap()["value"]);
        assert_eq!((v.lines.len(), v.buttons.len(), v.small.as_str()), (2, 1, "days to 2027-06-21"));
        println!("shown after {:?}", t.elapsed());
        tell(&say, json!({ "do": 2, "what": "search", "value": "abc" }));
        assert_eq!(Found::read(&lines.next().unwrap()["value"])[0].title, "cba");
    }
    #[test]
    fn ours_are_good() {
        for t in [include_str!("../../../addons/year.js"), include_str!("../../../addons/dictionary.js"), include_str!("../../../addons/count-words.js")] {
            assert!(GLYPHS.iter().any(|x| x.0 == Card::read(t).unwrap().glyph));
        }
    }
    #[test]
    fn signs_have_one_name() {
        for (i, a) in GLYPHS.iter().enumerate() {
            assert!(!GLYPHS[..i].iter().any(|b| b.0 == a.0), "{}", a.0);
        }
    }
}
