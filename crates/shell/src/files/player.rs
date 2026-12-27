//! Music and films from the user's folders.
use super::kit::{self, entry, style, sub, tick, Entry};
use super::room::{hint, nothing, tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::win::{self, Button, Cursor, Ev};
use super::{drag, Env, Which, Wish};
use crate::ui::g;
use crate::ui::Role;
use crate::uia;
use crate::win::{capture, held};
use rancor_compose::{Align, Bitmap, Layer, Painter, TextStyle};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::{plural, tr};
use rancor_core::listing::{natural, Item, Kind};
use rancor_core::lyrics::Lyrics;
use rancor_core::order::Order as _;
use rancor_core::tunes::{albums, episode, fits, plain, said, subtitles, Again, Album, Queue, Said, Tune};
use rancor_core::{date, rect, store, Rect};
use rancor_platform::folder::{self, Known, Watch};
use rancor_platform::play::{self, Card, Engine, Heard};
use rancor_platform::{library, util};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::SpriteVisual;
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Debug, PartialEq)]
pub enum Tab {
    Songs,
    Loved,
    Albums,
    Album(String),
    Artists,
    Artist(String),
    List(usize),
    Films,
    /// What plays, and what comes then.
    Now,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Title,
    Artist,
    Album,
    New,
}
/// What a menu is about.
#[derive(Clone, Debug, PartialEq)]
pub enum On {
    Rows,
    Album(String),
    Artist(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    Back,
    SortMenu,
    Sort(Sort),
    Setup,
    Add,
    Away(String),
    Done,
    /// All that is shown, in order or mixed.
    All(bool),
    Of(On, bool),
    Next(On),
    Last(On),
    Love(On),
    LoveNow,
    ToList(On, usize),
    NewList(On),
    Rename,
    Named,
    ListMenu,
    Drop,
    Take,
    Show(On),
    Film(String),
    Again(String),
    Seen(String, bool),
    Toggle,
    Go(i32),
    Leap(f64),
    Mix,
    Repeat,
    Mute,
    Words(bool),
    Leave,
    Full,
    FilmMenu,
    Voice(usize),
    /// Words below the film: none, those of a file, or those in the film.
    Read(Option<usize>),
    Speed(u32),
}
use Act::*;
const FIND: u16 = 1;
const NAME: u16 = 2;
const TIME: u16 = 3;
const LOUD: u16 = 4;
const SCAN: usize = 1;
const SAVE: usize = 2;
const TICK: usize = 3;
const HIDE: usize = 4;
const IDLE: usize = 5;
const HEART: [char; 2] = ['\u{EB51}', '\u{EB52}'];
const FILM: char = '\u{E8B2}';
const NOTE: char = '\u{E8D6}';
const LIST: char = '\u{E8FD}';
const DISC: char = '\u{E93C}';

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Mixtape {
    name: String,
    list: Vec<String>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Seen {
    at: f32,
    done: bool,
    /// When it was watched last.
    when: i64,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Folders besides those of Windows.
    more: Vec<String>,
    /// Music and Videos.
    own: bool,
    loved: BTreeSet<String>,
    lists: Vec<Mixtape>,
    films: HashMap<String, Seen>,
    loud: f32,
    queue: Queue,
    at: f64,
    sort: Sort,
    words: bool,
}
impl Default for Kept {
    fn default() -> Self {
        Kept { more: vec![], own: true, loved: BTreeSet::new(), lists: vec![], films: HashMap::new(), loud: 0.8, queue: Queue::default(), at: 0.0, sort: Sort::Title, words: true }
    }
}
fn dir() -> PathBuf {
    util::data_dir().join("player")
}
struct One {
    t: Tune,
    /// It was opened from somewhere else and is not in the library.
    out: bool,
}
enum Panel {
    Setup,
    /// A name for a new list with these in it, or another name for one.
    Name(Vec<String>, Option<usize>),
}
struct Down {
    at: (f32, f32),
    i: usize,
    /// Its place in the list is being changed; now it would be this one.
    to: Option<usize>,
}
/// Where the rows are: the first one, and how many pixels each is high.
#[derive(Clone, Copy, Default)]
struct Rows {
    r: Rect,
    numbered: bool,
}
struct Stage {
    black: SpriteVisual,
    film: SpriteVisual,
    words: Layer,
    said: Option<String>,
}
pub struct Player {
    k: Kept,
    all: Vec<One>,
    ids: HashMap<String, u32>,
    albums: Vec<Album>,
    artists: Vec<(String, Vec<usize>, usize)>,
    tab: Tab,
    /// Where to go back to.
    from: Vec<Tab>,
    rows: Vec<u32>,
    at_rows: Cell<Rows>,
    picks: BTreeSet<usize>,
    lead: Option<usize>,
    over: Option<usize>,
    down: Option<Down>,
    faces: HashMap<String, Rc<Bitmap>>,
    panel: Option<Panel>,
    engine: Option<Engine>,
    turn: u64,
    soon: u64,
    on: bool,
    at: f64,
    len: f64,
    /// The time line is being pulled.
    pull: Option<f64>,
    muted: bool,
    /// A film fills the window.
    watching: bool,
    speed: u32,
    stage: Option<Stage>,
    /// Words of the film from a file beside it, those that are in it, and which are read.
    own: Said,
    within: Vec<String>,
    read: Option<usize>,
    words: Option<String>,
    size: (f32, f32),
    voices: (Vec<String>, usize),
    lyrics: Option<Lyrics>,
    line: usize,
    sing: bool,
    failed: usize,
    looking: bool,
    again: bool,
    /// The music that was there before the film, and how far it was.
    music: Option<(Queue, f64)>,
    /// The film covers the screen.
    wide: Cell<bool>,
    /// The window is closed, but the music goes on.
    away: bool,
    stop: Arc<AtomicBool>,
    watch: Vec<Watch>,
    pointer: (i32, i32),
}

fn key(a: &Album) -> String {
    format!("{}\n{}", plain(&a.title), plain(&a.artist))
}
fn film(path: &str) -> bool {
    Kind::of(path, false) == Kind::Video
}
fn songs(n: usize) -> String {
    plural(n as u64, "song", "songs", ["utwór", "utwory", "utworów"])
}
/// Two colours that belong to a name, for a cover that nobody has made.
fn hues(seed: &str) -> (Color, Color) {
    let h = seed.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    const V: [(u32, u32); 7] = [(0xff8a5c, 0xe0457b), (0x6f8bff, 0x7a3ff0), (0x2fc6a4, 0x1c7fb8), (0xffb84d, 0xf0603e), (0xe86bd0, 0x7446e8), (0x58b7ff, 0x3557e0), (0x8fcf5a, 0x2a9a7a)];
    let v = V[(h % 7) as usize];
    (rgb(v.0), rgb(v.1))
}
fn blank(p: &Painter, r: Rect, q: f32, seed: &str, glyph: char) {
    let (a, b) = hues(seed);
    p.fill_gradient(r, q, &[(0.0, a), (1.0, b)], false);
    p.icon(glyph, r, r.w.min(r.h) * 0.34, Color::WHITE.alpha(0.75));
}
fn edge(p: &Painter, r: Rect, q: f32, dark: bool) {
    p.stroke(r.inset(0.5, 0.5), q - 0.5, 1.0, if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) });
}
/// A button that is only its sign.
fn knob(t: &mut Sheet, c: (f32, f32), size: f32, glyph: char, name: &str, on: bool, act: Act) {
    let r = rect(c.0 - 17.0, c.1 - 17.0, 34.0, 34.0);
    let col = if on { t.c.accent } else { t.c.text };
    t.icon(glyph, r, size, col);
    t.place(r, name, 17.0, act);
}

