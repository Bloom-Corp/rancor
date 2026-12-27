//! Add-ons: a script in one file, with a card at its top that says what it is and what it needs. What the card does not
//! say it cannot do, and what it says the user has read before it runs.
use crate::order::Order as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// What such a file is called at the end.
pub const EXT: &str = "js";
/// The longest script, the most it may keep, and the longest answer from the net.
pub const LONGEST: usize = 1 << 20;
pub const KEEPS: usize = 256 << 10;
pub const ANSWER: usize = 2 << 20;

/// The id of an add-on, as a number that is easy to hand around.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(u16);
static NAMES: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
impl Name {
    pub fn of(id: &str) -> Name {
        let mut v = NAMES.lock().unwrap();
        let i = v.iter().position(|n| *n == id).unwrap_or_else(|| {
            v.push(String::from(id).leak());
            v.len() - 1
        });
        Name(i as u16)
    }
    pub fn id(self) -> &'static str {
        NAMES.lock().unwrap().get(self.0 as usize).copied().unwrap_or("")
    }
    pub fn number(self) -> usize {
        self.0 as usize
    }
    pub fn from_number(n: usize) -> Option<Name> {
        (n < NAMES.lock().unwrap().len()).then_some(Name(n as u16))
    }
}
impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.id())
    }
}
impl Serialize for Name {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}
impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
        let s = String::deserialize(d)?;
        // Each of them stays in memory, so a file full of nonsense must not fill it.
        if good(&s) && NAMES.lock().unwrap().len() < 1000 {
            Ok(Name::of(&s))
        } else {
            Err(serde::de::Error::custom("no name of an add-on"))
        }
    }
}
fn good(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Something small on the desktop and in the Notification Centre.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Widget {
    /// Minutes until it is asked again while somebody can see it.
    pub every: u32,
    /// How many lines it has room for.
    pub lines: u8,
}
/// A place in the ring.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Ring {
    pub title: String,
    /// It is for files that are dropped on it.
    pub files: bool,
}
/// A word that begins a search with it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Search {
    pub word: String,
    pub title: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Board {
    #[default]
    No,
    /// Put something there.
    Write,
    /// And see what is there.
    Read,
}
/// Everything it wants besides thinking.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Needs {
    /// Computers in the net it talks to, by their whole names.
    pub web: Vec<String>,
    pub clipboard: Board,
    /// Open pages in the browser.
    pub open: bool,
    /// Tell the user something.
    pub tell: bool,
}
impl Needs {
    /// Is all of this allowed by what was agreed to before?
    pub fn within(&self, agreed: &Needs) -> bool {
        self.web.iter().all(|w| agreed.web.contains(w)) && self.clipboard as u8 <= agreed.clipboard as u8 && self.open <= agreed.open && self.tell <= agreed.tell
    }
    /// May it talk to this address? Only sealed connections, only to the computers on the list, and nothing that could
    /// be read in two ways.
    pub fn may(&self, url: &str) -> bool {
        host(url).is_some_and(|h| self.web.contains(&h))
    }
}
/// The computer of a web address that is good enough to be asked.
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    if url.len() > 4000 || url.bytes().any(|b| b <= b' ' || b == b'\\' || b == 0x7f || b >= 0x80) {
        return None;
    }
    let at = rest.split(['/', '?', '#']).next()?;
    // A port would be another program on that computer; a name before an @ is a trick.
    plain_host(at).then(|| at.to_ascii_lowercase())
}
fn plain_host(h: &str) -> bool {
    let named = h.contains('.') && h.split('.').all(|p| !p.is_empty() && p.len() < 64 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    // Numbers would reach the router and whatever else is at home.
    let last = h.rsplit('.').next().unwrap_or("");
    named && h.len() < 254 && last.bytes().any(|b| b.is_ascii_alphabetic()) && !["local", "localhost", "internal", "lan", "home", "arpa"].contains(&last.to_ascii_lowercase().as_str())
}

/// What is written at the top of the script.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub about: String,
    pub by: String,
    pub glyph: String,
    pub widget: Option<Widget>,
    pub ring: Option<Ring>,
    pub search: Option<Search>,
    pub needs: Needs,
}
/// Why a file is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// There is no card.
    NoCard,
    /// It cannot be read, or something is missing.
    Card,
    /// It wants to talk to something that cannot be allowed.
    Web,
    Long,
}
impl Card {
    /// The comment `/* rancor { … } */` the script begins with.
    pub fn read(script: &str) -> Result<Card, Bad> {
        if script.len() > LONGEST {
            return Err(Bad::Long);
        }
        let s = script.trim_start_matches('\u{feff}').trim_start();
        let (json, _) = s.strip_prefix("/*").map(str::trim_start).and_then(|s| s.strip_prefix("rancor")).and_then(|s| s.split_once("*/")).ok_or(Bad::NoCard)?;
        let mut c: Card = serde_json::from_str(json).map_err(|_| Bad::Card)?;
        for (s, most) in [(&mut c.name, 40), (&mut c.about, 200), (&mut c.by, 60), (&mut c.glyph, 20)] {
            *s = line(s, most);
        }
        if !good(&c.id) || c.name.is_empty() || (c.widget.is_none() && c.ring.is_none() && c.search.is_none()) {
            return Err(Bad::Card);
        }
        if let Some(w) = &mut c.widget {
            w.every = w.every.clamp(1, 24 * 60);
            w.lines = w.lines.min(6);
        }
        if let Some(r) = &mut c.ring {
            r.title = line(if r.title.trim().is_empty() { &c.name } else { &r.title }, 30);
        }
        if let Some(s) = &mut c.search {
            s.word = s.word.trim().to_lowercase();
            s.title = line(if s.title.trim().is_empty() { &c.name } else { &s.title }, 60);
            if !(2..=16).contains(&s.word.chars().count()) || !s.word.chars().all(char::is_alphanumeric) {
                return Err(Bad::Card);
            }
        }
        if c.needs.web.len() > 12 || !c.needs.web.iter().all(|h| plain_host(h)) {
            return Err(Bad::Web);
        }
        c.needs.web.iter_mut().for_each(|h| h.make_ascii_lowercase());
        c.needs.web.order();
        c.needs.web.dedup();
        Ok(c)
    }
}

