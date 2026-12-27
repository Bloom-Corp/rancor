//! The same setup on several computers. Each of them writes one file into a folder they share, with all it knows and
//! when it was changed, and reads those of the others. Nobody writes the file of somebody else, so two that change
//! something at the same time never fight over one: for each thing the last change counts, and of a note changed in
//! two places both are kept.
use crate::config::Config;
use crate::notes::{Note, Notes};

use crate::store::{OwnEvent, Todo};
use crate::tiling::Arrangement;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

/// What the files end with.
pub const EXT: &str = "rancor-same";
/// How long something thrown away is remembered. A computer that was away for longer brings it back.
const REMEMBER: i64 = 400 * 86_400_000;

/// What goes along, each with a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Settings,
    Apps,
    Notes,
    Plans,
}
impl Part {
    pub const ALL: [Part; 4] = [Part::Settings, Part::Apps, Part::Notes, Part::Plans];
    fn of(key: &str) -> Option<Part> {
        Some(match key.split_once('/')?.0 {
            "set" | "layout" => Part::Settings,
            "apps" => Part::Apps,
            "note" => Part::Notes,
            "todo" | "event" => Part::Plans,
            _ => return None,
        })
    }
}

/// Which folder, and what is in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Same {
    /// Nothing: it is off.
    pub folder: String,
    pub settings: bool,
    pub apps: bool,
    pub notes: bool,
    pub plans: bool,
}
impl Default for Same {
    fn default() -> Self {
        Same { folder: String::new(), settings: true, apps: true, notes: true, plans: true }
    }
}
impl Same {
    pub fn has(&self, p: Part) -> bool {
        match p {
            Part::Settings => self.settings,
            Part::Apps => self.apps,
            Part::Notes => self.notes,
            Part::Plans => self.plans,
        }
    }
    pub fn turn(&mut self, p: Part) {
        *match p {
            Part::Settings => &mut self.settings,
            Part::Apps => &mut self.apps,
            Part::Notes => &mut self.notes,
            Part::Plans => &mut self.plans,
        } ^= true;
    }
}

/// Settings that belong to one computer: its folders, its phone, its screen, its strength; what is secret; and what
/// lets others in, which nobody should be able to switch on from a folder.
const HERE: &[&str] = &[
    "general.replace_taskbar",
    "general.welcomed",
    "general.everywhere",
    "general.updates",
    "general.dawn",
    "general.again",
    "general.size",
    "look.glass",
    "bar.size",
    "bar.stacks",
    "bar.icons",
    "bar.all_screens",
    "desktop.live",
    "phone",
    "share",
    "link",
    "rules",
    "feeds",
    "ai",
    "hands",
    "lock.on",
    "lock.picture",
    "games.exes",
    "themes.worn",
    "same",
    "addons",
];
const PINS: &[&str] = &["bar.pins", "bar.start_pins", "bar.hidden_apps"];
/// Lists of things with a name: each of them is a thing of its own, or two new ones would be one too few.
const NAMED: &[&str] = &["profiles.all", "themes.kept"];

/// Everything there is right now, one by one.
pub type Items = BTreeMap<String, Value>;

/// All that belongs to it on this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub cfg: Config,
    pub notes: Notes,
    pub todos: Vec<Todo>,
    pub events: Vec<OwnEvent>,
    pub layouts: Vec<Arrangement>,
}

fn json<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}
/// The n-th thing with the same name has a number, so that none is lost.
fn put(m: &mut Items, key: String, v: Value) {
    let mut k = key.clone();
    let mut n = 2;
    while m.contains_key(&k) {
        k = format!("{key}\u{1}{n}");
        n += 1;
    }
    m.insert(k, v);
}
fn todo_key(t: &Todo) -> String {
    format!("todo/{}/{}", json(&t.day).to_string().trim_matches('"'), t.text)
}