impl Player {
    fn roots(&self) -> Vec<String> {
        let own = [Known::Music, Known::Videos].into_iter().filter(|_| self.k.own).filter_map(folder::known);
        own.chain(self.k.more.iter().cloned()).collect()
    }
    fn keep(&mut self) {
        self.k.at = self.at;
        let _ = store::save(&dir().join("player.json"), &self.k);
    }
    fn keep_soon(&self, f: &Face) {
        f.timer(SAVE, Some(1200));
    }
    fn save_all(&self) {
        let s: String = self.all.iter().filter(|o| !o.out).map(|o| o.t.line() + "\n").collect();
        util::thread("tunes", move || _ = store::write_atomic(&dir().join("library.txt"), s.as_bytes()));
    }
    /// Look for what is new, on a thread.
    fn scan(&mut self, e: &Env, f: &Face) {
        if self.looking {
            self.again = true;
            return;
        }
        self.looking = true;
        let known: HashMap<String, Tune> = self.all.iter().filter(|o| !o.out).map(|o| (o.t.path.clone(), o.t.clone())).collect();
        let (roots, stop, link, h) = (self.roots(), self.stop.clone(), e.link.clone(), f.h());
        util::thread("scan", move || {
            util::gently();
            let on = || !stop.load(SeqCst);
            let started = Instant::now();
            let picture = |i: &Item| i.kind == Kind::Image && ["cover", "folder", "front", "album"].contains(&util::file_stem(&i.name).to_lowercase().as_str());
            let Some(items) = library::walk_for(&roots, on, |i| matches!(i.kind, Kind::Audio | Kind::Video) || picture(i)) else { return };
            let (pics, items): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| i.kind == Kind::Image);
            let pics: HashMap<String, String> = pics.into_iter().filter_map(|i| Some((i.path.rsplit_once('\\')?.0.to_string(), i.name))).collect();
            let there: HashSet<&str> = items.iter().map(|i| i.path.as_str()).collect();
            // A disk that is not plugged in has not lost its songs.
            let far: Vec<String> = roots.iter().filter(|r| !std::path::Path::new(r).is_dir()).map(|r| r.to_lowercase()).collect();
            let gone: Vec<String> = known.keys().filter(|p| !there.contains(p.as_str()) && !far.iter().any(|a| p.to_lowercase().starts_with(a.as_str()))).cloned().collect();
            let (mut some, mut last, mut n) = (vec![], Instant::now(), 0);
            for i in &items {
                if !on() {
                    return;
                }
                let pic = i.path.rsplit_once('\\').and_then(|p| pics.get(p.0)).filter(|_| i.kind == Kind::Audio).cloned().unwrap_or_default();
                match known.get(&i.path) {
                    Some(t) if (t.size, t.modified) == (i.size, i.modified) => {
                        if t.pic != pic {
                            some.push(Tune { pic, ..t.clone() });
                        }
                    }
                    _ => {
                        some.push(Tune { pic, ..library::tune(i) });
                        n += 1;
                    }
                }
                if last.elapsed() > Duration::from_millis(700) {
                    let v = std::mem::take(&mut some);
                    tell::<Player>(&link, h, move |b, _, f| {
                        b.found(v, &[]);
                        b.arrange(f);
                    });
                    last = Instant::now();
                }
            }
            if std::env::var_os("RANCOR_TEST").is_some() {
                println!("{n} of {} looked at in {:?}", items.len(), started.elapsed());
            }
            tell::<Player>(&link, h, move |b, e, f| {
                b.looking = false;
                if !some.is_empty() || !gone.is_empty() || n > 0 {
                    b.found(some, &gone);
                    b.arrange(f);
                    b.save_all();
                }
                if std::mem::take(&mut b.again) {
                    b.scan(e, f);
                }
            });
        });
    }
    fn found(&mut self, v: Vec<Tune>, gone: &[String]) {
        for t in v {
            self.put(t, false);
        }
        if !gone.is_empty() {
            let gone: HashSet<&String> = gone.iter().collect();
            self.all.retain(|o| !gone.contains(&o.t.path));
            self.ids = self.all.iter().enumerate().map(|(i, o)| (o.t.path.clone(), i as u32)).collect();
        }
        let v: Vec<Tune> = self.all.iter().map(|o| o.t.clone()).collect();
        self.albums = albums(&v, (0..v.len() as u32).filter(|i| !self.all[*i as usize].out));
        let mut who: HashMap<String, (String, Vec<usize>, usize)> = HashMap::new();
        for o in self.all.iter().filter(|o| !o.out && !o.t.film && !o.t.owner().is_empty()) {
            who.entry(plain(o.t.owner())).or_insert_with(|| (o.t.owner().into(), vec![], 0)).2 += 1;
        }
        for (i, a) in self.albums.iter().enumerate() {
            if let Some(w) = who.get_mut(&plain(&a.artist)) {
                w.1.push(i);
            }
        }
        self.artists = who.into_values().collect();
        self.artists.order_key(|a| plain(&a.0));
    }
    fn put(&mut self, t: Tune, out: bool) -> u32 {
        match self.ids.get(&t.path) {
            Some(i) => {
                self.all[*i as usize] = One { t, out };
                *i
            }
            None => {
                let i = self.all.len() as u32;
                self.ids.insert(t.path.clone(), i);
                self.all.push(One { t, out });
                i
            }
        }
    }
    fn tune(&self, path: &str) -> Option<&Tune> {
        self.ids.get(path).map(|i| &self.all[*i as usize].t)
    }
    fn now(&self) -> Option<&Tune> {
        self.tune(self.k.queue.now()?)
    }
    /// Files from elsewhere are known from now on.
    fn meet(&mut self, paths: &[String]) {
        for p in paths {
            if !self.ids.contains_key(p) {
                if let Some(i) = folder::one(p) {
                    self.put(library::tune(&i), true);
                }
            }
        }
    }
    fn arrange(&mut self, f: &mut Face) {
        let typed = f.text(FIND).to_string();
        let ok = |i: &u32| {
            let o = &self.all[*i as usize];
            !o.out && !o.t.film && (typed.trim().is_empty() || fits(&o.t, &typed))
        };
        let of = |v: &[String]| -> Vec<u32> { v.iter().filter_map(|p| self.ids.get(p).copied()).collect() };
        let mut v: Vec<u32> = match &self.tab {
            Tab::Songs => (0..self.all.len() as u32).filter(ok).collect(),
            Tab::Loved => (0..self.all.len() as u32).filter(ok).filter(|i| self.k.loved.contains(&self.all[*i as usize].t.path)).collect(),
            Tab::Album(k) => self.albums.iter().find(|a| key(a) == *k).map(|a| a.tunes.clone()).unwrap_or_default(),
            Tab::Artist(n) => (0..self.all.len() as u32).filter(ok).filter(|i| plain(self.all[*i as usize].t.owner()) == *n).collect(),
            Tab::List(i) => self.k.lists.get(*i).map(|l| of(&l.list)).unwrap_or_default(),
            Tab::Now => of(&self.k.queue.list),
            _ => vec![],
        };
        let t = |i: &u32| &self.all[*i as usize].t;
        let sort = if matches!(self.tab, Tab::Artist(_)) { Sort::Album } else { self.k.sort };
        if matches!(self.tab, Tab::Songs | Tab::Loved | Tab::Artist(_)) {
            match sort {
                Sort::Title => v.order_key(|i| plain(&t(i).title)),
                Sort::Artist => v.order_key(|i| (plain(t(i).owner()), plain(&t(i).album), t(i).disc, t(i).track, plain(&t(i).title))),
                Sort::Album => v.order_key(|i| (t(i).album.is_empty(), plain(&t(i).album), t(i).disc, t(i).track, plain(&t(i).title))),
                Sort::New => v.order_key(|i| std::cmp::Reverse(t(i).modified)),
            }
        }
        self.rows = v;
        self.picks.clear();
        (self.lead, self.over) = (None, None);
        f.fresh = true;
    }
    fn go_tab(&mut self, f: &mut Face, t: Tab, back: bool) {
        if self.tab == t {
            return;
        }
        let deep = matches!(t, Tab::Album(_) | Tab::Artist(_) | Tab::Now);
        let old = std::mem::replace(&mut self.tab, t);
        if deep && !back {
            self.from.push(old);
        } else if !back {
            self.from.clear();
        }
        f.set(FIND, "");
        f.no_focus();
        self.arrange(f);
        f.rewind();
    }
    fn paths(&self, on: &On) -> Vec<String> {
        let of = |v: &[u32]| v.iter().map(|i| self.all[*i as usize].t.path.clone()).collect::<Vec<_>>();
        match on {
            On::Rows => {
                let v: Vec<u32> = if self.picks.is_empty() {
                    self.lead.and_then(|l| self.rows.get(l).copied()).into_iter().collect()
                } else {
                    self.picks.iter().filter_map(|i| self.rows.get(*i).copied()).collect()
                };
                of(&v)
            }
            On::Album(k) => self.albums.iter().find(|a| key(a) == *k).map(|a| of(&a.tunes)).unwrap_or_default(),
            On::Artist(n) => {
                let mut v: Vec<u32> = (0..self.all.len() as u32).filter(|i| !self.all[*i as usize].out && !self.all[*i as usize].t.film && plain(self.all[*i as usize].t.owner()) == *n).collect();
                v.order_key(|i| {
                    let t = &self.all[*i as usize].t;
                    (t.year, plain(&t.album), t.disc, t.track)
                });
                of(&v)
            }
        }
    }
    /// The file whose picture is the cover of this one.
    fn cover(&self, t: &Tune) -> Item {
        let (path, kind) = if t.pic.is_empty() { (t.path.clone(), if t.film { Kind::Video } else { Kind::Audio }) } else { (format!("{}\\{}", t.folder(), t.pic), Kind::Image) };
        Item { name: path.rsplit('\\').next().unwrap_or("").into(), path, kind, size: t.size, modified: t.modified, added: t.modified, hidden: false, from: None }
    }
    fn seed(t: &Tune) -> String {
        plain(if t.album.is_empty() { &t.title } else { &t.album })
    }

    // Playing.

    fn engine(&mut self, e: &Env, f: &Face) -> Result<&mut Engine> {
        if self.engine.is_none() {
            let (link, h) = (e.link.clone(), f.h());
            let x = Engine::new(move |w| hint::<Player>(&link, h, move |b, e, f| b.heard(e, f, w)))?;
            let v = if self.muted { 0.0 } else { self.k.loud as f64 };
            x.loud(v * v)?;
            self.engine = Some(x);
        }
        Ok(self.engine.as_mut().unwrap())
    }
    fn play_these(&mut self, e: &mut Env, f: &mut Face, v: Vec<String>, at: usize) {
        if v.is_empty() {
            return;
        }
        self.k.queue.play(v, at, util::local_now() as u64 ^ self.turn.wrapping_mul(0x9e3779b97f4a7c15));
        self.failed = 0;
        self.start(e, f, 0.0, true);
    }
    /// Begin with the one the queue is at.
    fn start(&mut self, e: &mut Env, f: &mut Face, at: f64, play: bool) {
        let Some(path) = self.k.queue.now().map(String::from) else { return };
        self.meet(std::slice::from_ref(&path));
        self.turn += 1;
        self.soon += 1;
        let (turn, h, link) = (self.turn, f.h(), e.link.clone());
        let card = self.card(&path);
        (self.at, self.len) = (at, self.tune(&path).map_or(0.0, |t| t.secs as f64));
        self.on = play;
        self.watching = card.film;
        self.fresh_song(e, f, &path);
        if self.engine(e, f).is_err() {
            return f.say(tr("That did not work"));
        }
        util::thread("open", move || {
            let r = play::ready(&path, &card);
            tell::<Player>(&link, h, move |b, e, f| {
                if b.turn != turn {
                    return;
                }
                let ok = r.and_then(|r| b.engine(e, f)?.start(r, at, play));
                if ok.is_err() {
                    return b.lost(e, f);
                }
                b.beat(f);
                b.prepare(e, f);
            });
        });
        f.fresh = true;
        self.keep_soon(f);
    }
    fn card(&self, path: &str) -> Card {
        let t = self.tune(path).cloned().unwrap_or_else(|| {
            let mut t = Tune { path: path.into(), film: film(path), ..Default::default() };
            t.guess();
            t
        });
        Card { cover: self.cover(&t).path, title: t.title, artist: t.artist, album: t.album, film: t.film }
    }
    /// What belongs to the one that begins: the words of a song, or those below a film.
    fn fresh_song(&mut self, e: &Env, f: &mut Face, path: &str) {
        (self.lyrics, self.line, self.words, self.size) = (None, 0, None, (0.0, 0.0));
        (self.own, self.within, self.read, self.voices) = (vec![], vec![], None, (vec![], 0));
        let (path, link, h, film) = (path.to_string(), e.link.clone(), f.h(), self.watching);
        f.bare = film;
        f.night = film;
        f.narrow = film;
        if !film {
            f.fill(false);
        }
        util::thread("words", move || {
            let base = path.rsplit_once('.').map_or(path.as_str(), |p| p.0);
            let read = |ext: &str| std::fs::read(format!("{base}.{ext}")).ok().map(|b| rancor_core::doc::Code::guess(&b).map_or(String::new(), |c| c.read(&b, util::old_text)));
            let said = if film { ["srt", "vtt"].iter().find_map(|x| read(x)).map(|s| subtitles(&s)) } else { None };
            let sung = if film { None } else { read("lrc").map(|s| Lyrics::parse(&s)).filter(|l| !l.is_empty()) };
            if said.is_some() || sung.is_some() {
                tell::<Player>(&link, h, move |b, _, f| {
                    if b.k.queue.now() == Some(path.as_str()) {
                        b.lyrics = sung;
                        if let Some(s) = said {
                            b.own = s;
                            b.read = Some(0).filter(|_| b.k.words);
                            b.beat(f);
                        }
                    }
                });
            }
        });
    }
    /// Open what comes next, so that it can begin without a gap.
    fn prepare(&mut self, e: &Env, f: &Face) {
        self.soon += 1;
        let (soon, h, link) = (self.soon, f.h(), e.link.clone());
        let next = self.k.queue.after().and_then(|i| self.k.queue.list.get(i)).filter(|p| !self.watching && !film(p)).cloned();
        let Some(path) = next else {
            if let Some(x) = &mut self.engine {
                let _ = x.follow(None);
            }
            return;
        };
        self.meet(std::slice::from_ref(&path));
        let card = self.card(&path);
        util::thread("open", move || {
            let r = play::ready(&path, &card).ok();
            hint::<Player>(&link, h, move |b, _, _| {
                if let Some(x) = b.engine.as_mut().filter(|_| b.soon == soon) {
                    let _ = x.follow(r);
                }
            });
        });
    }
    /// The queue is another one, but what plays goes on.
    fn queued(&mut self, e: &Env, f: &mut Face) {
        if self.engine.as_ref().is_some_and(|x| x.has()) {
            self.prepare(e, f);
        }
        if self.tab == Tab::Now {
            self.arrange(f);
        }
        self.keep_soon(f);
        f.fresh = true;
    }
    fn heard(&mut self, e: &mut Env, f: &mut Face, w: Heard) {
        let Some(x) = &mut self.engine else { return };
        match w {
            Heard::Moved(t) if x.is(t) => {
                if x.moved() {
                    if let Some(i) = self.k.queue.after() {
                        self.k.queue.at = i;
                    }
                    self.failed = 0;
                    let path = self.k.queue.now().unwrap_or("").to_string();
                    (self.at, self.len) = (0.0, self.tune(&path).map_or(0.0, |t| t.secs as f64));
                    self.fresh_song(e, f, &path);
                    self.prepare(e, f);
                    self.keep_soon(f);
                    f.fresh = true;
                }
            }
            Heard::Ended if x.has() => self.ended(e, f),
            Heard::Failed(t) if x.is(t) => self.lost(e, f),
            Heard::State => {
                let on = x.playing();
                if on != self.on {
                    self.on = on;
                    f.fresh = true;
                }
                let len = x.at().1;
                if len > 0.0 && (len - self.len).abs() > 0.5 {
                    self.len = len;
                    f.foot_fresh = true;
                }
                if self.watching && self.size == (0.0, 0.0) {
                    self.size = x.size();
                    if self.size.0 > 0.0 {
                        (self.within, self.voices) = (x.words(), x.voices());
                        if self.k.words && self.read.is_none() && !self.within.is_empty() {
                            self.read = Some(1);
                            let _ = x.read(Some(0));
                        }
                        f.fresh = true;
                    }
                }
                self.beat(f);
            }
            Heard::Next => self.go(e, f, 1),
            Heard::Prev => self.go(e, f, -1),
            Heard::Words(s) => {
                self.words = s;
                f.foot_fresh = true;
            }
            _ => {}
        }
    }
    /// It is played no more, or for the first time: look at the time only as long as something plays.
    fn beat(&mut self, f: &Face) {
        let fast = self.watching && self.read == Some(0) && !self.own.is_empty() || self.lyrics.is_some() && self.tab == Tab::Now && self.sing;
        f.timer(TICK, Some(if fast { 120 } else { 500 }).filter(|_| self.on && !self.away));
        play::awake(self.on && self.watching && !self.away);
        // Nobody sees it and nobody hears it: some time later it goes.
        f.timer(IDLE, Some(600_000).filter(|_| self.away && !self.on));
    }
    fn lost(&mut self, e: &mut Env, f: &mut Face) {
        self.failed += 1;
        let n = self.now().map_or(String::new(), |t| t.title.clone());
        f.say(tr("Windows cannot play “{}”").replace("{}", &n));
        match self.k.queue.after().filter(|_| !self.watching && self.failed < 5 && self.k.queue.again != Again::One) {
            Some(i) => {
                self.k.queue.at = i;
                self.start(e, f, 0.0, true);
            }
            None => {
                self.on = false;
                if self.watching {
                    self.leave(f);
                }
                self.beat(f);
                f.fresh = true;
            }
        }
    }
    fn ended(&mut self, e: &mut Env, f: &mut Face) {
        if self.watching {
            self.mark(true);
        }
        match self.k.queue.after() {
            Some(i) => {
                self.k.queue.at = i;
                self.start(e, f, 0.0, true);
            }
            None => {
                (self.on, self.at) = (false, 0.0);
                if let Some(x) = &mut self.engine {
                    x.stop();
                }
                if self.watching {
                    self.leave(f);
                }
                self.beat(f);
                f.fresh = true;
                if self.away {
                    e.wishes.push(Wish::Unroom(f.h()));
                }
            }
        }
    }
    fn go(&mut self, e: &mut Env, f: &mut Face, by: i32) {
        if self.watching {
            self.mark(false);
        }
        if by < 0 && self.at > 3.0 {
            return self.seek(f, 0.0);
        }
        match self.k.queue.step(by) {
            Some(i) => {
                self.k.queue.at = i;
                let at = self.k.queue.now().filter(|p| film(p)).map_or(0.0, |p| self.where_was(p));
                self.start(e, f, at, true);
            }
            None if by < 0 => self.seek(f, 0.0),
            None => self.ended(e, f),
        }
    }
    fn seek(&mut self, f: &mut Face, to: f64) {
        self.at = to.clamp(0.0, self.len.max(0.0));
        if let Some(x) = &self.engine {
            let _ = x.seek(self.at);
        }
        self.words = None;
        f.foot_fresh = true;
    }
    fn toggle(&mut self, e: &mut Env, f: &mut Face) {
        match &self.engine {
            Some(x) if x.has() => {
                self.on = !self.on;
                x.play(self.on);
                self.beat(f);
                if !self.on {
                    self.mark(false);
                    self.keep_soon(f);
                }
                f.fresh = true;
            }
            _ => {
                let at = self.at;
                self.start(e, f, at, true);
            }
        }
    }
    /// Where a film was left.
    fn where_was(&self, path: &str) -> f64 {
        self.k.films.get(path).filter(|s| !s.done).map_or(0.0, |s| (s.at - 3.0).max(0.0) as f64)
    }
    /// Remember how far the film is.
    fn mark(&mut self, over: bool) {
        if !self.watching || self.len <= 0.0 && !over {
            return;
        }
        let Some(p) = self.k.queue.now().map(String::from) else { return };
        let done = over || self.at > self.len * 0.95;
        if done || self.at > 20.0 || self.k.films.contains_key(&p) {
            self.k.films.insert(p, Seen { at: if done { 0.0 } else { self.at as f32 }, done, when: util::local_now() });
        }
    }
    fn watch_film(&mut self, e: &mut Env, f: &mut Face, path: &str, again: bool) {
        // The other parts of a series come after it.
        let mut v = vec![path.to_string()];
        if let (Some(ep), Some(d)) = (episode(path.rsplit('\\').next().unwrap_or("")), path.rsplit_once('\\')) {
            let mut more: Vec<((u16, u16), &str)> =
                self.all.iter().filter(|o| o.t.film && o.t.folder() == d.0).filter_map(|o| Some((episode(o.t.path.rsplit('\\').next()?)?, o.t.path.as_str()))).filter(|x| x.0 > ep).collect();
            more.order();
            v.extend(more.into_iter().map(|x| x.1.to_string()));
        }
        if !self.watching && !self.k.queue.list.is_empty() {
            self.music = Some((self.k.queue.clone(), self.at));
        }
        let at = if again { 0.0 } else { self.where_was(path) };
        self.k.queue = Queue::default();
        self.k.queue.play(v, 0, 0);
        self.speed = 100;
        self.start(e, f, at, true);
        f.timer(HIDE, Some(2600));
    }
    fn leave(&mut self, f: &mut Face) {
        self.mark(false);
        if let Some(x) = &mut self.engine {
            x.stop();
        }
        (self.watching, self.on) = (false, false);
        self.wide.set(false);
        (self.k.queue, self.at) = self.music.take().unwrap_or_default();
        self.len = self.now().map_or(0.0, |t| t.secs as f64);
        self.turn += 1;
        f.fill(false);
        (f.bare, f.night, f.narrow, f.fresh) = (false, false, false, true);
        f.timer(HIDE, None);
        win::cursor(Cursor::Arrow);
        self.beat(f);
        self.keep_soon(f);
    }
    fn open_files(&mut self, e: &mut Env, f: &mut Face, files: Vec<String>) {
        let mut v: Vec<String> = vec![];
        for p in files {
            if std::path::Path::new(&p).is_dir() {
                let mut i = library::walk_for(&[p], || true, |i| i.kind == Kind::Audio).unwrap_or_default();
                i.order_by(|a, b| natural(&a.path, &b.path));
                v.extend(i.into_iter().take(5000).map(|i| i.path));
            } else if matches!(Kind::of(&p, false), Kind::Audio | Kind::Video) {
                v.push(p);
            }
        }
        self.meet(&v);
        match v.first().cloned() {
            Some(p) if film(&p) => self.watch_film(e, f, &p, false),
            Some(_) => {
                v.retain(|p| !film(p));
                self.play_these(e, f, v, 0);
                self.go_tab(f, Tab::Now, false);
            }
            None => f.say(tr("There is nothing to play in it")),
        }
    }

    // What it looks like.

    fn row(&self, i: usize) -> Rect {
        let r = self.at_rows.get().r;
        rect(r.x, r.y + i as f32 * r.h, r.w, r.h)
    }
    fn at_row(&self, f: &Face, p: (f32, f32)) -> Option<usize> {
        if f.bare || f.busy() || f.stands(p.0, p.1) || self.rows.is_empty() {
            return None;
        }
        let (x, y) = f.scroll.inside(p.0, p.1)?;
        let r = self.at_rows.get().r;
        let i = ((y - r.y) / r.h.max(1.0)).floor();
        (x >= r.x && x < r.right() && i >= 0.0 && (i as usize) < self.rows.len()).then_some(i as usize)
    }
    fn spoil(&self, f: &mut Face, i: usize) {
        let r = self.row(i);
        f.scroll.spoil_part(r.y - 2.0, r.bottom() + 2.0);
    }
    fn draw_row(&self, p: &Painter, c: &Palette, i: usize) {
        let how = self.at_rows.get();
        let r = self.row(i);
        let t = &self.all[self.rows[i] as usize].t;
        let queue = self.tab == Tab::Now;
        let here = if queue { self.k.queue.at == i } else { !self.watching && self.k.queue.now() == Some(t.path.as_str()) };
        let on = self.picks.contains(&i) || self.picks.is_empty() && self.lead == Some(i);
        let over = self.over == Some(i);
        let light = |a: f32| c.wash(a);
        if on {
            p.fill(r.inset(0.0, 1.0), 9.0, c.accent.alpha(if c.dark { 0.30 } else { 0.16 }));
        } else if over {
            p.fill(r.inset(0.0, 1.0), 9.0, light(0.065));
        } else if i > 0 {
            p.fill(rect(r.x + if how.numbered { 46.0 } else { 62.0 }, r.y, r.w - 62.0, 1.0), 0.0, c.line.alpha(c.line.a * 0.6));
        }
        let mut x = r.x + 10.0;
        if how.numbered {
            let b = rect(x, r.y, 26.0, r.h);
            if over || here {
                p.icon(
                    if here && self.on {
                        if over {
                            g::PAUSE
                        } else {
                            g::VOLUME[2]
                        }
                    } else {
                        g::PLAY
                    },
                    b,
                    12.0,
                    if here { c.accent } else { c.text },
                );
            } else {
                p.text(&if t.track > 0 { t.track.to_string() } else { "·".into() }, b, style(13.0, 450, c.dim, Align::Center));
            }
            x += 40.0;
        } else {
            let b = rect(x, r.y + (r.h - 40.0) / 2.0, 40.0, 40.0);
            match self.faces.get(&self.cover(t).path) {
                Some(f) => p.image(f, b, 6.0, 1.0),
                None => blank(p, b, 6.0, &Self::seed(t), NOTE),
            }
            edge(p, b, 6.0, c.dark);
            if over || here {
                p.fill(b, 6.0, Color::BLACK.alpha(0.42));
                p.icon(
                    if here && self.on {
                        if over {
                            g::PAUSE
                        } else {
                            g::VOLUME[2]
                        }
                    } else {
                        g::PLAY
                    },
                    b,
                    14.0,
                    Color::WHITE,
                );
            }
            x += 54.0;
        }
        let loved = self.k.loved.contains(&t.path);
        let time = rect(r.right() - 66.0, r.y, 52.0, r.h);
        if t.secs > 0 {
            p.text(&date::countdown(t.secs as i64), time, style(12.5, 450, c.dim, Align::Right));
        }
        if loved {
            p.icon(HEART[1], rect(time.x - 16.0, r.y, 16.0, r.h), 11.0, c.accent);
        }
        let album = !how.numbered && !queue && r.w > 620.0;
        let end = time.x - 24.0;
        let w = if album { (r.w * 0.52).min(end - x) } else { end - x };
        let title = if here { c.accent } else { c.text };
        let single = how.numbered && matches!(self.tab, Tab::Album(_)) && plain(&t.artist) == plain(t.owner()) || t.artist.is_empty();
        if single {
            p.text(&t.title, rect(x, r.y, w, r.h), style(13.5, if here { 600 } else { 500 }, title, Align::Left));
        } else {
            p.text(&t.title, rect(x, r.cy() - 17.0, w, 18.0), style(13.5, if here { 600 } else { 500 }, title, Align::Left));
            p.text(&t.artist, rect(x, r.cy() + 1.0, w, 16.0), style(12.0, 400, c.dim, Align::Left));
        }
        if album {
            p.text(&t.album, rect(x + w + 14.0, r.y, end - x - w - 14.0, r.h), style(12.5, 400, c.dim, Align::Left));
        }
        if let Some(to) = self.down.as_ref().and_then(|d| d.to) {
            let y = if to <= self.down.as_ref().unwrap().i { self.row(to).y } else { self.row(to).bottom() };
            if (y - r.y).abs() < 1.0 || (y - r.bottom()).abs() < 1.0 {
                p.fill(rect(r.x + 4.0, y - 1.25, r.w - 8.0, 2.5), 1.25, c.accent);
            }
        }
    }
    fn put_rows(&self, t: &mut Sheet, r: Rect, numbered: bool) {
        self.at_rows.set(Rows { r, numbered });
        t.reach(r.y + r.h * self.rows.len() as f32 + 10.0);
    }
    /// Pictures side by side with words below. Answers how high they are together.
    fn cards(&self, t: &mut Sheet, y: f32, wide: f32, shape: f32, v: Vec<Tile>) -> f32 {
        let w = t.area.w - 48.0;
        let gap = 18.0;
        let n = ((w + gap) / (wide + gap)).round().max(1.0);
        let cw = (w + gap) / n - gap;
        let ph = (cw * shape).round();
        let high = ph + 56.0;
        let rows = v.len().div_ceil(n as usize);
        let c = t.c;
        for (i, k) in v.into_iter().enumerate() {
            let r = rect((24.0 + (i as f32 % n).floor() * (cw + gap)).round(), y + (i as f32 / n).floor() * high, cw.round(), ph);
            let q = if k.round { r.w / 2.0 } else { 10.0 };
            let (seed, glyph) = (k.seed, k.glyph);
            t.draw(r, move |p| {
                if !k.round {
                    p.fill(r.offset(0.0, 2.0).inset(0.5, 0.5), q, Color::BLACK.alpha(0.16));
                }
                blank(p, r, q, &seed, glyph);
            });
            t.art(&k.cover, r, q, 400);
            let (note, far) = (k.note, k.far);
            t.draw(r, move |p| {
                if !note.is_empty() {
                    let nw = p.measure(&note, 11.5, 600) + 14.0;
                    let b = rect(r.right() - nw - 7.0, r.bottom() - 28.0, nw, 20.0);
                    p.fill(b, 6.0, Color::BLACK.alpha(0.62));
                    p.text(&note, b, style(11.5, 600, Color::WHITE, Align::Center));
                }
                if let Some(v) = far {
                    let l = rect(r.x + 8.0, r.bottom() - 6.0, r.w - 16.0, 3.0);
                    p.fill(l, 1.5, Color::WHITE.alpha(0.35));
                    p.fill(rect(l.x, l.y, (l.w * v).max(3.0), l.h), 1.5, c.accent);
                }
                edge(p, r, q, c.dark);
            });
            let center = k.round;
            let line = |t: &mut Sheet, s: &str, r: Rect, size, weight, col| if center { t.center(s, r, size, weight, col) } else { t.text(s, r, size, weight, col) };
            line(t, &k.title, rect(r.x, r.bottom() + 8.0, r.w, 18.0), 13.0, 600, c.text);
            line(t, &k.sub, rect(r.x, r.bottom() + 26.0, r.w, 16.0), 12.0, 400, c.dim);
            t.place(rect(r.x - 6.0, r.y - 6.0, r.w + 12.0, high - 4.0), &k.title, 14.0, k.act);
        }
        rows as f32 * high
    }
    fn album_tile(&self, a: &Album) -> Tile {
        let t = &self.all[a.tunes[0] as usize].t;
        let who = if a.artist.is_empty() { tr("Several artists").to_string() } else { a.artist.clone() };
        Tile { cover: self.cover(t), seed: Self::seed(t), glyph: NOTE, title: a.title.clone(), sub: who, note: String::new(), far: None, round: false, act: Act::Tab(Tab::Album(key(a))) }
    }
    fn film_tile(&self, t: &Tune) -> Tile {
        let s = self.k.films.get(&t.path);
        let left = s.filter(|s| !s.done && t.secs > 0).map(|s| (s.at / t.secs as f32).clamp(0.02, 1.0));
        let sub = match s {
            Some(s) if s.done => tr("Watched").into(),
            Some(s) if t.secs > 0 => tr("{} left").replace("{}", &length((t.secs as f32 - s.at).max(0.0) as u32)),
            _ => t.folder().rsplit('\\').next().unwrap_or("").to_string(),
        };
        Tile {
            cover: self.cover(t),
            seed: plain(&t.title),
            glyph: FILM,
            title: t.title.clone(),
            sub,
            note: if t.secs > 0 { date::countdown(t.secs as i64) } else { String::new() },
            far: left,
            round: false,
            act: Film(t.path.clone()),
        }
    }
    /// The top of an album, an artist or a list. Answers where the rest begins.
    #[allow(clippy::too_many_arguments)]
    fn top(&self, t: &mut Sheet, of: Option<&Tune>, round: bool, title: &str, sub: &str, link: Option<Act>, more: Option<Act>) -> f32 {
        let c = t.c;
        let s = if t.area.w > 620.0 { 176.0 } else { 120.0 };
        let r = rect(24.0, 10.0, s, s);
        let q = if round { s / 2.0 } else { 14.0 };
        let seed = of.map_or(plain(title), Self::seed);
        t.draw(r, move |p| {
            p.fill(r.offset(0.0, 4.0), q, Color::BLACK.alpha(0.20));
            blank(p, r, q, &seed, if round { g::PERSON } else { NOTE });
        });
        if let Some(o) = of {
            t.art(&self.cover(o), r, q, 480);
        }
        t.draw(r, move |p| edge(p, r, q, c.dark));
        let x = r.right() + 24.0;
        let w = t.area.w - x - 24.0;
        let high = t.sh.measure(title, 26.0, 700, Some(w)).1.min(68.0);
        let mut y = r.bottom() - 46.0 - 26.0 - high - 6.0;
        t.put(title, rect(x, y, w, high + 2.0), TextStyle { wrap: true, ..style(26.0, 700, c.text, Align::Left) });
        y += high + 6.0;
        let sw = t.wide(sub, 13.5, 500).min(w);
        t.text(sub, rect(x, y, w, 20.0), 13.5, 500, if link.is_some() { c.accent } else { c.dim });
        if let Some(a) = link {
            t.place(rect(x - 6.0, y - 3.0, sw + 12.0, 26.0), sub, 8.0, a);
        }
        let y = r.bottom() - 34.0;
        if !self.rows.is_empty() {
            let b = t.small((x, y), Some(g::PLAY), tr("Play"), Look::Strong, All(false));
            let mut end = b.right();
            if self.rows.len() > 1 {
                end = t.small((b.right() + 8.0, y), Some('\u{E8B1}'), tr("Mix"), Look::Plain, All(true)).right();
            }
            if let Some(a) = more {
                let m = rect(end + 8.0, y, 30.0, 30.0);
                t.fill(m, 15.0, c.well);
                t.icon(g::MORE, m, 13.0, c.text);
                t.place(m, tr("More"), 15.0, a);
            }
        }
        r.bottom() + 22.0
    }
    fn films(&self, t: &mut Sheet) {
        let typed = t.typed(FIND).to_string();
        let mut v: Vec<&Tune> = self.all.iter().filter(|o| !o.out && o.t.film && (typed.trim().is_empty() || fits(&o.t, &typed))).map(|o| &o.t).collect();
        if v.is_empty() {
            return self.none(t, FILM, tr("No films here yet"), tr("Everything in your Videos folder is shown here. You can add other folders."));
        }
        v.order_by(|a, b| natural(&a.title.to_lowercase(), &b.title.to_lowercase()));
        let c = t.c;
        let mut y = 6.0;
        let mut begun: Vec<&Tune> = v.iter().copied().filter(|t| self.k.films.get(&t.path).is_some_and(|s| !s.done)).collect();
        if !begun.is_empty() && typed.is_empty() {
            begun.order_key(|t| std::cmp::Reverse(self.k.films[&t.path].when));
            begun.truncate(4);
            t.text(tr("Go on watching"), rect(24.0, y, 400.0, 26.0), 17.0, 700, c.text);
            y += 38.0 + self.cards(t, y + 38.0, 230.0, 0.5625, begun.into_iter().map(|t| self.film_tile(t)).collect()) + 6.0;
            t.text(tr("All films"), rect(24.0, y, 400.0, 26.0), 17.0, 700, c.text);
            y += 38.0;
        }
        let h = self.cards(t, y, 230.0, 0.5625, v.into_iter().map(|t| self.film_tile(t)).collect());
        t.reach(y + h);
    }
    fn none(&self, t: &mut Sheet, glyph: char, title: &str, sub: &str) {
        if !t.typed(FIND).is_empty() {
            return t.empty(g::SEARCH, nothing(), "");
        }
        if self.looking && self.all.is_empty() {
            return t.empty(glyph, tr("Looking for your music and films…"), "");
        }
        t.empty(glyph, title, sub);
        if matches!(self.tab, Tab::Songs | Tab::Albums | Tab::Artists | Tab::Films) {
            let a = t.area;
            t.button(rect(a.cx() - 80.0, t.y + 12.0, 160.0, 34.0), None, tr("Add a folder…"), Look::Strong, Add);
        }
    }
    fn page_now(&self, t: &mut Sheet) {
        let c = t.c;
        let a = t.area;
        let Some(now) = self.now() else { return t.empty(NOTE, tr("Nothing plays"), tr("Choose a song, or drop files here.")) };
        let wide = a.w > 700.0;
        let s = if wide { (a.w * 0.36).min(a.h - 130.0).clamp(150.0, 380.0) } else { 170.0 };
        let left = if wide { a.w * 0.44 } else { a.w };
        let r = rect(((left - s) / 2.0).max(24.0).round(), if wide { ((a.h - s - 90.0) / 2.0).clamp(10.0, 120.0) } else { 6.0 }, s, s);
        let seed = Self::seed(now);
        t.draw(r, move |p| {
            for i in 0..5 {
                let d = i as f32;
                p.fill(r.inset(-d * 3.0, -d * 3.0).offset(0.0, 8.0), 16.0 + d * 3.0, Color::BLACK.alpha(0.055));
            }
            blank(p, r, 16.0, &seed, NOTE);
        });
        t.art(&self.cover(now), r, 16.0, 760);
        t.draw(r, move |p| edge(p, r, 16.0, c.dark));
        let l = rect(24.0, 0.0, left - 48.0, 0.0);
        t.center(&now.title, rect(l.x, r.bottom() + 18.0, l.w, 28.0), 20.0, 700, c.text);
        let by = match (now.artist.is_empty(), now.album.is_empty()) {
            (false, false) => format!("{} – {}", now.artist, now.album),
            _ => format!("{}{}", now.artist, now.album),
        };
        t.center(&by, rect(l.x, r.bottom() + 46.0, l.w, 20.0), 13.5, 450, c.dim);
        let (x, w, mut y) = if wide { (left, a.w - left - 20.0, 4.0) } else { (24.0, a.w - 48.0, r.bottom() + 84.0) };
        if self.lyrics.is_some() {
            t.choice(rect(x + 10.0, y, 230.0, 32.0), vec![(tr("Queue").into(), !self.sing, Words(false)), (tr("Words").into(), self.sing, Words(true))]);
        } else {
            t.text(tr("Queue"), rect(x + 10.0, y, w, 32.0), 16.0, 650, c.text);
        }
        y += 42.0;
        match self.lyrics.as_ref().filter(|_| self.sing) {
            Some(l) => {
                self.at_rows.set(Rows::default());
                // A few lines around the one that is sung.
                let v = l.lines();
                let from = self.line.saturating_sub(3);
                for (i, (_, s)) in v.iter().enumerate().skip(from).take(9) {
                    let on = i == self.line;
                    let h = t.para(s, (x + 10.0, y), w - 20.0, 21.0, 700, if on { c.text } else { c.faint.alpha(c.faint.a * if i < self.line { 0.6 } else { 1.0 }) });
                    y += h + 12.0;
                }
            }
            None => self.put_rows(t, rect(x, y, w, 52.0), false),
        }
    }
    fn film_foot(&self, t: &mut Sheet) {
        let a = t.area;
        let c = t.c;
        let at = self.pull.unwrap_or(self.at);
        let y = a.y + 24.0;
        t.right(&date::countdown(at as i64), rect(a.x + 8.0, y - 10.0, 58.0, 20.0), 12.0, 500, c.dim);
        t.text(&format!("−{}", date::countdown((self.len - at).max(0.0) as i64)), rect(a.right() - 64.0, y - 10.0, 58.0, 20.0), 12.0, 500, c.dim);
        t.scrub(rect(a.x + 68.0, y - 11.0, a.w - 136.0, 22.0), tr("Time"), if self.len > 0.0 { (at / self.len) as f32 } else { 0.0 }, TIME);
        let y = a.y + 58.0;
        let m = a.cx();
        knob(t, (m, y), 22.0, if self.on { g::PAUSE } else { g::PLAY }, if self.on { tr("Pause") } else { tr("Play") }, false, Toggle);
        knob(t, (m - 48.0, y), 17.0, '\u{ED3C}', tr("Back 10 seconds"), false, Leap(-10.0));
        knob(t, (m + 48.0, y), 17.0, '\u{ED3D}', tr("Forward 30 seconds"), false, Leap(30.0));
        if self.k.queue.list.len() > 1 {
            knob(t, (m - 92.0, y), 15.0, g::PREV, tr("Previous"), false, Go(-1));
            knob(t, (m + 92.0, y), 15.0, g::NEXT, tr("Next"), false, Go(1));
        }
        self.loudness(t, a.x + 14.0, y, 110.0);
        knob(t, (a.right() - 28.0, y), 15.0, if self.full() { '\u{E73F}' } else { g::FULL }, tr("Full screen"), false, Full);
        knob(t, (a.right() - 66.0, y), 16.0, '\u{E7F0}', tr("Words, sound and speed"), self.read.is_some(), FilmMenu);
    }
    fn full(&self) -> bool {
        self.stage.is_some() && self.wide.get()
    }
    fn loudness(&self, t: &mut Sheet, x: f32, y: f32, w: f32) {
        let v = if self.muted { 0.0 } else { self.k.loud };
        knob(t, (x + 17.0, y), 14.0, if v == 0.0 { g::MUTE } else { g::VOLUME[(v * 3.0).ceil().clamp(0.0, 3.0) as usize] }, tr("Mute"), false, Mute);
        t.scrub(rect(x + 34.0, y - 11.0, w, 22.0), tr("Volume"), v, LOUD);
    }
    fn menu(&self, on: On) -> Vec<Entry<Act>> {
        let v = self.paths(&on);
        if v.is_empty() {
            return vec![];
        }
        let loved = v.iter().all(|p| self.k.loved.contains(p));
        let mut lists: Vec<Entry<Act>> = self.k.lists.iter().enumerate().map(|(i, l)| entry(LIST, &l.name, "", ToList(on.clone(), i))).collect();
        if !lists.is_empty() {
            lists.push(Entry::Line);
        }
        lists.push(entry(g::ADD, tr("New list…"), "", NewList(on.clone())));
        let mut m = vec![entry(g::PLAY, tr("Play"), "Enter", Of(on.clone(), false))];
        if v.len() > 1 {
            m.push(entry('\u{E8B1}', tr("Play mixed"), "", Of(on.clone(), true)));
        }
        m.extend([
            entry('\u{E8E4}', tr("Play next"), "", Next(on.clone())),
            entry(LIST, tr("Play at the end"), "", Last(on.clone())),
            Entry::Line,
            entry(HEART[loved as usize], if loved { tr("No favourite any more") } else { tr("Favourite") }, "", Love(on.clone())),
            sub(g::ADD, tr("Add to a list"), lists),
        ]);
        let one = (v.len() == 1).then(|| self.tune(&v[0])).flatten();
        if on == On::Rows {
            if matches!(self.tab, Tab::List(_) | Tab::Now) {
                m.push(entry(g::CLOSE, tr("Take out of this list"), "Del", Take));
            }
            if let Some(t) = one {
                m.push(Entry::Line);
                if let Some(a) = self.albums.iter().find(|a| a.tunes.iter().any(|i| self.all[*i as usize].t.path == t.path)).filter(|a| self.tab != Tab::Album(key(a))) {
                    m.push(entry(DISC, tr("To the album"), "", Act::Tab(Tab::Album(key(a)))));
                }
                if !t.owner().is_empty() && self.tab != Tab::Artist(plain(t.owner())) {
                    m.push(entry(g::PERSON, tr("To the artist"), "", Act::Tab(Tab::Artist(plain(t.owner())))));
                }
            }
        }
        m.push(Entry::Line);
        m.push(entry(g::FOLDER, tr("Show in Files"), "", Show(on)));
        m
    }
    fn pick(&mut self, f: &mut Face, i: usize, range: bool, more: bool) {
        if range {
            let a = self.lead.unwrap_or(i);
            self.picks.extend(a.min(i)..=a.max(i));
        } else if more {
            if self.picks.is_empty() {
                self.picks.extend(self.lead);
            }
            if !self.picks.remove(&i) {
                self.picks.insert(i);
            }
            self.lead = Some(i);
        } else {
            self.picks.clear();
            self.lead = Some(i);
        }
        f.scroll.spoil();
    }
    fn play_row(&mut self, e: &mut Env, f: &mut Face, i: usize) {
        if self.tab == Tab::Now {
            // The rows are those of the queue that are still there.
            let path = self.all[self.rows[i] as usize].t.path.clone();
            if let Some(at) = self.k.queue.list.iter().enumerate().filter(|(_, p)| **p == path).map(|x| x.0).min_by_key(|x| x.abs_diff(i)) {
                self.k.queue.at = at;
                self.start(e, f, 0.0, true);
            }
            return;
        }
        let v = self.rows.iter().map(|i| self.all[*i as usize].t.path.clone()).collect();
        self.play_these(e, f, v, i);
    }
    fn watch(&mut self, e: &Env, f: &Face) {
        let h = f.h();
        self.watch = self
            .roots()
            .iter()
            .filter_map(|d| {
                let link = e.link.clone();
                folder::watch_deep(d, move || hint::<Player>(&link, h, |_, _, f| f.timer(SCAN, Some(2000))))
            })
            .collect();
    }
    /// The covers of the rows that can be seen.
    fn want(&mut self, e: &mut Env, f: &mut Face) {
        let how = self.at_rows.get();
        if f.bare || self.rows.is_empty() || how.numbered || how.r.h == 0.0 {
            return;
        }
        let (a, b) = f.scroll.alive();
        let from = ((a - how.r.y) / how.r.h).floor().max(0.0) as usize;
        let to = (((b - how.r.y) / how.r.h).ceil().max(0.0) as usize).min(self.rows.len());
        for i in from..to {
            let c = self.cover(&self.all[self.rows[i] as usize].t);
            #[allow(clippy::map_entry)]
            if !self.faces.contains_key(&c.path) {
                if let Some(b) = e.thumb(&c, 96) {
                    self.faces.insert(c.path, b);
                    // All rows of an album show it.
                    f.scroll.spoil();
                }
            }
        }
        if self.faces.len() > 600 {
            self.faces.clear();
        }
    }
    fn pointer_back(&mut self, f: &mut Face) {
        let _ = f.veil(false);
        f.timer(HIDE, Some(2600));
    }
}
/// How long something takes, in words.
fn length(secs: u32) -> String {
    let m = secs.div_ceil(60);
    match (m / 60, m % 60) {
        (0, m) => tr("{} min").replace("{}", &m.to_string()),
        (h, m) => tr("{h} h {m} min").replace("{h}", &h.to_string()).replace("{m}", &m.to_string()),
    }
}
/// A picture with words below it.
struct Tile {
    cover: Item,
    seed: String,
    glyph: char,
    title: String,
    sub: String,
    note: String,
    far: Option<f32>,
    round: bool,
    act: Act,
}