/// One in the settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub id: String,
    pub on: bool,
    /// What the user has agreed to.
    pub may: Needs,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Addons {
    pub all: Vec<Kept>,
}
impl Addons {
    pub fn get(&self, id: &str) -> Option<&Kept> {
        self.all.iter().find(|k| k.id == id)
    }
}

/// Text of others in one line without letters that turn or hide what is around them.
pub fn line(s: &str, most: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let s: String = s.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    let s = s.trim();
    if s.chars().count() > most {
        s.chars().take(most - 1).chain(['…']).collect()
    } else {
        s.into()
    }
}
fn text(v: &Value, most: usize) -> String {
    match v {
        Value::String(s) => line(s, most),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// What a widget shows. The script says what, never how: it all looks like Rancor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub big: String,
    pub small: String,
    /// Left, right.
    pub lines: Vec<(String, String)>,
    /// How much of something, 0 to 1.
    pub part: Option<f32>,
    /// What it says, and what the script gets when it is pressed.
    pub buttons: Vec<(String, String)>,
}
impl View {
    pub fn read(v: &Value) -> View {
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        View {
            big: text(&v["big"], 40),
            small: text(&v["small"], 120),
            lines: list("lines")
                .iter()
                .take(6)
                .map(|l| match l {
                    Value::Array(a) => (text(a.first().unwrap_or(&Value::Null), 80), text(a.get(1).unwrap_or(&Value::Null), 40)),
                    l => (text(l, 120), String::new()),
                })
                .collect(),
            part: v["part"].as_f64().filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 1.0) as f32),
            buttons: list("buttons").iter().take(3).map(|b| (text(&b["text"], 24), text(&b["press"], 200))).filter(|b| !b.0.is_empty()).collect(),
        }
    }
}
/// One line under a search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub title: String,
    pub detail: String,
    /// What happens with Enter: a page is opened, or this is copied.
    pub open: Option<String>,
    pub copy: Option<String>,
}
impl Found {
    pub fn read(v: &Value) -> Vec<Found> {
        let one = |v: &Value| Found {
            title: text(if v.is_string() { v } else { &v["title"] }, 120),
            detail: text(&v["detail"], 160),
            open: v["open"].as_str().filter(|u| host(u).is_some()).map(Into::into),
            copy: v["copy"].as_str().map(|s| s.chars().take(20_000).collect()),
        };
        match v {
            Value::Array(a) => a.iter().take(8).map(one).filter(|f| !f.title.is_empty()).collect(),
            Value::Null => vec![],
            v => vec![one(v)],
        }
    }
}