impl Setup {
    pub fn items(&self) -> Items {
        let mut m = Items::new();
        for (part, v) in json(&self.cfg).as_object().into_iter().flatten() {
            for (name, v) in v.as_object().into_iter().flatten() {
                let at = format!("{part}.{name}");
                if HERE.contains(&part.as_str()) || HERE.contains(&at.as_str()) {
                    continue;
                }
                if PINS.contains(&at.as_str()) {
                    m.insert(format!("apps/{at}"), v.clone());
                } else if NAMED.contains(&at.as_str()) {
                    for one in v.as_array().into_iter().flatten() {
                        put(&mut m, format!("set/{at}/{}", one["name"].as_str().unwrap_or("")), one.clone());
                    }
                } else {
                    m.insert(format!("set/{at}"), v.clone());
                }
            }
        }
        for l in &self.layouts {
            put(&mut m, format!("layout/{}", l.name), json(l));
        }
        for n in self.notes.0.iter().filter(|n| !n.empty()) {
            put(&mut m, format!("note/{}", n.id), json(n));
        }
        for t in &self.todos {
            put(&mut m, todo_key(t), json(t));
        }
        for e in &self.events {
            put(&mut m, format!("event/{}/{}", e.start, e.title), json(e));
        }
        m
    }
    /// Notes got simple numbers once, the same ones on each computer.
    pub fn renumber(&mut self) -> bool {
        let mut any = false;
        for n in self.notes.0.iter_mut().filter(|n| n.id < 1 << 40) {
            n.id = crate::notes::fresh();
            any = true;
        }
        any
    }
    /// Make these things what they are elsewhere; `None` are those thrown away there.
    pub fn take(&mut self, new: &BTreeMap<String, Option<Value>>) {
        let mut cfg = json(&self.cfg);
        for (key, v) in new {
            let Some((kind, name)) = key.split_once('/') else { continue };
            let read = v.as_ref();
            match kind {
                "set" | "apps" => {
                    let (at, one) = name.split_once('/').map_or((name, None), |(a, b)| (a, Some(b)));
                    let Some((part, field)) = at.split_once('.') else { continue };
                    if HERE.contains(&part) || HERE.contains(&at) || PINS.contains(&at) != (kind == "apps") || NAMED.contains(&at) != one.is_some() {
                        continue;
                    }
                    let Some(p) = cfg.get_mut(part).and_then(Value::as_object_mut) else { continue };
                    let was = p.get(field).cloned();
                    match one {
                        Some(one) => {
                            let Some(all) = p.get_mut(field).and_then(Value::as_array_mut) else { continue };
                            place(all, one, read, |o, n| o["name"].as_str() == Some(n));
                        }
                        None => match read {
                            Some(v) => _ = p.insert(field.into(), v.clone()),
                            None => _ = p.remove(field),
                        },
                    }
                    // What a newer Rancor writes may be nothing this one knows.
                    match serde_json::from_value::<Config>(cfg.clone()) {
                        Ok(c) => self.cfg = c,
                        Err(_) => {
                            let p: &mut Map<String, Value> = cfg[part].as_object_mut().unwrap();
                            match was {
                                Some(w) => _ = p.insert(field.into(), w),
                                None => _ = p.remove(field),
                            }
                        }
                    }
                }
                "layout" => swap(&mut self.layouts, name, read, |l| l.name.clone()),
                "note" => swap(&mut self.notes.0, name, read, |n: &Note| n.id.to_string()),
                "todo" => swap(&mut self.todos, name, read, |t| todo_key(t)["todo/".len()..].to_string()),
                "event" => swap(&mut self.events, name, read, |e| format!("{}/{}", e.start, e.title)),
                _ => {}
            }
        }
        self.cfg.repair();
    }
}
/// Put `v` where the thing with this name is, at the end if there is none, or take it out.
fn place<T: Clone>(all: &mut Vec<T>, name: &str, v: Option<&T>, is: impl Fn(&T, &str) -> bool) {
    let (name, n) = name.split_once('\u{1}').map_or((name, 1), |(a, n)| (a, n.parse::<usize>().unwrap_or(1)));
    let at = all.iter().enumerate().filter(|(_, o)| is(o, name)).nth(n - 1).map(|(i, _)| i);
    match (at, v) {
        (Some(i), Some(v)) => all[i] = v.clone(),
        (Some(i), None) => _ = all.remove(i),
        (None, Some(v)) => all.push(v.clone()),
        (None, None) => {}
    }
}
fn swap<T: Clone + for<'a> Deserialize<'a>>(all: &mut Vec<T>, name: &str, v: Option<&Value>, id: impl Fn(&T) -> String) {
    let new = v.and_then(|v| serde_json::from_value::<T>(v.clone()).ok());
    // Something this Rancor cannot read is left alone, not taken for thrown away.
    if new.is_some() == v.is_some() {
        place(all, name, new.as_ref(), |o, n| id(o) == n);
    }
}