impl super::sheet::Acts for Act {}
impl Body for Player {
    type Act = Act;
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)> {
        let r = self.at_rows.get().r;
        if f.bare || self.rows.is_empty() || r.h < 1.0 {
            return None;
        }
        let (from, to) = f.scroll.alive();
        let at = |y: f32| (((y - r.y) / r.h).max(0.0) as usize).min(self.rows.len());
        let there = at(from)..at(to + r.h);
        let (room, k) = (f.room(), f.s.scale);
        let thing = |i: usize| {
            let t = &self.all[self.rows[i] as usize].t;
            let r = f.seen(self.row(i));
            let time = if t.secs > 0 { date::countdown(t.secs as i64) } else { String::new() };
            let love = if self.k.loved.contains(&t.path) { tr("Favourite") } else { "" };
            let name: Vec<&str> = [t.title.as_str(), &t.artist, &t.album, &time, love].into_iter().filter(|s| !s.is_empty()).collect();
            let on = self.picks.contains(&i) || self.picks.is_empty() && self.lead == Some(i);
            uia::Thing { hidden: r.bottom() < room.y || r.y > room.bottom(), ..uia::Thing::new(r.scale(k), name.join(", "), Role::Item(on)) }
        };
        Some((uia::Group { name: self.title(), r: room.scale(k), first: there.start, things: there.map(thing).collect(), ..Default::default() }, self.lead))
    }
    fn asked(&mut self, e: &mut Env, f: &mut Face, n: usize, a: &uia::Ask) -> bool {
        if n < self.rows.len() {
            let r = self.row(n);
            let _ = f.scroll.show(r.y - 12.0, r.bottom() + 12.0, None);
            self.pick(f, n, false, false);
            if *a == uia::Ask::Press {
                self.play_row(e, f, n);
            }
            f.fresh = true;
        }
        true
    }
    const WHICH: Which = Which::Player;
    const SIZE: (f32, f32) = (1120.0, 740.0);
    const LEAST: (f32, f32) = (720.0, 480.0);
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self> {
        let k: Kept = store::load(&dir().join("player.json"));
        let mut me = Player {
            all: vec![],
            ids: HashMap::new(),
            albums: vec![],
            artists: vec![],
            tab: Tab::Songs,
            from: vec![],
            rows: vec![],
            at_rows: Cell::default(),
            picks: BTreeSet::new(),
            lead: None,
            over: None,
            down: None,
            faces: HashMap::new(),
            panel: None,
            engine: None,
            turn: 0,
            soon: 0,
            on: false,
            at: if k.queue.list.is_empty() { 0.0 } else { k.at },
            len: 0.0,
            pull: None,
            muted: false,
            watching: false,
            speed: 100,
            stage: None,
            own: vec![],
            within: vec![],
            read: None,
            words: None,
            size: (0.0, 0.0),
            voices: (vec![], 0),
            lyrics: None,
            line: 0,
            sing: true,
            failed: 0,
            looking: false,
            again: false,
            away: false,
            music: None,
            wide: Cell::new(false),
            stop: Arc::default(),
            watch: vec![],
            pointer: (0, 0),
            k,
        };
        let text = store::read(&dir().join("library.txt")).unwrap_or_default();
        me.found(text.lines().filter_map(Tune::read).collect(), &[]);
        if me.all.iter().all(|o| o.t.film) && !me.all.is_empty() {
            me.tab = Tab::Films;
        }
        let q = me.k.queue.list.clone();
        me.meet(&q[me.k.queue.at.min(q.len())..(me.k.queue.at + 1).min(q.len())]);
        me.len = me.now().map_or(0.0, |t| t.secs as f64);
        me.arrange(f);
        me.scan(e, f);
        me.watch(e, f);
        me.open(e, f, what);
        Ok(me)
    }
    fn open(&mut self, e: &mut Env, f: &mut Face, what: &str) {
        self.away = false;
        self.beat(f);
        f.fresh = true;
        let (a, b) = what.split_once(' ').unwrap_or((what, ""));
        match a {
            "" => {}
            "songs" => self.go_tab(f, Tab::Songs, false),
            "loved" => self.go_tab(f, Tab::Loved, false),
            "albums" => self.go_tab(f, Tab::Albums, false),
            "artists" => self.go_tab(f, Tab::Artists, false),
            "films" => self.go_tab(f, Tab::Films, false),
            "now" => self.go_tab(f, Tab::Now, false),
            "seek" => self.seek(f, b.parse().unwrap_or(0.0)),
            "how" => println!(
                "on {} at {:.1} of {:.1}, {} of {}, {:?}, said {:?}/{:?}, size {:?}, voices {:?}, within {:?}",
                self.on,
                self.at,
                self.len,
                self.k.queue.at,
                self.k.queue.list.len(),
                self.now().map(|t| &t.title),
                said(&self.own, self.at),
                self.words,
                self.size,
                self.voices,
                self.within
            ),
            _ => self.open_files(e, f, what.split('\n').map(String::from).collect()),
        }
    }
    fn title(&self) -> String {
        if self.watching {
            return self.now().map_or(String::new(), |t| t.title.clone());
        }
        match &self.tab {
            Tab::Songs => tr("Songs").into(),
            Tab::Loved => tr("Favourites").into(),
            Tab::Albums => tr("Albums").into(),
            Tab::Artists => tr("Artists").into(),
            Tab::Films => tr("Films").into(),
            Tab::List(i) => self.k.lists.get(*i).map_or(String::new(), |l| l.name.clone()),
            Tab::Album(_) | Tab::Artist(_) | Tab::Now => String::new(),
        }
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let on = |t: &Tab| match (&self.tab, t) {
            (Tab::Album(_), Tab::Albums) | (Tab::Artist(_), Tab::Artists) => true,
            (a, b) => a == b,
        };
        let go = |glyph, name: &str, t: Tab| Row::go(glyph, name, on(&t), Act::Tab(t));
        let mut v = vec![
            go(g::VOLUME[2], tr("Playing now"), Tab::Now),
            Row::Gap,
            Row::Head(tr("Music").into()),
            go(NOTE, tr("Songs"), Tab::Songs),
            go(DISC, tr("Albums"), Tab::Albums),
            go(g::PERSON, tr("Artists"), Tab::Artists),
            go(HEART[0], tr("Favourites"), Tab::Loved),
            Row::Gap,
            Row::Head(tr("Films").into()),
            go(FILM, tr("Films"), Tab::Films),
            Row::Gap,
            Row::Head(tr("Lists").into()),
        ];
        v.extend(self.k.lists.iter().enumerate().map(|(i, l)| go(LIST, &l.name, Tab::List(i)).note(if l.list.is_empty() { String::new() } else { l.list.len().to_string() })));
        v.push(Row::go(g::ADD, tr("New list…"), false, NewList(On::Rows)));
        v
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let right = t.area.right() - 4.0;
        if self.watching {
            let b = rect(right - 34.0, 11.0, 34.0, 34.0);
            t.icon(g::CLOSE, b, 13.0, t.c.text);
            t.place(b, tr("Back to the library"), 17.0, Leave);
            return;
        }
        let w = (t.area.w * 0.28).clamp(130.0, 230.0);
        if !matches!(self.tab, Tab::Now | Tab::Album(_) | Tab::List(_)) {
            t.field(rect(right - w, 12.0, w, 32.0), FIND, tr("Search"), Some(g::SEARCH), 13.0);
            let x = t.tools(right - w - 10.0, 28.0, vec![(g::FOLDER, tr("Folders"), true, false, Setup)]) - 10.0;
            if matches!(self.tab, Tab::Songs | Tab::Loved) && x - t.area.x > 260.0 {
                let name = match self.k.sort {
                    Sort::Title => tr("By title"),
                    Sort::Artist => tr("By artist"),
                    Sort::Album => tr("By album"),
                    Sort::New => tr("Newest first"),
                };
                t.drop(rect(x - 140.0, 12.0, 140.0, 32.0), name, SortMenu);
            }
        }
        if matches!(self.tab, Tab::Album(_) | Tab::Artist(_) | Tab::Now) {
            let b = t.small((t.area.x - 6.0, 13.0), Some(g::BACK), tr("Back"), Look::Plain, Back);
            if self.tab == Tab::Now {
                let c = t.c.text;
                t.text(tr("Playing now"), rect(b.right() + 14.0, 0.0, 200.0, 56.0), 15.5, 650, c);
            }
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        self.at_rows.set(Rows::default());
        if self.watching {
            return;
        }
        let w = t.area.w - 40.0;
        match &self.tab {
            Tab::Now => self.page_now(t),
            Tab::Films => self.films(t),
            Tab::Albums => {
                let typed = t.typed(FIND).to_string();
                let v: Vec<Tile> = self.albums.iter().filter(|a| typed.is_empty() || plain(&format!("{} {}", a.title, a.artist)).contains(&plain(&typed))).map(|a| self.album_tile(a)).collect();
                if v.is_empty() {
                    return self.none(t, DISC, tr("No albums yet"), tr("Songs that say which album they are from stand together here."));
                }
                let h = self.cards(t, 8.0, 172.0, 1.0, v);
                t.reach(8.0 + h);
            }
            Tab::Artists => {
                let typed = t.typed(FIND).to_string();
                let v: Vec<Tile> = self
                    .artists
                    .iter()
                    .filter(|a| typed.is_empty() || plain(&a.0).contains(&plain(&typed)))
                    .map(|a| {
                        let one = a.1.first().map(|i| self.albums[*i].tunes[0] as usize).or_else(|| self.all.iter().position(|o| !o.t.film && plain(o.t.owner()) == plain(&a.0)));
                        let cover = one.map(|i| self.cover(&self.all[i].t)).unwrap();
                        Tile { cover, seed: plain(&a.0), glyph: g::PERSON, title: a.0.clone(), sub: songs(a.2), note: String::new(), far: None, round: true, act: Act::Tab(Tab::Artist(plain(&a.0))) }
                    })
                    .collect();
                if v.is_empty() {
                    return self.none(t, g::PERSON, tr("No artists yet"), tr("Everything in your Music folder is shown here. You can add other folders."));
                }
                let h = self.cards(t, 10.0, 150.0, 1.0, v);
                t.reach(10.0 + h);
            }
            Tab::Album(k) => {
                let Some(a) = self.albums.iter().find(|a| key(a) == *k) else { return t.empty(DISC, tr("This album is gone"), "") };
                let secs: u32 = a.tunes.iter().map(|i| self.all[*i as usize].t.secs).sum();
                let who = if a.artist.is_empty() { tr("Several artists").to_string() } else { a.artist.clone() };
                let link = (!a.artist.is_empty()).then(|| Act::Tab(Tab::Artist(plain(&a.artist))));
                let y = self.top(t, a.tunes.first().map(|i| &self.all[*i as usize].t), false, &a.title, &who, link, None);
                let mut s = vec![songs(a.tunes.len()), length(secs)];
                if a.year > 0 {
                    s.insert(0, a.year.to_string());
                }
                let c = t.c;
                let h = 42.0 * self.rows.len() as f32;
                self.put_rows(t, rect(20.0, y, w, 42.0), true);
                t.text(&s.join("  ·  "), rect(34.0, y + h + 10.0, w, 20.0), 12.5, 450, c.dim);
                t.reach(y + h + 44.0);
            }
            Tab::Artist(n) => {
                let Some(a) = self.artists.iter().find(|a| plain(&a.0) == *n) else { return t.empty(g::PERSON, tr("This artist is gone"), "") };
                let of = a.1.first().map(|i| &self.all[self.albums[*i].tunes[0] as usize].t).or_else(|| self.rows.first().map(|i| &self.all[*i as usize].t));
                let mut sub = songs(a.2);
                if !a.1.is_empty() {
                    sub = format!("{}, {sub}", plural(a.1.len() as u64, "album", "albums", ["album", "albumy", "albumów"]));
                }
                let mut y = self.top(t, of, true, &a.0, &sub, None, None);
                let c = t.c;
                if !a.1.is_empty() {
                    t.text(tr("Albums"), rect(24.0, y, 300.0, 26.0), 17.0, 700, c.text);
                    y += 38.0;
                    y += self.cards(
                        t,
                        y,
                        150.0,
                        1.0,
                        a.1.iter().map(|i| Tile { sub: Some(self.albums[*i].year).filter(|y| *y > 0).map_or(String::new(), |y| y.to_string()), ..self.album_tile(&self.albums[*i]) }).collect(),
                    ) + 6.0;
                    t.text(tr("Songs"), rect(24.0, y, 300.0, 26.0), 17.0, 700, c.text);
                    y += 34.0;
                }
                self.put_rows(t, rect(20.0, y, w, 52.0), false);
            }
            Tab::List(i) => {
                let Some(l) = self.k.lists.get(*i) else { return };
                let secs: u32 = self.rows.iter().map(|i| self.all[*i as usize].t.secs).sum();
                let sub =
                    if self.rows.is_empty() { tr("Empty playlist. Right-click songs elsewhere to add them here.").to_string() } else { format!("{}  ·  {}", songs(self.rows.len()), length(secs)) };
                let y = self.top(t, self.rows.first().map(|i| &self.all[*i as usize].t), false, &l.name, &sub, None, Some(ListMenu));
                if self.rows.is_empty() {
                    t.small((224.0_f32.min(t.area.w * 0.3), y - 56.0), Some(g::MORE), tr("More"), Look::Plain, ListMenu);
                }
                self.put_rows(t, rect(20.0, y, w, 52.0), false);
            }
            Tab::Songs | Tab::Loved => {
                if self.rows.is_empty() {
                    if self.tab == Tab::Loved {
                        return self.none(t, HEART[0], tr("No favourites yet"), tr("Songs with a heart are here."));
                    }
                    return self.none(t, NOTE, tr("No music here yet"), tr("Everything in your Music folder is shown here. You can add other folders."));
                }
                self.put_rows(t, rect(20.0, 2.0, w, 52.0), false);
            }
        }
    }
    fn behind(&self, p: &mut Painter, pal: &Palette) {
        let how = self.at_rows.get().r;
        if how.h == 0.0 {
            return;
        }
        let seen = p.view();
        let from = ((seen.y - how.y) / how.h).floor().max(0.0) as usize;
        let to = (((seen.bottom() - how.y) / how.h).ceil().max(0.0) as usize).min(self.rows.len());
        for i in from..to {
            self.draw_row(p, pal, i);
        }
    }
    fn foot(&self, _: &Env, _: f32) -> f32 {
        if self.now().is_some() {
            if self.watching {
                84.0
            } else {
                80.0
            }
        } else {
            0.0
        }
    }
    fn in_foot(&self, _: &Env, t: &mut Sheet) {
        if self.watching {
            return self.film_foot(t);
        }
        let Some(now) = self.now() else { return };
        let c = t.c;
        let a = t.area;
        let side = (a.w * 0.27).clamp(170.0, 290.0);
        let b = rect(a.x + 14.0, a.cy() - 26.0, 52.0, 52.0);
        let seed = Self::seed(now);
        t.draw(b, move |p| {
            p.fill(b.offset(0.0, 1.5), 8.0, Color::BLACK.alpha(0.18));
            blank(p, b, 8.0, &seed, NOTE);
        });
        t.art(&self.cover(now), b, 8.0, 160);
        t.draw(b, move |p| edge(p, b, 8.0, c.dark));
        let tx = b.right() + 12.0;
        let tw = side - 78.0 - 30.0;
        t.text(&now.title, rect(tx, a.cy() - 19.0, tw, 19.0), 13.5, 650, c.text);
        t.text(&now.artist, rect(tx, a.cy() + 1.0, tw, 17.0), 12.0, 400, c.dim);
        t.place(rect(a.x + 8.0, a.y + 7.0, side - 32.0, a.h - 14.0), tr("Playing now"), 12.0, Act::Tab(if self.tab == Tab::Now { Tab::Songs } else { Tab::Now }));
        let loved = self.k.loved.contains(&now.path);
        knob(t, (a.x + side - 6.0, a.cy()), 14.0, HEART[loved as usize], tr("Favourite"), loved, LoveNow);
        let w = (a.w - side * 2.0 - 40.0).min(480.0);
        let m = a.cx();
        let y = a.y + 27.0;
        knob(t, (m - 92.0, y), 14.0, '\u{E8B1}', tr("Mix"), self.k.queue.mixed, Mix);
        knob(t, (m - 46.0, y), 16.0, g::PREV, tr("Previous"), false, Go(-1));
        let p = rect(m - 18.0, y - 18.0, 36.0, 36.0);
        t.fill(p, 18.0, c.text);
        t.icon(if self.on { g::PAUSE } else { g::PLAY }, p, 15.0, if c.dark { rgb(0x1c1c1f) } else { Color::WHITE });
        t.place(p, if self.on { tr("Pause") } else { tr("Play") }, 18.0, Toggle);
        knob(t, (m + 46.0, y), 16.0, g::NEXT, tr("Next"), false, Go(1));
        let again = self.k.queue.again;
        knob(t, (m + 92.0, y), 14.0, if again == Again::One { '\u{E8ED}' } else { '\u{E8EE}' }, tr("Repeat"), again != Again::No, Repeat);
        let at = self.pull.unwrap_or(self.at);
        let l = rect(m - w / 2.0, a.y + 50.0, w, 22.0);
        t.right(&date::countdown(at as i64), rect(l.x - 4.0, l.y, 42.0, l.h), 11.5, 500, c.dim);
        t.text(&format!("−{}", date::countdown((self.len - at).max(0.0) as i64)), rect(l.right() - 38.0, l.y, 46.0, l.h), 11.5, 500, c.dim);
        t.scrub(rect(l.x + 40.0, l.y, l.w - 80.0, l.h), tr("Time"), if self.len > 0.0 { (at / self.len) as f32 } else { 0.0 }, TIME);
        let lw = (side - 60.0).min(118.0);
        self.loudness(t, a.right() - lw - 48.0, a.cy(), lw);
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.panel.as_ref().map(|p| if matches!(p, Panel::Setup) { 460.0 } else { 360.0 })
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let (x, w) = (t.area.x + 24.0, t.area.w - 48.0);
        let mut y = t.area.y + 20.0;
        match &self.panel {
            Some(Panel::Setup) => {
                t.text(tr("Where your music and films are"), rect(x, y, w, 26.0), 17.0, 650, c.text);
                y += 40.0;
                for d in self.roots() {
                    let r = rect(x, y, w, 38.0);
                    t.fill(r, 10.0, c.well);
                    t.icon(g::FOLDER, rect(r.x + 10.0, r.y, 20.0, r.h), 13.0, c.dim);
                    t.text(&d, rect(r.x + 38.0, r.y, r.w - 78.0, r.h), 13.0, 450, c.text);
                    let b = rect(r.right() - 34.0, r.y + 6.0, 26.0, 26.0);
                    t.icon(g::CLOSE, b, 10.0, c.dim);
                    t.place(b, tr("Do not look here"), 13.0, Away(d));
                    y += 44.0;
                }
                t.small((x, y + 4.0), Some(g::ADD), tr("Add a folder…"), Look::Plain, Add);
                y += 50.0;
                y += t.para(tr("Files stay in place and are not modified."), (x, y), w, 12.5, 400, c.dim) + 16.0;
                t.small_right(t.area.right() - 24.0, y, None, tr("Done"), Look::Strong, Done);
                t.reach(y + 52.0);
            }
            Some(Panel::Name(_, old)) => {
                t.text(if old.is_some() { tr("Another name") } else { tr("New list") }, rect(x, y, w, 26.0), 17.0, 650, c.text);
                y += 40.0;
                t.field(rect(x, y, w, 36.0), NAME, tr("Name"), None, 14.0);
                y += 54.0;
                let r = t.small_right(t.area.right() - 24.0, y, None, tr("Save"), Look::Strong, Named);
                t.small_right(r.x - 8.0, y, None, tr("Cancel"), Look::Plain, Done);
                t.reach(y + 52.0);
            }
            None => {}
        }
    }
    fn shut_panel(&mut self, _: &mut Env, f: &mut Face) {
        self.panel = None;
        f.no_focus();
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        match a {
            Act::Tab(t) => self.go_tab(f, t, false),
            Back => {
                let t = self.from.pop().unwrap_or(Tab::Songs);
                self.go_tab(f, t, true);
            }
            SortMenu => {
                let v = [(tr("By title"), Sort::Title), (tr("By artist"), Sort::Artist), (tr("By album"), Sort::Album), (tr("Newest first"), Sort::New)]
                    .map(|(n, s)| tick(self.k.sort == s, n, Act::Sort(s)))
                    .into();
                f.pop_under(e, &SortMenu, v)?;
            }
            Act::Sort(s) => {
                self.k.sort = s;
                self.arrange(f);
                self.keep_soon(f);
            }
            Setup => self.panel = Some(Panel::Setup),
            Add => {
                let (h, link) = (f.h(), e.link.clone());
                util::thread("folder", move || {
                    let p = crate::pick::folder();
                    tell::<Player>(&link, h, move |b, e, f| {
                        crate::win::focus(f.h());
                        if let Some(p) = p.filter(|p| !b.roots().contains(p)) {
                            b.k.more.push(p);
                            b.keep();
                            b.scan(e, f);
                            b.watch(e, f);
                        }
                    });
                });
            }
            Away(d) => {
                if self.k.more.contains(&d) {
                    self.k.more.retain(|m| *m != d);
                } else {
                    // One of those of Windows goes; the other becomes one of the user's own.
                    let other: Vec<String> = [Known::Music, Known::Videos].into_iter().filter_map(folder::known).filter(|x| *x != d).collect();
                    self.k.own = false;
                    self.k.more.splice(0..0, other);
                }
                self.keep();
                self.scan(e, f);
                self.watch(e, f);
            }
            Done => self.shut_panel(e, f),
            All(mixed) => {
                let v: Vec<String> = self.rows.iter().map(|i| self.all[*i as usize].t.path.clone()).collect();
                self.k.queue.mixed = mixed;
                let at = if mixed { util::local_now().unsigned_abs() as usize % v.len().max(1) } else { 0 };
                self.play_these(e, f, v, at);
            }
            Of(on, mixed) => {
                let v = self.paths(&on);
                if v.len() == 1 && on == On::Rows {
                    if let Some(i) = self.lead {
                        self.play_row(e, f, i);
                    }
                } else {
                    self.k.queue.mixed = mixed;
                    self.play_these(e, f, v, 0);
                }
            }
            Next(on) | Last(on) if self.k.queue.list.is_empty() => {
                let v = self.paths(&on);
                self.play_these(e, f, v, 0);
            }
            Next(on) => {
                let v = self.paths(&on);
                f.say(tr("{} next").replace("{}", &songs(v.len())));
                self.k.queue.next(v);
                self.queued(e, f);
            }
            Last(on) => {
                let v = self.paths(&on);
                f.say(tr("{} at the end").replace("{}", &songs(v.len())));
                self.k.queue.add(v);
                self.queued(e, f);
            }
            Love(on) => {
                let v = self.paths(&on);
                self.love(f, v);
            }
            LoveNow => {
                let v = self.k.queue.now().map(String::from).into_iter().collect();
                self.love(f, v);
            }
            ToList(on, i) => {
                let v = self.paths(&on);
                if let Some(l) = self.k.lists.get_mut(i) {
                    let new: Vec<String> = v.into_iter().filter(|p| !l.list.contains(p)).collect();
                    f.say(tr("{} added to “{l}”").replace("{}", &songs(new.len())).replace("{l}", &l.name));
                    l.list.extend(new);
                }
                self.keep_soon(f);
            }
            NewList(on) => {
                // From the side bar it begins empty.
                let v = if f.busy() || self.lead.is_some() || !self.picks.is_empty() || on != On::Rows { self.paths(&on) } else { vec![] };
                self.panel = Some(Panel::Name(v, None));
                f.set(NAME, "");
                f.go_to(NAME);
            }
            Rename => {
                if let Tab::List(i) = self.tab {
                    f.set(NAME, &self.k.lists[i].name);
                    f.go_to(NAME);
                    self.panel = Some(Panel::Name(vec![], Some(i)));
                }
            }
            Named => {
                let name = f.text(NAME).trim().to_string();
                if name.is_empty() {
                    return Ok(());
                }
                if let Some(Panel::Name(v, old)) = self.panel.take() {
                    match old {
                        Some(i) => self.k.lists[i].name = name,
                        None => {
                            self.k.lists.push(Mixtape { name, list: v });
                            self.go_tab(f, Tab::List(self.k.lists.len() - 1), false);
                        }
                    }
                }
                f.no_focus();
                self.keep();
            }
            ListMenu => f.pop_under(e, &ListMenu, vec![entry(g::EDIT, tr("Another name…"), "", Rename), entry(g::DELETE, tr("Delete this list"), "", Drop)])?,
            Drop => {
                if let Tab::List(i) = self.tab {
                    self.k.lists.remove(i);
                    self.go_tab(f, Tab::Songs, false);
                    self.keep();
                }
            }
            Take => {
                let mut v: Vec<usize> = if self.picks.is_empty() { self.lead.into_iter().collect() } else { self.picks.iter().copied().collect() };
                v.reverse();
                match self.tab {
                    Tab::List(l) => {
                        for i in v {
                            let p = &self.all[self.rows[i] as usize].t.path;
                            self.k.lists[l].list.retain(|q| q != p);
                        }
                        self.arrange(f);
                        self.keep_soon(f);
                    }
                    Tab::Now => {
                        for i in v {
                            if i != self.k.queue.at {
                                self.k.queue.take(i);
                            }
                        }
                        self.queued(e, f);
                    }
                    _ => {}
                }
            }
            Show(on) => {
                if let Some(p) = self.paths(&on).into_iter().next() {
                    e.wishes.push(Wish::Window(p));
                }
            }
            Film(p) => self.watch_film(e, f, &p, false),
            Again(p) => self.watch_film(e, f, &p, true),
            Act::Seen(p, on) => {
                if on {
                    self.k.films.insert(p, self::Seen { at: 0.0, done: true, when: util::local_now() });
                } else {
                    self.k.films.remove(&p);
                }
                self.keep_soon(f);
            }
            Toggle => self.toggle(e, f),
            Go(by) => self.go(e, f, by),
            Leap(by) => {
                let to = self.at + by;
                self.seek(f, to);
            }
            Mix => {
                self.k.queue.mix(util::local_now() as u64 ^ self.turn << 32);
                self.queued(e, f);
            }
            Repeat => {
                self.k.queue.again = match self.k.queue.again {
                    Again::No => Again::All,
                    Again::All => Again::One,
                    Again::One => Again::No,
                };
                self.queued(e, f);
            }
            Mute => {
                self.muted = !self.muted;
                self.loud();
            }
            Words(on) => self.sing = on,
            Leave => self.leave(f),
            Full => {
                self.wide.set(!f.full());
                f.fill(!f.full());
                self.pointer_back(f);
            }
            FilmMenu => {
                let mut v = vec![Entry::Head(tr("Words").into()), tick(self.read.is_none(), tr("None"), Read(None))];
                if !self.own.is_empty() {
                    v.push(tick(self.read == Some(0), tr("From the file beside it"), Read(Some(0))));
                }
                v.extend(self.within.iter().enumerate().map(|(i, n)| tick(self.read == Some(i + 1), if n.is_empty() { tr("In the film") } else { n }, Read(Some(i + 1)))));
                if self.voices.0.len() > 1 {
                    v.push(Entry::Line);
                    v.push(Entry::Head(tr("Sound").into()));
                    v.extend(self.voices.0.iter().enumerate().map(|(i, n)| tick(self.voices.1 == i, &if n.is_empty() { format!("{} {}", tr("Sound"), i + 1) } else { n.clone() }, Voice(i))));
                }
                v.push(Entry::Line);
                v.push(sub(g::SPEED, tr("Speed"), [50, 75, 100, 125, 150, 200].into_iter().map(|s| tick(self.speed == s, &format!("{}×", s as f32 / 100.0), Speed(s))).collect()));
                f.pop_under(e, &FilmMenu, v)?;
            }
            Voice(i) => {
                self.voices.1 = i;
                if let Some(x) = &self.engine {
                    x.voice(i)?;
                }
            }
            Read(which) => {
                (self.read, self.k.words, self.words) = (which, which.is_some(), None);
                if let Some(x) = &self.engine {
                    x.read(which.filter(|w| *w > 0).map(|w| w - 1))?;
                }
                self.beat(f);
                self.keep_soon(f);
            }
            Speed(s) => {
                self.speed = s;
                if let Some(x) = &self.engine {
                    x.speed(s as f64 / 100.0)?;
                }
            }
        }
        f.fresh = true;
        Ok(())
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face, id: u16) {
        if id == FIND {
            if matches!(self.tab, Tab::Artist(_)) {
                self.tab = Tab::Songs;
            }
            self.arrange(f);
            f.rewind();
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16) {
        if id == NAME {
            let _ = self.act(e, f, Named);
        } else if !self.rows.is_empty() {
            self.play_row(e, f, 0);
        }
    }
    fn slid(&mut self, _: &mut Env, f: &mut Face, id: u16, v: f32, done: bool) {
        // Only the bar at the bottom looks different.
        f.fresh = false;
        f.foot_fresh = true;
        if id == LOUD {
            (self.k.loud, self.muted) = (v, false);
            self.loud();
            if done {
                self.keep_soon(f);
            }
            return;
        }
        let to = v as f64 * self.len;
        self.pull = Some(to).filter(|_| !done);
        if done {
            self.seek(f, to);
        }
    }
    fn context(&mut self, _: &mut Env, f: &mut Face, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Act::Tab(Tab::Album(k))) => self.menu(On::Album(k)),
            Some(Act::Tab(Tab::Artist(k))) => self.menu(On::Artist(k)),
            Some(Act::Tab(Tab::List(i))) => {
                self.go_tab(f, Tab::List(i), false);
                vec![entry(g::EDIT, tr("Another name…"), "", Rename), entry(g::DELETE, tr("Delete this list"), "", Drop)]
            }
            Some(Film(p)) => {
                let s = self.k.films.get(&p).copied();
                let mut v = vec![entry(g::PLAY, if s.is_some_and(|s| !s.done) { tr("Go on watching") } else { tr("Play") }, "", Film(p.clone()))];
                if s.is_some_and(|s| !s.done) {
                    v.push(entry('\u{E72C}', tr("From the beginning"), "", Again(p.clone())));
                }
                let done = s.is_some_and(|s| s.done);
                v.push(entry(g::CHECK, if done { tr("Not watched yet") } else { tr("Watched") }, "", Act::Seen(p, !done)));
                v
            }
            _ => vec![],
        }
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        if self.watching {
            match *ev {
                Ev::Move(x, y) if (x, y) != self.pointer => {
                    self.pointer = (x, y);
                    self.pointer_back(f);
                }
                Ev::Press(Button::Left, x, y, twice) => {
                    let p = f.s.point(x, y);
                    if !f.busy() && !f.stands(p.0, p.1) && (f.full() || p.1 > 56.0) && p.1 < f.s.hgt - 84.0 {
                        self.toggle(e, f);
                        if twice {
                            self.act(e, f, Full)?;
                        }
                        return Ok(true);
                    }
                }
                Ev::Wheel(d, ..) if !f.busy() => {
                    self.k.loud = (self.k.loud + d as f32 / 120.0 * 0.05).clamp(0.0, 1.0);
                    self.muted = false;
                    self.loud();
                    f.foot_fresh = true;
                    self.pointer_back(f);
                    return Ok(true);
                }
                _ => {}
            }
            return Ok(false);
        }
        match *ev {
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                if let Some(d) = &mut self.down {
                    if d.to.is_none() && (p.0 - d.at.0).hypot(p.1 - d.at.1) < 6.0 {
                        return Ok(true);
                    }
                    let (i, was) = (d.i, d.to);
                    if matches!(self.tab, Tab::List(_) | Tab::Now) && f.area().inset(-20.0, 0.0).contains(p.0, p.1) {
                        let r = self.at_rows.get().r;
                        let y = f.scroll.goal() + p.1 - f.seen(rect(0.0, f.scroll.goal(), 0.0, 0.0)).y;
                        let to = (((y - r.y) / r.h).floor().max(0.0) as usize).min(self.rows.len() - 1);
                        if was != Some(to) {
                            self.down.as_mut().unwrap().to = Some(to);
                            f.scroll.spoil();
                        }
                        return Ok(true);
                    }
                    self.down = None;
                    capture(None);
                    if !self.picks.contains(&i) {
                        self.pick(f, i, false, false);
                    }
                    let paths = self.paths(&On::Rows);
                    e.later(move || drag::carry(&paths, None));
                    return Ok(true);
                }
                let on = self.at_row(f, p);
                if on != self.over {
                    let old = std::mem::replace(&mut self.over, on);
                    old.into_iter().chain(on).for_each(|i| self.spoil(f, i));
                }
                Ok(false)
            }
            Ev::Leave => {
                if let Some(i) = self.over.take() {
                    self.spoil(f, i);
                }
                Ok(false)
            }
            Ev::Press(b, x, y, twice) => {
                let p = f.s.point(x, y);
                if f.scroll.on_bar(p.0, p.1) {
                    return Ok(false);
                }
                let Some(i) = self.at_row(f, p) else { return Ok(false) };
                f.no_focus();
                if b == Button::Right {
                    if !self.picks.contains(&i) {
                        self.pick(f, i, false, false);
                    }
                    let v = self.menu(On::Rows);
                    f.pop(e, p, false, v)?;
                    return Ok(true);
                }
                if b == Button::Left {
                    let sign = f.seen(self.row(i));
                    if twice || p.0 < sign.x + if self.at_rows.get().numbered { 40.0 } else { 54.0 } {
                        let path = &self.all[self.rows[i] as usize].t.path;
                        if self.k.queue.now() == Some(path.as_str()) && !twice {
                            self.toggle(e, f);
                        } else if !twice || !self.on || self.k.queue.now() != Some(path.as_str()) {
                            self.play_row(e, f, i);
                        }
                        return Ok(true);
                    }
                    self.down = Some(Down { at: p, i, to: None });
                    capture(Some(f.h()));
                }
                Ok(true)
            }
            Ev::Release(Button::Left, ..) => {
                let Some(d) = self.down.take() else { return Ok(false) };
                capture(None);
                match d.to {
                    None => self.pick(f, d.i, held(VK_SHIFT), held(VK_CONTROL)),
                    Some(to) => {
                        if let Tab::List(l) = self.tab {
                            let l = &mut self.k.lists[l].list;
                            // Songs that are not there at the moment have no row.
                            let place = |i: usize| l.iter().position(|p| *p == self.all[self.rows[i] as usize].t.path);
                            if let (Some(a), Some(b)) = (place(d.i), place(to)) {
                                let x = l.remove(a);
                                l.insert(b, x);
                            }
                            self.arrange(f);
                            self.keep_soon(f);
                        } else {
                            self.k.queue.carry(d.i, to);
                            self.queued(e, f);
                        }
                        self.lead = Some(to);
                    }
                }
                Ok(true)
            }
            Ev::Lost => {
                self.down = None;
                Ok(false)
            }
            _ => Ok(false),
        }
    }
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<bool> {
        if f.busy() {
            return Ok(false);
        }
        if k == VK_ESCAPE {
            if self.watching {
                self.act(e, f, if f.full() { Full } else { Leave })?;
            } else if !f.text(FIND).is_empty() {
                f.set(FIND, "");
                self.arrange(f);
            } else if !self.from.is_empty() {
                self.act(e, f, Back)?;
            } else {
                (self.lead, _) = (None, self.picks.clear());
            }
            return Ok(true);
        }
        if ctrl && k == VK_F && !self.watching {
            f.go_to(FIND);
            return Ok(true);
        }
        if f.focus.is_some() {
            return Ok(false);
        }
        let n = self.rows.len();
        let act = match k {
            VK_SPACE => Toggle,
            VK_M => Mute,
            VK_LEFT | VK_RIGHT if ctrl && !self.watching => Go(if k == VK_LEFT { -1 } else { 1 }),
            VK_N if self.watching => Go(1),
            VK_LEFT => Leap(if ctrl { -60.0 } else { -5.0 }),
            VK_RIGHT => Leap(if ctrl { 60.0 } else { 5.0 }),
            VK_F | VK_RETURN | VK_F11 if self.watching => Full,
            VK_UP | VK_DOWN if self.watching || ctrl => {
                self.k.loud = (self.k.loud + if k == VK_UP { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
                self.loud();
                self.pointer_back(f);
                return Ok(true);
            }
            VK_BROWSER_BACK | VK_BACK if !self.from.is_empty() => Back,
            VK_A if ctrl && n > 0 => {
                self.picks = (0..n).collect();
                f.scroll.spoil();
                return Ok(true);
            }
            VK_RETURN if self.lead.is_some() => Of(On::Rows, false),
            VK_DELETE if matches!(self.tab, Tab::List(_) | Tab::Now) => Take,
            VK_L => LoveNow,
            VK_UP | VK_DOWN if n > 0 && self.at_rows.get().r.h > 0.0 => {
                let to = match self.lead {
                    Some(l) if k == VK_UP => l.saturating_sub(1),
                    Some(l) => (l + 1).min(n - 1),
                    None => 0,
                };
                self.pick(f, to, shift, false);
                self.lead = Some(to);
                let r = self.row(to);
                f.scroll.show(r.y - 10.0, r.bottom() + 10.0, None)?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        if matches!(act, Leap(_)) && self.now().is_none() {
            return Ok(false);
        }
        self.act(e, f, act)?;
        Ok(true)
    }
    fn dropped(&mut self, e: &mut Env, f: &mut Face, files: Vec<String>) {
        self.open_files(e, f, files);
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        match id {
            SCAN => {
                f.timer(id, None);
                self.scan(e, f);
            }
            SAVE => {
                f.timer(id, None);
                self.keep();
            }
            IDLE => {
                f.timer(id, None);
                if self.away && !self.on {
                    self.stop.store(true, SeqCst);
                    self.keep();
                    e.wishes.push(Wish::Unroom(f.h()));
                }
            }
            HIDE => {
                f.timer(id, None);
                if self.watching && self.on && !f.busy() && self.pull.is_none() {
                    f.veil(true)?;
                    win::cursor(Cursor::Gone);
                }
            }
            TICK => {
                let Some(x) = &self.engine else { return Ok(()) };
                let was = self.at;
                let (at, len) = x.at();
                self.at = at;
                if len > 0.0 {
                    self.len = len;
                }
                if was as i64 != at as i64 && self.pull.is_none() {
                    f.foot_fresh = true;
                    // So that it is not lost when the power goes.
                    if at as i64 % 20 == 0 {
                        self.mark(false);
                        self.keep();
                    }
                }
                if let Some(l) = self.lyrics.as_ref().filter(|_| self.tab == Tab::Now && self.sing) {
                    let i = l.lines().partition_point(|x| x.0 <= at + 0.1).saturating_sub(1);
                    if i != self.line {
                        self.line = i;
                        f.fresh = true;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()> {
        if !self.watching {
            self.stage = None;
            if let Some(x) = &mut self.engine {
                x.no_picture();
            }
            return Ok(());
        }
        let c = &e.gfx.compositor;
        let (black, film) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        black.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
        if let Some(x) = &mut self.engine {
            film.SetBrush(&x.picture(c)?)?;
        }
        let words = e.gfx.layer()?;
        kit::above(&f.over, &black)?;
        kit::above(&f.over, &film)?;
        kit::above(&f.over, &words.visual)?;
        self.stage = Some(Stage { black, film, words, said: None });
        Ok(())
    }
    fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()> {
        self.want(e, f);
        let Some(s) = &mut self.stage else { return Ok(()) };
        let k = f.s.scale;
        let (w, h) = ((f.s.w * k).round(), (f.s.hgt * k).round());
        s.black.SetSize(Vector2 { X: w, Y: h })?;
        let r = fit(self.size, w, h);
        s.film.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        if s.film.Size()? != (Vector2 { X: r.w, Y: r.h }) {
            s.film.SetSize(Vector2 { X: r.w, Y: r.h })?;
            if let Some(x) = self.engine.as_ref().filter(|_| self.size.0 > 0.0) {
                x.sized(r.w, r.h)?;
            }
        }
        let now = if self.read == Some(0) { said(&self.own, self.at).map(String::from) } else { self.words.clone().filter(|w| self.read.is_some() && !w.trim().is_empty()) };
        if now != s.said || s.words.stale() || f.s.measure() {
            s.said = now;
            let (ww, hh) = (f.s.w, f.s.hgt);
            let words = s.said.clone();
            s.words.paint(ww, hh, k, |p| {
                if let Some(t) = &words {
                    draw_words(p, t, ww, hh);
                }
            })?;
        }
        Ok(())
    }
    fn portrait(&mut self, _: &Env, f: &Face, p: &mut Painter) {
        if let Some(s) = &self.stage {
            p.fill(rect(0.0, 0.0, f.s.w, f.s.hgt), 0.0, Color::BLACK);
            let r = fit(self.size, f.s.w, f.s.hgt);
            p.fill_gradient(r, 0.0, &[(0.0, rgb(0x31465e)), (1.0, rgb(0x8a5a44))], false);
            if let Some(t) = &s.said {
                draw_words(p, t, f.s.w, f.s.hgt);
            }
        }
    }
    fn shut(&mut self, _: &mut Env, f: &mut Face) -> bool {
        if self.watching {
            self.leave(f);
        }
        if self.on {
            // The music goes on; the bar shows it, and the window comes back when it is asked for.
            self.away = true;
            self.beat(f);
            self.keep();
            f.s.hide();
            return false;
        }
        self.stop.store(true, SeqCst);
        self.keep();
        self.engine = None;
        true
    }
}
/// The largest place for a picture of this shape.
fn fit(size: (f32, f32), w: f32, h: f32) -> Rect {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return rect(0.0, 0.0, w, h);
    }
    let k = (w / size.0).min(h / size.1);
    let (a, b) = ((size.0 * k).round(), (size.1 * k).round());
    rect(((w - a) / 2.0).round(), ((h - b) / 2.0).round(), a, b)
}
fn draw_words(p: &Painter, t: &str, w: f32, h: f32) {
    let size = (h / 22.0).clamp(17.0, 46.0);
    let line = size * 1.38;
    let v: Vec<&str> = t.lines().collect();
    let mut y = h - 84.0 - 18.0 - line * v.len() as f32;
    for l in v {
        let lw = (p.measure(l, size, 600) + size * 0.9).min(w - 20.0);
        let r = rect((w - lw) / 2.0, y, lw, line);
        p.fill(r, size * 0.22, Color::BLACK.alpha(0.58));
        p.text(l, r, style(size, 600, Color::WHITE, Align::Center));
        y += line;
    }
}
impl Player {
    fn loud(&self) {
        if let Some(x) = &self.engine {
            let v = if self.muted { 0.0 } else { self.k.loud as f64 };
            // Ears hear it so that half the way sounds half as loud.
            let _ = x.loud(v * v);
        }
    }
    fn love(&mut self, f: &mut Face, v: Vec<String>) {
        let all = v.iter().all(|p| self.k.loved.contains(p));
        for p in v {
            if all {
                self.k.loved.remove(&p);
            } else {
                self.k.loved.insert(p);
            }
        }
        if self.tab == Tab::Loved {
            self.arrange(f);
        }
        self.keep_soon(f);
        f.fresh = true;
    }
}