/// What it keeps, by name. `false` if that would be too much.
pub fn keep(all: &mut BTreeMap<String, Value>, name: &str, v: Value) -> bool {
    if v.is_null() {
        all.remove(name);
        return true;
    }
    let size = |m: &BTreeMap<String, Value>| m.iter().map(|(k, v)| k.len() + v.to_string().len() + 8).sum::<usize>();
    let was = all.insert(name.into(), v);
    if name.len() > 200 || size(all) > KEEPS {
        match was {
            Some(w) => _ = all.insert(name.into(), w),
            None => _ = all.remove(name),
        }
        return false;
    }
    true
}

/// A script to begin with.
pub const SAMPLE: &str = include_str!("sample.js");

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_card() {
        let c = Card::read(SAMPLE).unwrap();
        assert_eq!((c.id.as_str(), c.widget.is_some(), c.search.is_some()), ("my-add-on", true, true));
        let read = |j: Value| Card::read(&format!("/* rancor {j} */ rancor.widget(() => 1)"));
        let ok = json!({ "id": "a-1", "name": "A\u{202e}\nB", "widget": {}, "needs": { "web": ["API.example.com"], "clipboard": "read" } });
        let c = read(ok.clone()).unwrap();
        assert_eq!((c.name.as_str(), c.needs.web[0].as_str(), c.widget.unwrap().every, c.needs.clipboard), ("A B", "api.example.com", 1, Board::Read));
        let with = |k: &str, v: Value| {
            let mut o = ok.clone();
            o[k] = v;
            read(o)
        };
        assert_eq!(with("id", json!("../x")), Err(Bad::Card));
        assert_eq!(with("widget", Value::Null), Err(Bad::Card));
        for h in ["192.168.0.1", "localhost", "nas.local", "a.b:8080", "x@y.com", "*.example.com", "exa mple.com", ""] {
            assert_eq!(with("needs", json!({ "web": [h] })), Err(Bad::Web), "{h}");
        }
        assert_eq!(Card::read("rancor.widget()"), Err(Bad::NoCard));
        assert_eq!(Card::read("/* rancor { */"), Err(Bad::Card));
    }
    #[test]
    fn only_where_it_was_allowed_to() {
        let n = Needs { web: vec!["api.example.com".into()], ..Default::default() };
        assert!(n.may("https://api.example.com/a?b=c") && n.may("https://API.example.com"));
        for u in [
            "http://api.example.com/",
            "https://evil.com/api.example.com",
            "https://api.example.com@evil.com/",
            "https://api.example.com:444/",
            "https://api.example.com.evil.com/",
            "https://evil.com\\@api.example.com/",
            "https://api.example.com\r\nHost: x/",
            "https:api.example.com",
            "file:///c:/x",
            "https://аpi.example.com/",
        ] {
            assert!(!n.may(u), "{u}");
        }
        // Wanting more than before has to be asked again; wanting less does not.
        let more = Needs { open: true, ..n.clone() };
        assert!(n.within(&more) && !more.within(&n));
        assert!(!Needs { clipboard: Board::Read, ..n.clone() }.within(&Needs { clipboard: Board::Write, ..n.clone() }));
    }
    #[test]
    fn what_it_shows_has_an_end() {
        let v = View::read(&json!({ "big": "x".repeat(500), "small": 21, "lines": vec![json!(["a", 1]); 50], "part": 7, "buttons": [{ "text": "Go", "press": "go" }, { "text": "" }] }));
        assert_eq!((v.big.chars().count(), v.small.as_str(), v.lines.len(), v.part, v.buttons.len()), (40, "21", 6, Some(1.0), 1));
        assert_eq!(View::read(&json!("nonsense")), View::default());
        let f = Found::read(&json!([{ "title": "A", "open": "file:///c:/windows" }, { "title": "B", "open": "https://b.com/x" }, { "detail": "nothing" }]));
        assert_eq!((f.len(), f[0].open.is_none(), f[1].open.as_deref()), (2, true, Some("https://b.com/x")));
        let mut m = BTreeMap::new();
        assert!(keep(&mut m, "a", json!(1)) && !keep(&mut m, "b", json!("x".repeat(KEEPS))) && m.len() == 1);
        assert!(keep(&mut m, "a", Value::Null) && m.is_empty());
    }
    #[test]
    fn names_come_back() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct T {
            n: Vec<Name>,
        }
        let t = T { n: vec![Name::of("one"), Name::of("two")] };
        assert_eq!(toml::from_str::<T>(&toml::to_string(&t).unwrap()).unwrap(), t);
        assert_ne!(Name::of("one"), Name::of("two"));
        assert_eq!(Name::from_number(Name::of("two").number()), Some(Name::of("two")));
        assert!(toml::from_str::<T>("n = ['../a']").is_err());
    }
}