/// One thing as it is known: what it is, when it became that, and where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// Nothing: it was thrown away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<Value>,
    /// Milliseconds since 1970. 0: nobody ever changed it.
    pub t: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// For notes: the last change of each computer that is in it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub knows: BTreeMap<String, i64>,
}
impl Mark {
    /// Is everything the other one knows in it too?
    fn covers(&self, o: &Mark) -> bool {
        o.knows.iter().all(|(id, t)| self.knows.get(id).is_some_and(|m| m >= t))
    }
}

/// The file of one computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    /// How it is laid out, for later.
    pub rancor: u32,
    pub id: String,
    /// The name of the computer, for people.
    pub name: String,
    /// When it was written, in milliseconds.
    #[serde(default)]
    pub at: i64,
    pub items: BTreeMap<String, Mark>,
}
impl Sheet {
    pub fn read(text: &str) -> Option<Sheet> {
        serde_json::from_str(text).ok().filter(|s: &Sheet| s.rancor == 1 && !s.id.is_empty())
    }
    /// What the file is called. Windows does not take every letter.
    pub fn file(&self) -> String {
        let name: String = self.name.chars().filter(|c| c.is_alphanumeric() || "-_ ".contains(*c)).collect();
        let id: String = self.id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
        format!("{} {id}.{EXT}", name.trim())
    }
}

/// What this computer remembers about it, in a file of its own that nobody else sees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    /// Which folder it is about.
    pub folder: String,
    pub sheet: Sheet,
    /// The parts that have been joined before.
    pub joined: BTreeSet<Part>,
    /// How everything was when it was last looked at. What is different now was changed here.
    pub last: Items,
}

fn hash(of: impl Hash) -> u64 {
    // The same on each computer, so not the one of the standard library.
    struct Fnv(u64);
    impl Hasher for Fnv {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, b: &[u8]) {
            b.iter().for_each(|b| self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100000001b3));
        }
    }
    let mut h = Fnv(0xcbf29ce484222325);
    of.hash(&mut h);
    h.finish()
}

impl Book {
    pub fn new(id: String, name: String) -> Book {
        Book { sheet: Sheet { rancor: 1, id, name, ..Default::default() }, ..Default::default() }
    }

    /// Look at what there is here and what the others wrote. `true` if something here has changed because of them.
    pub fn meet(&mut self, on: &Same, here: &mut Setup, others: &[Sheet], now: i64) -> bool {
        self.joined.retain(|p| on.has(*p));
        self.last.retain(|k, _| Part::of(k).is_some_and(|p| on.has(p)));
        let new: Vec<Part> = Part::ALL.into_iter().filter(|p| on.has(*p) && !self.joined.contains(p)).collect();
        let mut changed = new.contains(&Part::Notes) && here.renumber();
        let items = here.items();
        self.first(&new, &items, others, now);
        self.changed_here(on, &items, now);
        let mut take = BTreeMap::new();
        for o in others.iter().filter(|o| o.rancor == 1) {
            self.hear(o, &mut take);
        }
        take.retain(|k, v| Part::of(k).is_some_and(|p| on.has(p)) && items.get(k) != v.as_ref());
        if !take.is_empty() {
            here.take(&take);
            changed = true;
        }
        self.last = here.items();
        self.last.retain(|k, _| Part::of(k).is_some_and(|p| on.has(p)));
        self.sheet.items.retain(|_, m| m.v.is_some() || m.t > now - REMEMBER);
        changed
    }
    /// A part goes along for the first time. What was never touched here has no say. What was gives way to what the
    /// others have set, but not to what they never touched. Lists are joined.
    fn first(&mut self, new: &[Part], items: &Items, others: &[Sheet], now: i64) {
        let plain = Setup::default().items();
        for p in new {
            let known = |k: &str| Part::of(k) == Some(*p);
            self.sheet.items.retain(|k, _| !known(k));
            let alone = !others.iter().any(|o| o.items.keys().any(|k| known(k)));
            for (k, v) in items.iter().filter(|i| known(i.0)) {
                let t = if plain.get(k) == Some(v) {
                    0
                } else if alone {
                    now
                } else {
                    1
                };
                self.mark(k, Some(v.clone()), t);
                self.last.insert(k.clone(), v.clone());
            }
            self.joined.insert(*p);
        }
    }
    fn mark(&mut self, k: &str, v: Option<Value>, t: i64) {
        let by = self.sheet.id.clone();
        let m = self.sheet.items.entry(k.into()).or_default();
        if k.starts_with("note/") {
            m.knows.insert(by.clone(), t);
        }
        (m.v, m.t, m.by) = (v, t, by);
    }
    fn changed_here(&mut self, on: &Same, items: &Items, now: i64) {
        let gone = self.last.keys().filter(|k| !items.contains_key(*k)).map(|k| (k.clone(), None));
        let new = items.iter().filter(|(k, v)| Part::of(k).is_some_and(|p| on.has(p)) && self.last.get(*k) != Some(v)).map(|(k, v)| (k.clone(), Some(v.clone())));
        for (k, v) in gone.chain(new).collect::<Vec<_>>() {
            // Always later than what it replaces, even if a clock is wrong.
            let t = now.max(self.sheet.items.get(&k).map_or(0, |m| m.t) + 1);
            self.mark(&k, v, t);
        }
    }
    /// Take from another computer what is newer there.
    fn hear(&mut self, o: &Sheet, take: &mut BTreeMap<String, Option<Value>>) {
        for (k, theirs) in &o.items {
            let Some(ours) = self.sheet.items.get(k) else {
                self.sheet.items.insert(k.clone(), theirs.clone());
                take.insert(k.clone(), theirs.v.clone());
                continue;
            };
            if ours == theirs {
                continue;
            }
            let newer = (theirs.t, &theirs.by, json(&theirs.v).to_string()) > (ours.t, &ours.by, json(&ours.v).to_string());
            let (mut wins, loses) = if newer { (theirs.clone(), ours.clone()) } else { (ours.clone(), theirs.clone()) };
            // A note written in two places while neither knew of the other: the older one becomes a note of its own.
            if k.starts_with("note/") && !wins.covers(&loses) {
                if let Some(mut n) = loses.v.clone().filter(|v| wins.v.as_ref().is_none_or(|w| w["text"] != v["text"])) {
                    if wins.v.is_none() {
                        // Thrown away here, but written on there. What was written is worth more.
                        wins.v = loses.v.clone();
                    } else {
                        let id = hash((k, loses.t, &loses.by)) >> 12 | 1 << 40;
                        n["id"] = id.into();
                        let key = format!("note/{id}");
                        if let std::collections::btree_map::Entry::Vacant(e) = self.sheet.items.entry(key) {
                            take.insert(e.key().clone(), Some(n.clone()));
                            e.insert(Mark { v: Some(n), ..loses.clone() });
                        }
                    }
                }
                for (id, t) in &loses.knows {
                    let m = wins.knows.entry(id.clone()).or_default();
                    *m = (*m).max(*t);
                }
            }
            if self.sheet.items.get(k) != Some(&wins) {
                take.insert(k.clone(), wins.v.clone());
                self.sheet.items.insert(k.clone(), wins);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Edge, MotionSpeed, Theme};
    use crate::date::Date;
    use crate::profile::Profile;

    /// A computer in the test, with the folder between them.
    struct Pc {
        book: Book,
        on: Same,
        here: Setup,
    }
    impl Pc {
        fn new(id: &str) -> Pc {
            Pc { book: Book::new(id.into(), id.into()), on: Same { folder: "x".into(), ..Default::default() }, here: Setup::default() }
        }
        fn look(&mut self, folder: &mut BTreeMap<String, Sheet>, now: i64) -> bool {
            let others: Vec<Sheet> = folder.values().filter(|s| s.id != self.book.sheet.id).map(|s| Sheet::read(&serde_json::to_string(s).unwrap()).unwrap()).collect();
            let c = self.book.meet(&self.on, &mut self.here, &others, now);
            folder.insert(self.book.sheet.id.clone(), self.book.sheet.clone());
            c
        }
        fn note(&self, id: u64) -> &str {
            &self.here.notes.get(id).unwrap().text
        }
    }
    fn todo(s: &str) -> Todo {
        Todo { text: s.into(), done: false, day: Date { y: 2026, m: 12, d: 27 } }
    }

    #[test]
    fn joining_loses_nothing_of_either_side() {
        let (mut a, mut b, mut f) = (Pc::new("aaa"), Pc::new("bbb"), BTreeMap::new());
        a.here.cfg.look.theme = Theme::Light;
        a.here.cfg.look.marquee ^= true;
        a.here.notes.0.push(Note { id: 1, text: "from a".into(), at: 1, pinned: false });
        a.here.todos.push(todo("milk"));
        b.here.cfg.look.theme = Theme::Auto;
        b.here.cfg.bar.edge = Edge::Bottom;
        b.here.cfg.phone.address = "secret".into();
        b.here.notes.0.push(Note { id: 1, text: "from b".into(), at: 2, pinned: false });
        b.here.todos.extend([todo("bread"), todo("bread")]);
        let edge = b.here.cfg.bar.edge;
        a.look(&mut f, 1000);
        assert!(b.look(&mut f, 2000));
        assert!(a.look(&mut f, 3000));
        // Both had set the theme: the one that was there first counts. What only one had set is there on both.
        assert_eq!((a.here.cfg.look.theme, b.here.cfg.look.theme), (Theme::Light, Theme::Light));
        assert_eq!((a.here.cfg.bar.edge, b.here.cfg.bar.edge), (edge, edge));
        assert_eq!(a.here.cfg.look.marquee, b.here.cfg.look.marquee);
        for p in [&a, &b] {
            let mut t: Vec<_> = p.here.notes.0.iter().map(|n| n.text.as_str()).collect();
            t.sort();
            assert_eq!(t, ["from a", "from b"]);
            assert_eq!(p.here.todos.len(), 3);
        }
        assert!(a.here.cfg.phone.address.is_empty());
        assert!(!serde_json::to_string(&f).unwrap().contains("secret"));
        // Then nothing moves any more.
        let was = f.clone();
        assert!(!b.look(&mut f, 4000) && !a.look(&mut f, 5000));
        assert_eq!(was, f);
    }
    #[test]
    fn changes_at_the_same_time_are_both_kept() {
        let (mut a, mut b, mut f) = (Pc::new("aaa"), Pc::new("bbb"), BTreeMap::new());
        a.here.notes.0.push(Note { id: 7, text: "plan".into(), at: 1, pinned: false });
        a.look(&mut f, 1000);
        b.look(&mut f, 1100);
        let id = a.here.notes.0[0].id;
        // Neither knows of the other.
        a.here.cfg.look.speed = MotionSpeed::Snappy;
        a.here.notes.0[0].text = "plan of a".into();
        a.here.cfg.profiles.all.push(Profile { name: "One".into(), ..Default::default() });
        b.here.cfg.look.marquee ^= true;
        b.here.notes.0[0].text = "plan of b".into();
        b.here.cfg.profiles.all.push(Profile { name: "Two".into(), ..Default::default() });
        let m = b.here.cfg.look.marquee;
        let mut fb = f.clone();
        a.look(&mut f, 2000);
        b.look(&mut fb, 2100);
        f.insert("bbb".into(), fb["bbb"].clone());
        a.look(&mut f, 3000);
        b.look(&mut f, 3100);
        a.look(&mut f, 3200);
        for p in [&a, &b] {
            assert_eq!((p.here.cfg.look.speed, p.here.cfg.look.marquee), (MotionSpeed::Snappy, m));
            let names: BTreeSet<_> = p.here.cfg.profiles.all.iter().map(|p| p.name.as_str()).collect();
            assert!(names.contains("One") && names.contains("Two"));
            assert_eq!(p.here.notes.0.len(), 2);
            assert_eq!(p.note(id), "plan of b");
            assert!(p.here.notes.0.iter().any(|n| n.text == "plan of a"));
        }
        let ids = |p: &Pc| p.here.notes.0.iter().map(|n| n.id).collect::<BTreeSet<_>>();
        assert_eq!(ids(&a), ids(&b));
        // A change after both have met replaces the text; it makes no second one.
        a.here.notes.0.iter_mut().find(|n| n.id == id).unwrap().text = "both".into();
        a.look(&mut f, 4000);
        b.look(&mut f, 4100);
        assert_eq!((b.note(id), b.here.notes.0.len()), ("both", 2));
    }
    #[test]
    fn thrown_away_stays_away() {
        let (mut a, mut b, mut f) = (Pc::new("aaa"), Pc::new("bbb"), BTreeMap::new());
        a.here.todos.extend([todo("milk"), todo("bread")]);
        a.look(&mut f, 1000);
        b.look(&mut f, 1100);
        assert_eq!(b.here.todos.len(), 2);
        b.here.todos.retain(|t| t.text == "bread");
        b.here.todos[0].done = true;
        b.look(&mut f, 2000);
        a.look(&mut f, 2100);
        assert_eq!(a.here.todos.iter().map(|t| (t.text.as_str(), t.done)).collect::<Vec<_>>(), [("bread", true)]);
        // Thrown away here while somebody writes on it there: what was written is kept.
        a.here.notes.0.push(Note { id: 1 << 41, text: "x".into(), at: 1, pinned: false });
        a.look(&mut f, 3000);
        b.look(&mut f, 3100);
        let mut fb = f.clone();
        a.here.notes.0.clear();
        b.here.notes.0[0].text = "x and more".into();
        b.look(&mut fb, 4000);
        a.look(&mut f, 4100);
        f.insert("bbb".into(), fb["bbb"].clone());
        a.look(&mut f, 5000);
        b.look(&mut f, 5100);
        assert_eq!((a.note(1 << 41), b.note(1 << 41)), ("x and more", "x and more"));
    }
    #[test]
    fn each_part_has_its_switch_and_permissions_never_travel() {
        let (mut a, mut b, mut f) = (Pc::new("aaa"), Pc::new("bbb"), BTreeMap::new());
        b.on.notes = false;
        a.here.notes.0.push(Note { id: 1, text: "mine".into(), at: 1, pinned: false });
        a.here.cfg.hands.on = true;
        a.here.cfg.look.theme = Theme::Light;
        a.look(&mut f, 1000);
        b.look(&mut f, 1100);
        assert!(b.here.notes.0.is_empty() && !b.here.cfg.hands.on);
        assert_eq!(b.here.cfg.look.theme, Theme::Light);
        // Somebody writes it into the file by hand: still not.
        let s = f.get_mut("aaa").unwrap();
        for k in ["set/hands.on", "apps/hands.on", "set/general.everywhere", "set/hands.on/x", "set/.", "what"] {
            s.items.insert(k.into(), Mark { v: Some(true.into()), t: 9000, by: "aaa".into(), ..Default::default() });
        }
        // Nor does nonsense from another Rancor break anything.
        s.items.insert("set/look.theme".into(), Mark { v: Some("neon".into()), t: 9000, by: "aaa".into(), ..Default::default() });
        s.items.insert("set/look.marquee".into(), Mark { v: Some((!b.here.cfg.look.marquee).into()), t: 9000, by: "aaa".into(), ..Default::default() });
        let m = b.here.cfg.look.marquee;
        b.look(&mut f, 9500);
        assert!(!b.here.cfg.hands.on && !b.here.cfg.is_everywhere());
        assert_eq!((b.here.cfg.look.theme, b.here.cfg.look.marquee), (Theme::Light, !m));
        // Later its notes come too, and those of the other are not lost.
        b.on.notes = true;
        b.here.notes.0.push(Note { id: 1, text: "yours".into(), at: 1, pinned: false });
        b.look(&mut f, 9600);
        assert_eq!(b.here.notes.0.len(), 2);
    }
    #[test]
    fn names_of_files() {
        let s = Sheet { name: "DESK/TOP: 1".into(), id: "12-34.56 789abc".into(), ..Default::default() };
        assert_eq!(s.file(), "DESKTOP 1 12345678.rancor-same");
        assert!(Sheet::read("{}").is_none() && Sheet::read(r#"{"rancor":2,"id":"a","name":"","items":{}}"#).is_none());
    }
}
