//! Photos: everything in the picture folders, by day and place. Small pictures of all of them are kept in one
//! file, so that even a very large library is there at once.
use super::kit::{self, entry, style, Entry};
use super::room::{hint, tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::win::{Button, Ev};
use super::{drag, Env, Which, Wish};
use crate::craft::Craft;
use crate::ui::g;
use crate::ui::Role;
use crate::uia;
use crate::win::{capture, held};
use rancor_compose::{Align, Bitmap, Painter};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::{capital, month, plural, tr};
use rancor_core::listing::{Item, Kind, Step};
use rancor_core::order::Order as _;
use rancor_core::photos::{self, Shot, Span, Wall};
use rancor_core::{date, places, rect, store, Rect};
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::folder::{self, Job, Known, Watch};
use rancor_platform::library::{self, Pack, SMALL};
use rancor_platform::{image, util};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Tab {
    All,
    Loved,
    Films,
    Screens,
    Places,
    City(u32),
    Folder(String),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum View {
    Years,
    Months,
    #[default]
    All,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    View(View),
    /// To the first photo of this group.
    To(i64),
    Year(i64),
    Zoom(bool),
    Setup,
    Add,
    Away(String),
    Done,
    Love,
    Copy,
    Show,
    Bin,
    Nothing,
    Open,
    Facts,
    Turn(bool),
    Paper,
    Craft(Craft),
}
use Act::*;
const FIND: u16 = 1;
const SCAN: usize = 1;
const SAVE: usize = 2;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Folders besides those of Windows.
    more: Vec<String>,
    /// Pictures and Videos.
    own: bool,
    loved: BTreeSet<String>,
    cell: f32,
    view: View,
}
impl Default for Kept {
    fn default() -> Self {
        Kept { more: vec![], own: true, loved: BTreeSet::new(), cell: 150.0, view: View::All }
    }
}
fn dir() -> PathBuf {
    util::data_dir().join("photos")
}
struct One {
    s: Shot,
    city: Option<u32>,
    gone: bool,
}
enum Want {
    /// Its small picture, which is kept already.
    Show(u32, (u64, u32), u32),
    /// Make it, and show it if this is not nothing.
    Make(u32, String, bool, u32),
    /// Larger than what is kept.
    Large(u32, String, u32),
}
impl Want {
    fn id(&self) -> u32 {
        match self {
            Want::Show(i, ..) | Want::Make(i, ..) | Want::Large(i, ..) => *i,
        }
    }
}
#[derive(Default)]
struct Queue {
    /// What can be seen, the most important at the end.
    now: Vec<Want>,
    rest: VecDeque<Want>,
    busy: HashSet<u32>,
    over: bool,
}
struct Shared {
    q: Mutex<Queue>,
    news: Condvar,
    pack: Pack,
    stop: AtomicBool,
}
struct Pic {
    b: Rc<Bitmap>,
    px: u32,
}
enum Panel {
    Setup,
    Facts(u32),
}
/// A button that is down.
struct Down {
    at: (f32, f32),
    i: usize,
    mark: bool,
}
pub struct Gallery {
    k: Kept,
    all: Vec<One>,
    ids: HashMap<String, u32>,
    /// Those that are shown, the newest first.
    shown: Vec<u32>,
    tab: Tab,
    wall: RefCell<Wall>,
    pics: HashMap<u32, Pic>,
    shared: Arc<Shared>,
    picks: BTreeSet<u32>,
    /// What the keyboard is at.
    lead: Option<usize>,
    over: Option<usize>,
    down: Option<Down>,
    /// The page has to go there when it is laid out again.
    jump: Option<usize>,
    /// Which year is to be seen when the months come.
    year: Option<i64>,
    panel: Option<Panel>,
    looking: bool,
    again: bool,
    /// How many still have no small picture.
    left: usize,
    first: bool,
    watch: Vec<Watch>,
    lands: RefCell<HashMap<&'static str, String>>,
}

fn city_of(p: Option<(f32, f32)>) -> Option<u32> {
    p.and_then(|p| places::near(p.0, p.1))
}
fn item(s: &Shot) -> Item {
    Item { name: s.name().into(), path: s.path.clone(), kind: if s.film { Kind::Video } else { Kind::Image }, size: s.size, modified: s.modified, added: s.modified, hidden: false, from: None }
}

impl Gallery {
    fn roots(&self) -> Vec<String> {
        let own = [Known::Pictures, Known::Videos].into_iter().filter(|_| self.k.own).filter_map(folder::known);
        own.chain(self.k.more.iter().cloned()).collect()
    }
    fn save_all(&self) {
        let s: String = self.all.iter().filter(|o| !o.gone).map(|o| o.s.line() + "\n").collect();
        util::thread("library", move || _ = store::write_atomic(&dir().join("library.txt"), s.as_bytes()));
    }
    fn save(&self) {
        let _ = store::save(&dir().join("photos.json"), &self.k);
    }
    /// Look for what is new, on a thread.
    fn scan(&mut self, e: &Env, f: &Face) {
        if self.looking {
            self.again = true;
            return;
        }
        self.looking = true;
        let known: HashMap<String, (u64, i64)> = self.all.iter().filter(|o| !o.gone).map(|o| (o.s.path.clone(), (o.s.size, o.s.modified))).collect();
        let (roots, shared, link, h) = (self.roots(), self.shared.clone(), e.link.clone(), f.h());
        util::thread("scan", move || {
            let on = || !shared.stop.load(SeqCst);
            let Some(items) = library::walk(&roots, on) else { return };
            let there: HashSet<&str> = items.iter().map(|i| i.path.as_str()).collect();
            // A disk that is not plugged in has not lost its photos.
            let away: Vec<String> = roots.iter().filter(|r| !std::path::Path::new(r).is_dir()).map(|r| r.to_lowercase()).collect();
            let gone: Vec<String> = known.keys().filter(|p| !there.contains(p.as_str()) && !away.iter().any(|a| p.to_lowercase().starts_with(a.as_str()))).cloned().collect();
            let mut new = items.iter().filter(|i| known.get(&i.path) != Some(&(i.size, i.modified))).collect::<Vec<_>>();
            new.order_key(|i| std::cmp::Reverse(i.modified));
            let (mut some, mut last, mut n) = (vec![], Instant::now(), 0);
            let start = last;
            for i in new {
                if !on() {
                    return;
                }
                let s = library::about(i);
                n += 1;
                some.push((city_of(s.place), s));
                if last.elapsed() > Duration::from_millis(400) {
                    let v = std::mem::take(&mut some);
                    tell::<Gallery>(&link, h, move |b, _, _| b.found(v));
                    last = Instant::now();
                }
            }
            if std::env::var_os("RANCOR_TEST").is_some() {
                println!("{n} new ones looked at in {:?}", start.elapsed());
            }
            tell::<Gallery>(&link, h, move |b, e, f| {
                b.looking = false;
                for p in &gone {
                    if let Some(i) = b.ids.remove(p) {
                        b.all[i as usize].gone = true;
                        b.picks.remove(&i);
                    }
                }
                let news = n > 0 || !gone.is_empty();
                b.found(some);
                b.fill();
                if news {
                    f.timer(SAVE, Some(1500));
                }
                if std::mem::take(&mut b.again) {
                    b.scan(e, f);
                }
            });
        });
    }
    fn found(&mut self, v: Vec<(Option<u32>, Shot)>) {
        for (city, s) in v {
            match self.ids.get(&s.path) {
                Some(i) => {
                    self.pics.remove(i);
                    self.all[*i as usize] = One { s, city, gone: false };
                }
                None => {
                    self.ids.insert(s.path.clone(), self.all.len() as u32);
                    self.all.push(One { s, city, gone: false });
                }
            }
        }
        self.arrange("");
    }
    /// Those without a small picture get one, the newest first.
    fn fill(&mut self) {
        let mut v: Vec<u32> = (0..self.all.len() as u32).filter(|i| Self::lacks(&self.all[*i as usize])).collect();
        self.left = v.len();
        v.order_key(|i| std::cmp::Reverse(self.all[*i as usize].s.taken));
        let mut q = self.shared.q.lock().unwrap();
        q.rest = v.into_iter().map(|i| Want::Make(i, self.all[i as usize].s.path.clone(), self.all[i as usize].s.film, 0)).collect();
        self.shared.news.notify_all();
    }
    fn lacks(o: &One) -> bool {
        !o.gone && o.s.kept.1 == 0 && !o.s.bad
    }
    fn arrange(&mut self, typed: &str) {
        let keep = self.lead.and_then(|l| self.shown.get(l).copied());
        let lands = &self.lands;
        let mut v: Vec<u32> = (0..self.all.len() as u32)
            .filter(|i| {
                let o = &self.all[*i as usize];
                !o.gone
                    && match &self.tab {
                        Tab::All | Tab::Places => true,
                        Tab::Loved => self.k.loved.contains(&o.s.path),
                        Tab::Films => o.s.film,
                        Tab::Screens => o.s.screenshot(),
                        Tab::City(c) => o.city == Some(*c),
                        Tab::Folder(d) => o.s.path.len() > d.len() && o.s.path.starts_with(d.as_str()) && o.s.path.as_bytes()[d.len()] == b'\\',
                    }
                    && (typed.trim().is_empty() || photos::fits(&o.s, typed, &o.city.map_or(String::new(), |c| format!("{} {}", places::city(c), land(lands, c)))))
            })
            .collect();
        v.order_key(|i| (std::cmp::Reverse(self.all[*i as usize].s.taken), *i));
        self.shown = v;
        self.lead = keep.and_then(|k| self.shown.iter().position(|i| *i == k));
        self.over = None;
    }
    fn span(&self) -> Span {
        if self.k.cell < 90.0 {
            Span::Month
        } else {
            Span::Day
        }
    }
    fn walled(&self) -> bool {
        self.tab != Tab::Places && (self.k.view == View::All || self.tab != Tab::All)
    }
    fn shot(&self, i: usize) -> &One {
        &self.all[self.shown[i] as usize]
    }
    fn chosen(&self) -> Vec<u32> {
        if self.picks.is_empty() {
            self.lead.and_then(|l| self.shown.get(l).copied()).into_iter().collect()
        } else {
            self.shown.iter().copied().filter(|i| self.picks.contains(i)).collect()
        }
    }
    fn paths(&self) -> Vec<String> {
        self.chosen().into_iter().map(|i| self.all[i as usize].s.path.clone()).collect()
    }
    fn spoil(&self, f: &mut Face, i: usize) {
        if i < self.shown.len() && self.walled() {
            let r = self.wall.borrow().of(i);
            f.scroll.spoil_part(r.y - 4.0, r.bottom() + 4.0);
        }
    }
    fn look_at(&mut self, e: &mut Env, f: &mut Face, i: usize) {
        if let Some(old) = self.lead.replace(i) {
            self.spoil(f, old);
        }
        self.spoil(f, i);
        e.wishes.push(Wish::Look(f.h(), item(&self.shot(i).s)));
    }
    /// Ask for the pictures that can be seen, and those a little further.
    fn want(&mut self, f: &Face) {
        if !self.walled() || self.shown.is_empty() {
            return;
        }
        let w = self.wall.borrow();
        if w.len() != self.shown.len() {
            return;
        }
        let (from, to) = f.scroll.alive();
        let more = f.s.hgt;
        let px = (w.cell * f.s.scale * 1.34).ceil() as u32;
        let mut v = vec![];
        let range = |a: f32, b: f32| -> Vec<usize> { w.groups[w.heads(a, b)].iter().flat_map(|g| w.between(g, a, b)).collect() };
        let near = range(from - more, to + more);
        {
            let mut q = self.shared.q.lock().unwrap();
            let mut add = |i: usize| {
                let id = self.shown[i];
                let s = &self.all[id as usize].s;
                if s.bad || self.pics.get(&id).is_some_and(|p| p.px >= px || p.px >= SMALL && s.film) || q.busy.contains(&id) {
                    return;
                }
                if s.kept.1 == 0 {
                    v.push(Want::Make(id, s.path.clone(), s.film, px));
                } else if px > SMALL && !s.film && self.pics.contains_key(&id) {
                    v.push(Want::Large(id, s.path.clone(), px));
                } else {
                    v.push(Want::Show(id, s.kept, px.min(SMALL)));
                }
            };
            let seen = range(from, to);
            near.iter().filter(|i| !seen.contains(i)).for_each(|i| add(*i));
            seen.iter().rev().for_each(|i| add(*i));
            q.now = v;
            if !q.now.is_empty() {
                self.shared.news.notify_all();
            }
        }
        if self.pics.len() > near.len() * 2 + 60 {
            let keep: HashSet<u32> = near.iter().map(|i| self.shown[*i]).collect();
            self.pics.retain(|i, _| keep.contains(i));
        }
    }
    fn got(&mut self, f: &mut Face, id: u32, px: u32, p: Option<image::Pixels>, made: Option<Made>) {
        let Some(o) = self.all.get_mut(id as usize) else { return };
        if let Some(m) = made {
            self.left = self.left.saturating_sub(1);
            match m {
                Some((kept, size, hue)) => {
                    (o.s.kept, o.s.hue) = (kept, hue);
                    if size.0 > 0 {
                        (o.s.w, o.s.h) = (size.0.min(65535) as u16, size.1.min(65535) as u16);
                    }
                }
                None => o.s.bad = true,
            }
            f.timer(SAVE, Some(if self.left > 0 { 15_000 } else { 1200 }));
            // The line at the side that says how far it is.
            if self.left.is_multiple_of(25) {
                f.fresh = true;
            }
        }
        if let Some(p) = p {
            self.pics.insert(id, Pic { b: Bitmap::new(p.w, p.h, p.bgra), px });
        }
        if let Some(i) = self.shown.iter().position(|i| *i == id) {
            self.spoil(f, i);
        }
    }
    /// The best photo of some for a card: one the user loves, else one that is wide.
    fn cover(&self, v: &[u32]) -> Option<&Shot> {
        let s = |i: &u32| &self.all[*i as usize].s;
        let good = v.iter().find(|i| self.k.loved.contains(&s(i).path));
        let wide = || v.iter().skip(v.len() / 3).chain(v).find(|i| s(i).w > s(i).h && !s(i).film && !s(i).bad && !s(i).screenshot());
        good.or_else(wide).or(v.first()).map(s)
    }
    /// A card with a photo, and words on it.
    fn card(&self, t: &mut Sheet, r: Rect, v: &[u32], title: &str, act: Act) {
        let c = t.c;
        t.fill(r, 14.0, c.well);
        if let Some(s) = self.cover(v) {
            t.file(&item(s), r, 14.0, 480, true);
        }
        let (title, n) = (title.to_string(), plural(v.len() as u64, "photo", "photos", ["zdjęcie", "zdjęcia", "zdjęć"]));
        let name = title.clone();
        t.draw(r, move |p| {
            p.fill_gradient(rect(r.x, r.bottom() - 100.0, r.w, 100.0), 14.0, &[(0.0, Color::BLACK.alpha(0.0)), (0.3, Color::BLACK.alpha(0.12)), (1.0, Color::BLACK.alpha(0.62))], false);
            p.text(&title, rect(r.x + 14.0, r.bottom() - 48.0, r.w - 28.0, 24.0), style(17.0, 700, Color::WHITE, Align::Left));
            p.text(&n, rect(r.x + 14.0, r.bottom() - 26.0, r.w - 28.0, 16.0), style(12.0, 450, Color::WHITE.alpha(0.82), Align::Left));
            p.stroke(r.inset(0.5, 0.5), 13.5, 1.0, Color::WHITE.alpha(0.07));
        });
        t.place(r, &name, 14.0, act);
    }
    /// Cards side by side. Answers how high they are together.
    fn cards(&self, t: &mut Sheet, y: f32, wide: f32, high: f32, v: Vec<(String, Vec<u32>, Act)>) -> f32 {
        let w = t.area.w - 48.0;
        let n = ((w + 14.0) / (wide + 14.0)).round().max(1.0);
        let cw = (w + 14.0) / n - 14.0;
        let rows = v.len().div_ceil(n as usize);
        for (i, (title, v, act)) in v.into_iter().enumerate() {
            let r = rect(24.0 + (i as f32 % n).floor() * (cw + 14.0), y + (i as f32 / n).floor() * (high + 14.0), cw, high);
            self.card(t, r, &v, &title, act);
        }
        rows as f32 * (high + 14.0)
    }
    fn groups(&self, by: Span) -> Vec<(i64, Vec<u32>)> {
        let mut v: Vec<(i64, Vec<u32>)> = vec![];
        for i in &self.shown {
            let k = by.key(self.all[*i as usize].s.taken);
            match v.last_mut() {
                Some(g) if g.0 == k => g.1.push(*i),
                _ => v.push((k, vec![*i])),
            }
        }
        v
    }
    fn draw_one(&self, p: &Painter, pal: &Palette, i: usize, r: Rect) {
        let id = self.shown[i];
        let s = &self.all[id as usize].s;
        let q = if self.k.cell < 90.0 { 3.0 } else { 7.0 };
        let on = self.picks.contains(&id);
        let r = if on { r.inset(7.0, 7.0) } else { r };
        match self.pics.get(&id) {
            Some(x) => p.image(&x.b, r, q, 1.0),
            None => {
                p.fill(r, q, if s.bad { pal.well } else { rgb(s.hue).alpha(0.75) });
                if s.bad {
                    p.icon(if s.film { '\u{E714}' } else { '\u{E8B9}' }, r, (r.w * 0.2).min(26.0), pal.faint);
                }
            }
        }
        let small = r.w < 84.0;
        let loved = self.k.loved.contains(&s.path);
        if (s.film || loved) && !small {
            p.fill_gradient(rect(r.x, r.bottom() - 44.0, r.w, 44.0), q, &[(0.0, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK.alpha(0.5))], false);
        }
        if loved && !small {
            p.icon('\u{EB52}', rect(r.x + 7.0, r.bottom() - 23.0, 16.0, 16.0), 12.0, Color::WHITE);
        }
        if s.film && !small {
            p.text(&date::countdown(s.secs as i64), rect(r.x, r.bottom() - 24.0, r.w - 9.0, 18.0), style(11.5, 600, Color::WHITE, Align::Right));
        }
        if on || self.over == Some(i) && !small {
            let (x, y) = (r.x + 16.0, r.y + 16.0);
            p.circle(x, y + 0.5, 10.5, Color::BLACK.alpha(0.28));
            if on {
                p.circle(x, y, 10.0, Color::WHITE);
                p.circle(x, y, 8.6, pal.accent);
                p.icon(g::CHECK, rect(x - 9.0, y - 9.0, 18.0, 18.0), 10.0, pal.on());
            } else {
                p.ring(x, y, 9.0, 1.5, 1.0, Color::WHITE, Color::WHITE);
            }
        }
        if self.lead == Some(i) && self.picks.is_empty() {
            p.stroke(r.inset(-1.5, -1.5), q + 1.5, 2.5, pal.accent);
        } else if on {
            p.stroke(r.inset(-3.0, -3.0), q + 3.0, 2.0, pal.accent);
        }
    }
    fn love(&mut self, f: &mut Face) {
        let v = self.paths();
        let all = v.iter().all(|p| self.k.loved.contains(p));
        for p in v {
            if all {
                self.k.loved.remove(&p);
            } else {
                self.k.loved.insert(p);
            }
        }
        self.save();
        if self.tab == Tab::Loved {
            let t = f.text(FIND).to_string();
            self.arrange(&t);
        }
        f.fresh = true;
    }
    fn work(&mut self, e: &Env, f: &Face, j: Job) {
        let (h, link) = (f.h(), e.link.clone());
        folder::work(h, j, move |d| {
            tell::<Gallery>(&link, h, move |b, e, f| {
                if d.failed {
                    f.say(tr("That did not work"));
                }
                b.scan(e, f);
            });
        });
    }
    fn pick(&mut self, f: &mut Face, i: usize, range: bool) {
        let id = self.shown[i];
        if range {
            let a = self.lead.unwrap_or(i);
            self.picks.extend(self.shown[a.min(i)..=a.max(i)].iter());
        } else if !self.picks.remove(&id) {
            self.picks.insert(id);
        }
        self.lead = Some(i);
        f.fresh = true;
    }
    fn shape(&self, f: &Face, p: (f32, f32)) -> Option<(usize, Rect)> {
        if !self.walled() || f.busy() || f.stands(p.0, p.1) {
            return None;
        }
        let (x, y) = f.scroll.inside(p.0, p.1)?;
        let w = self.wall.borrow();
        let i = w.at(x, y).filter(|i| *i < self.shown.len())?;
        Some((i, f.seen(w.of(i))))
    }
}
type Made = Option<((u64, u32), (u32, u32), u32)>;
fn land(lands: &RefCell<HashMap<&'static str, String>>, city: u32) -> String {
    let code = places::land(city);
    lands.borrow_mut().entry(code).or_insert_with(|| library::land(code)).clone()
}
/// Two of these read and make small pictures. What can be seen comes first.
fn worker(shared: Arc<Shared>, link: super::Link, h: isize) {
    util::thread("photos", move || {
        util::gently();
        loop {
            let w = {
                let mut q = shared.q.lock().unwrap();
                loop {
                    if q.over {
                        return;
                    }
                    let next = q.now.pop().or_else(|| q.rest.pop_front());
                    match next {
                        Some(w) if q.busy.contains(&w.id()) => {}
                        Some(w) => {
                            q.busy.insert(w.id());
                            break w;
                        }
                        None => q = shared.news.wait(q).unwrap(),
                    }
                }
            };
            let id = w.id();
            let (px, p, made) = match w {
                Want::Show(_, kept, px) => match shared.pack.get(kept, px) {
                    Some(p) => (px, Some(p), None),
                    // Somebody has taken the file with the small pictures away.
                    None => (0, None, Some(None)),
                },
                Want::Large(_, path, px) => (px, image::load(&path, px).ok(), None),
                Want::Make(_, path, film, px) => match library::small(&path, film) {
                    Some((p, size, hue)) => {
                        let kept = shared.pack.put(&p);
                        let made = kept.map(|k| (k, size, hue));
                        (SMALL, (px > 0).then_some(p), Some(made))
                    }
                    None => (0, None, Some(None)),
                },
            };
            let s = shared.clone();
            hint::<Gallery>(&link, h, move |b, _, f| {
                s.q.lock().unwrap().busy.remove(&id);
                b.got(f, id, px, p, made);
            });
        }
    });
}

impl super::sheet::Acts for Act {}
impl Body for Gallery {
    type Act = Act;
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)> {
        let w = self.wall.borrow();
        if !self.walled() || w.is_empty() || w.len() != self.shown.len() {
            return None;
        }
        let (from, to) = f.scroll.alive();
        let groups = w.heads(from, to);
        let (a, b) = (w.groups.get(groups.start)?, w.groups.get(groups.end.checked_sub(1)?)?);
        let there = w.between(a, from, to).start..w.between(b, from, to).end;
        let room = f.room();
        let (now, k) = (util::local_now(), f.s.scale);
        let thing = |i: usize| {
            let s = &self.shot(i).s;
            let r = f.seen(w.of(i));
            let mut name = format!("{}, {}", s.name(), Span::Day.title(s.taken, now));
            if let Some(c) = self.shot(i).city {
                name = format!("{name}, {}", places::city(c));
            }
            if self.k.loved.contains(&s.path) {
                name = format!("{name}, {}", tr("Favourite"));
            }
            let on = self.picks.contains(&self.shown[i]) || self.picks.is_empty() && self.lead == Some(i);
            uia::Thing { hidden: r.bottom() < room.y || r.y > room.bottom(), ..uia::Thing::new(r.scale(k), name, Role::Item(on)) }
        };
        Some((uia::Group { name: self.title(), r: room.scale(k), first: there.start, things: there.map(thing).collect(), ..Default::default() }, self.lead))
    }
    fn asked(&mut self, e: &mut Env, f: &mut Face, n: usize, a: &uia::Ask) -> bool {
        if n < self.shown.len() && self.walled() && self.wall.borrow().len() == self.shown.len() {
            let r = self.wall.borrow().of(n);
            let _ = f.scroll.show(r.y - 44.0, r.bottom() + 12.0, None);
            self.picks.clear();
            self.lead = Some(n);
            f.fresh = true;
            if *a == uia::Ask::Press {
                self.look_at(e, f, n);
            }
        }
        true
    }
    const WHICH: Which = Which::Photos;
    const SIZE: (f32, f32) = (1120.0, 740.0);
    const LEAST: (f32, f32) = (820.0, 460.0);
    fn new(e: &mut Env, f: &mut Face, _: &str) -> Result<Self> {
        let started = Instant::now();
        let k: Kept = store::load(&dir().join("photos.json"));
        let mut near: HashMap<(i32, i32), Option<u32>> = HashMap::new();
        let mut city = |s: &Shot| s.place.and_then(|p| *near.entry(((p.0 * 50.0) as i32, (p.1 * 50.0) as i32)).or_insert_with(|| places::near(p.0, p.1)));
        let text = store::read(&dir().join("library.txt")).unwrap_or_default();
        let all: Vec<One> = text.lines().filter_map(Shot::read).map(|s| One { city: city(&s), s, gone: false }).collect();
        let shared = Arc::new(Shared { q: Mutex::default(), news: Condvar::new(), pack: Pack::new(&dir().join("small.bin")), stop: AtomicBool::new(false) });
        for _ in 0..2 {
            worker(shared.clone(), e.link.clone(), f.h());
        }
        let mut me = Gallery {
            ids: all.iter().enumerate().map(|(i, o)| (o.s.path.clone(), i as u32)).collect(),
            first: all.is_empty(),
            k,
            all,
            shown: vec![],
            tab: Tab::All,
            wall: RefCell::default(),
            pics: HashMap::new(),
            shared,
            picks: BTreeSet::new(),
            lead: None,
            over: None,
            down: None,
            jump: None,
            year: None,
            panel: None,
            looking: false,
            again: false,
            left: 0,
            watch: vec![],
            lands: RefCell::default(),
        };
        me.tidy();
        me.arrange("");
        if std::env::var_os("RANCOR_TEST").is_some() {
            println!("{} photos read in {:?}", me.all.len(), started.elapsed());
        }
        me.scan(e, f);
        me.watch(e, f);
        Ok(me)
    }
    fn open(&mut self, _: &mut Env, f: &mut Face, what: &str) {
        if !what.is_empty() {
            f.set(FIND, what);
            self.arrange(what);
        }
    }
    fn title(&self) -> String {
        if !self.picks.is_empty() {
            return plural(self.picks.len() as u64, "photo chosen", "photos chosen", ["zdjęcie wybrane", "zdjęcia wybrane", "zdjęć wybranych"]);
        }
        match &self.tab {
            Tab::All => Which::Photos.name().into(),
            Tab::Loved => tr("Favourites").into(),
            Tab::Films => tr("Films").into(),
            Tab::Screens => tr("Screenshots").into(),
            Tab::Places => tr("Places").into(),
            Tab::City(c) => places::city(*c).into(),
            Tab::Folder(d) => d.rsplit('\\').next().unwrap_or(d).into(),
        }
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let go = |glyph, name: &str, t: Tab| Row::go(glyph, name, self.tab == t || t == Tab::Places && matches!(self.tab, Tab::City(_)), Act::Tab(t));
        let mut v = vec![
            go('\u{E8B9}', tr("All photos"), Tab::All),
            go('\u{EB51}', tr("Favourites"), Tab::Loved),
            go('\u{E707}', tr("Places"), Tab::Places),
            go('\u{E714}', tr("Films"), Tab::Films),
            go('\u{E7F4}', tr("Screenshots"), Tab::Screens),
        ];
        // The folders right inside those we look in, with how many are in each.
        let roots = self.roots();
        let mut n: BTreeMap<String, usize> = BTreeMap::new();
        for o in self.all.iter().filter(|o| !o.gone) {
            if let Some(r) = roots.iter().find(|r| o.s.path.starts_with(r.as_str())) {
                let rest = o.s.path[r.len()..].trim_start_matches('\\');
                if let Some((d, _)) = rest.split_once('\\') {
                    *n.entry(format!("{}\\{d}", r.trim_end_matches('\\'))).or_default() += 1;
                }
            }
        }
        if !n.is_empty() {
            v.push(Row::Head(tr("Folders").into()));
            let mut n: Vec<_> = n.into_iter().collect();
            n.order_by(|a, b| b.1.cmp(&a.1));
            n.truncate(40);
            n.order_key(|x| x.0.to_lowercase());
            v.extend(n.into_iter().map(|(d, n)| go(g::FOLDER, d.rsplit('\\').next().unwrap_or(&d), Tab::Folder(d.clone())).note(n.to_string())));
        }
        if self.left > 0 && !self.first {
            v.push(Row::Gap);
            v.push(Row::Head(tr("{} small pictures to make").replace("{}", &self.left.to_string())));
        }
        v
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let right = t.area.right() - 4.0;
        if !self.picks.is_empty() {
            let loved = self.paths().iter().all(|p| self.k.loved.contains(p));
            let v = vec![
                (if loved { '\u{EB52}' } else { '\u{EB51}' }, tr("Favourite"), true, loved, Love),
                (g::COPY, tr("Copy"), true, false, Copy),
                (g::FOLDER, tr("Show in Files"), self.picks.len() == 1, false, Show),
                (g::DELETE, tr("Move to the bin"), true, false, Bin),
                (g::CLOSE, tr("Choose nothing"), true, false, Nothing),
            ];
            t.tools(right, 28.0, v);
            return;
        }
        let w = (t.area.w * 0.24).clamp(130.0, 220.0);
        t.field(rect(right - w, 12.0, w, 32.0), FIND, tr("Search"), Some(g::SEARCH), 13.0);
        let mut x = t.tools(
            right - w - 10.0,
            28.0,
            vec![('\u{E738}', tr("Smaller"), self.walled(), false, Zoom(false)), (g::ADD, tr("Larger"), self.walled(), false, Zoom(true)), (g::SETTINGS, tr("Folders"), true, false, Setup)],
        ) - 10.0;
        if self.tab == Tab::All && x > t.area.x + 330.0 {
            x -= 216.0;
            t.choice(
                rect(x, 12.0, 216.0, 32.0),
                [(tr("Years"), self::View::Years), (tr("Months"), self::View::Months), (tr("All"), self::View::All)].map(|(n, v)| (n.into(), self.k.view == v, Act::View(v))).into(),
            );
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        let a = t.area;
        if self.shown.is_empty() {
            if self.looking && self.all.is_empty() {
                return t.empty('\u{E8B9}', tr("Looking for your photos…"), "");
            }
            if !t.typed(FIND).is_empty() {
                return t.empty(g::SEARCH, super::room::nothing(), "");
            }
            t.empty('\u{E8B9}', tr("No photos here yet"), tr("Everything in your Pictures and Videos folders is shown here. You can add other folders."));
            return t.button(rect(a.cx() - 80.0, t.y + 12.0, 160.0, 34.0), None, tr("Add a folder…"), Look::Strong, Add);
        }
        let text = t.c.text;
        let title = |t: &mut Sheet, s: &str, y: f32| t.text(s, rect(24.0, y, a.w - 48.0, 28.0), 19.0, 700, text);
        if self.tab == Tab::Places {
            let mut lands: BTreeMap<String, HashMap<u32, Vec<u32>>> = BTreeMap::new();
            for i in &self.shown {
                if let Some(c) = self.all[*i as usize].city {
                    lands.entry(land(&self.lands, c)).or_default().entry(c).or_default().push(*i);
                }
            }
            if lands.is_empty() {
                return t.empty('\u{E707}', tr("No places yet"), tr("Reads GPS tags from photos to list cities here offline. Nothing goes online."));
            }
            let mut y = 6.0;
            for (land, cities) in lands {
                title(t, &land, y);
                let mut v: Vec<_> = cities.into_iter().collect();
                v.order_key(|c| (std::cmp::Reverse(c.1.len()), c.0));
                y += 40.0;
                y += self.cards(t, y, 220.0, 150.0, v.into_iter().map(|(c, v)| (places::city(c).into(), v, Act::Tab(Tab::City(c)))).collect()) + 14.0;
            }
            return t.reach(y);
        }
        if self.walled() {
            let by = self.span();
            let w = Wall::new(self.shown.iter().map(|i| by.key(self.all[*i as usize].s.taken)), 24.0, a.w - 48.0, self.k.cell, if self.k.cell < 90.0 { 3.0 } else { 6.0 }, 38.0, 2.0);
            t.reach(w.high);
            self.wall.replace(w);
            return;
        }
        if self.k.view == View::Years {
            let v = self.groups(Span::Year).into_iter().map(|(y, v)| (y.to_string(), v, Year(y))).collect();
            let h = self.cards(t, 8.0, 380.0, 230.0, v);
            return t.reach(8.0 + h);
        }
        let mut y = 6.0;
        let months = self.groups(Span::Month);
        for of in months.chunk_by(|a, b| a.0.div_euclid(12) == b.0.div_euclid(12)) {
            title(t, &of[0].0.div_euclid(12).to_string(), y);
            y += 40.0;
            let v = of.iter().map(|(k, v)| (capital(month(k.rem_euclid(12) as u8 + 1)), v.clone(), To(*k))).collect();
            y += self.cards(t, y, 250.0, 170.0, v) + 14.0;
        }
        t.reach(y);
    }
    fn behind(&self, p: &mut Painter, pal: &Palette) {
        if !self.walled() || self.shown.is_empty() {
            return;
        }
        let w = self.wall.borrow();
        if w.len() != self.shown.len() {
            return;
        }
        let seen = p.view();
        let now = util::local_now();
        let by = self.span();
        for g in &w.groups[w.heads(seen.y, seen.bottom())] {
            let s = &self.shot(g.from).s;
            let title = by.title(s.taken, now);
            let r = rect(w.x, g.y, seen.right() - w.x * 2.0, w.head);
            if p.sees(r) {
                let wide = p.measure(&title, 15.0, 650) + 12.0;
                p.text(&title, r, style(15.0, 650, pal.text, Align::Left));
                let at = photos::whereabouts((g.from..g.to).map(|i| self.shot(i).city));
                p.text(&at, rect(r.x + wide, r.y + 1.0, r.w - wide, r.h), style(13.0, 400, pal.dim, Align::Left));
            }
            for i in w.between(g, seen.y, seen.bottom()) {
                self.draw_one(p, pal, i, w.of(i));
            }
        }
    }
    fn placed(&mut self, f: &mut Face) {
        if let Some(i) = self.jump.take().filter(|i| *i < self.shown.len()) {
            let w = self.wall.borrow();
            let r = w.of(i);
            let _ = f.scroll.to(
                if i == 0 {
                    0.0
                } else if let Some(g) = w.group(i).filter(|g| g.from == i) {
                    g.y
                } else {
                    r.y - f.s.hgt * 0.3
                },
                None,
            );
        }
        if let Some(y) = self.year.take() {
            if let Some(r) = f.where_is(&To(self.groups(Span::Month).iter().find(|m| m.0.div_euclid(12) == y).map_or(0, |m| m.0))) {
                let at = f.scroll.goal() + r.y - 110.0;
                let _ = f.scroll.to(at, None);
            }
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.panel.as_ref().map(|_| 460.0)
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let (x, w) = (t.area.x + 24.0, t.area.w - 48.0);
        let mut y = t.area.y + 20.0;
        match &self.panel {
            Some(Panel::Setup) => {
                t.text(tr("Where your photos are"), rect(x, y, w, 26.0), 17.0, 650, c.text);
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
                let size = kit::size(self.shared.pack.size());
                y += t.para(&tr("Photos stay in place. Thumbnails use {}.").replace("{}", &size), (x, y), w, 12.5, 400, c.dim) + 16.0;
                t.small_right(t.area.right() - 24.0, y, None, tr("Done"), Look::Strong, Done);
                t.reach(y + 52.0);
            }
            Some(Panel::Facts(id)) => {
                let o = &self.all[*id as usize];
                let s = &o.s;
                let f = if s.film { None } else { library::facts(&s.path) }.unwrap_or_default();
                t.text(s.name(), rect(x, y, w, 26.0), 17.0, 650, c.text);
                y += 38.0;
                let mut v = vec![(tr("When"), format!("{}, {}", Span::Day.title(s.taken, i64::MAX / 2), date::clock(date::minutes(s.taken), t.h24)))];
                if let Some(i) = o.city {
                    v.push((tr("Where"), format!("{}, {}", places::city(i), land(&self.lands, i))));
                }
                if let Some(p) = s.place {
                    v.push((tr("Coordinates"), format!("{:.5}, {:.5}", p.0, p.1)));
                }
                if s.w > 0 {
                    v.push((tr("Size"), format!("{} × {}   {}", s.w, s.h, kit::size(s.size))));
                } else {
                    v.push((tr("Size"), kit::size(s.size)));
                }
                if s.film {
                    v.push((tr("Length"), date::countdown(s.secs as i64)));
                }
                if !f.camera.is_empty() {
                    v.push((tr("Camera"), f.camera.clone()));
                }
                if !f.lens.is_empty() && !f.lens.starts_with(&f.camera) {
                    v.push((tr("Lens"), f.lens.clone()));
                }
                let mut how = vec![];
                if let Some(s) = f.shutter.filter(|s| *s > 0.0) {
                    how.push(if s < 0.4 { format!("1/{:.0} s", 1.0 / s) } else { format!("{s:.1} s") });
                }
                how.extend(f.opening.map(|v| format!("f/{v:.1}")));
                how.extend(f.iso.map(|v| format!("ISO {v}")));
                how.extend(f.focal.map(|v| format!("{v:.0} mm")));
                if !how.is_empty() {
                    v.push((tr("Exposure"), how.join("   ")));
                }
                v.push((tr("Folder"), s.folder().into()));
                for (n, s) in v {
                    t.text(n, rect(x, y, 110.0, 24.0), 13.0, 450, c.dim);
                    y += t.para(&s, (x + 116.0, y + 3.0), w - 116.0, 13.0, 500, c.text).max(18.0) + 9.0;
                }
                y += 10.0;
                t.small_right(t.area.right() - 24.0, y, None, tr("Done"), Look::Strong, Done);
                t.reach(y + 52.0);
            }
            None => {}
        }
    }
    fn shut_panel(&mut self, _: &mut Env, f: &mut Face) {
        self.panel = None;
        f.fresh = true;
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        f.fresh = true;
        match a {
            Act::Tab(t) => {
                self.tab = t;
                self.picks.clear();
                self.lead = None;
                f.set(FIND, "");
                self.arrange("");
                f.rewind();
            }
            Act::View(v) => {
                self.k.view = v;
                self.save();
                f.rewind();
            }
            Year(y) => {
                self.k.view = View::Months;
                self.year = Some(y);
                self.save();
            }
            To(m) => {
                self.k.view = View::All;
                self.jump = self.shown.iter().position(|i| Span::Month.key(self.all[*i as usize].s.taken) == m);
                self.save();
            }
            Zoom(up) => {
                let w = self.wall.borrow().clone();
                let mid = f.scroll.goal() + f.s.hgt * 0.3;
                self.jump = w.groups.get(w.heads(mid, mid + 1.0)).and_then(|v| v.first()).map(|g| w.between(g, mid, mid + 1.0).start.min(g.to - 1));
                if f.scroll.goal() < 1.0 {
                    self.jump = None;
                }
                const SIZES: [f32; 7] = [46.0, 72.0, 110.0, 150.0, 200.0, 270.0, 380.0];
                let at = SIZES.iter().position(|s| *s >= self.k.cell - 1.0).unwrap_or(3);
                self.k.cell = SIZES[if up { (at + 1).min(6) } else { at.saturating_sub(1) }];
                self.save();
            }
            Setup => self.panel = Some(Panel::Setup),
            Add => {
                let (h, link) = (f.h(), e.link.clone());
                util::thread("folder", move || {
                    let p = crate::pick::folder();
                    tell::<Gallery>(&link, h, move |b, e, f| {
                        crate::win::focus(f.h());
                        if let Some(p) = p.filter(|p| !b.roots().contains(p)) {
                            b.k.more.push(p);
                            b.save();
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
                    let other: Vec<String> = [Known::Pictures, Known::Videos].into_iter().filter_map(folder::known).filter(|x| *x != d).collect();
                    self.k.own = false;
                    self.k.more.splice(0..0, other);
                }
                self.save();
                self.scan(e, f);
                self.watch(e, f);
            }
            Done => self.shut_panel(e, f),
            Love => self.love(f),
            Copy => {
                clipboard::write(f.h(), &Clip::Files(self.paths()));
                f.say(tr("Copied"));
            }
            Show => {
                if let Some(p) = self.paths().into_iter().next() {
                    e.wishes.push(Wish::Window(p));
                }
            }
            Bin => {
                let v = self.paths();
                self.picks.clear();
                if !v.is_empty() {
                    self.work(e, f, Job::Bin(v));
                }
            }
            Nothing => self.picks.clear(),
            Open => {
                if let Some(i) = self.lead {
                    self.look_at(e, f, i);
                }
            }
            Facts => self.panel = self.chosen().first().map(|i| Panel::Facts(*i)),
            Turn(right) => {
                let v = self.paths();
                self.work(e, f, Job::Turn(v, right));
            }
            Paper => {
                if let Some(p) = self.paths().into_iter().next() {
                    util::thread("wallpaper", move || _ = rancor_platform::wallpaper::set(&p));
                }
            }
            Craft(c) => {
                if let Some(j) = kit::craft(e, c, self.paths()) {
                    self.work(e, f, j);
                }
            }
        }
        Ok(())
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face, _: u16) {
        let s = f.text(FIND).to_string();
        if self.k.view != View::All && self.tab == Tab::All {
            self.k.view = View::All;
        }
        self.arrange(&s);
        f.rewind();
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        match *ev {
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                if let Some(d) = &self.down {
                    if (p.0 - d.at.0).hypot(p.1 - d.at.1) > 6.0 {
                        let i = d.i;
                        self.down = None;
                        capture(None);
                        if !self.picks.contains(&self.shown[i]) {
                            self.picks.clear();
                            self.lead = Some(i);
                            f.fresh = true;
                        }
                        let paths = self.paths();
                        e.later(move || drag::carry(&paths, None));
                    }
                    return Ok(true);
                }
                let on = self.shape(f, p).map(|s| s.0);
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
            Ev::Press(b, x, y, _) => {
                let p = f.s.point(x, y);
                let Some((i, r)) = self.shape(f, p) else {
                    let empty = b == Button::Left && !f.busy() && !f.stands(p.0, p.1) && f.scroll.inside(p.0, p.1).is_some() && !f.scroll.on_bar(p.0, p.1);
                    if empty && !self.picks.is_empty() {
                        self.picks.clear();
                        f.fresh = true;
                    }
                    return Ok(false);
                };
                if f.scroll.on_bar(p.0, p.1) {
                    return Ok(false);
                }
                f.no_focus();
                if b == Button::Right {
                    if !self.picks.contains(&self.shown[i]) {
                        self.picks.clear();
                    }
                    self.lead = Some(i);
                    f.fresh = true;
                    let v = self.menu();
                    f.pop(e, p, false, v)?;
                    return Ok(true);
                }
                if b == Button::Left {
                    let mark = p.0 < r.x + 32.0 && p.1 < r.y + 32.0 && r.w > 84.0;
                    self.down = Some(Down { at: p, i, mark });
                    capture(Some(f.h()));
                }
                Ok(true)
            }
            Ev::Release(Button::Left, ..) => {
                let Some(d) = self.down.take() else { return Ok(false) };
                capture(None);
                if held(VK_SHIFT) {
                    self.pick(f, d.i, true);
                } else if d.mark || held(VK_CONTROL) || !self.picks.is_empty() {
                    self.pick(f, d.i, false);
                } else {
                    self.look_at(e, f, d.i);
                }
                Ok(true)
            }
            Ev::Lost => {
                self.down = None;
                Ok(false)
            }
            Ev::Wheel(d, ..) if held(VK_CONTROL) && self.walled() => {
                self.act(e, f, Zoom(d > 0))?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<bool> {
        let n = self.shown.len();
        let act = match k {
            VK_F if ctrl => {
                f.go_to(FIND);
                return Ok(true);
            }
            VK_ESCAPE => {
                if !f.text(FIND).is_empty() {
                    f.set(FIND, "");
                    self.arrange("");
                }
                Some(Nothing)
            }
            _ if f.focus.is_some() || f.busy() => return Ok(false),
            VK_A if ctrl => {
                self.picks = self.shown.iter().copied().collect();
                return Ok(true);
            }
            VK_C if ctrl => Some(Copy),
            VK_DELETE => Some(Bin),
            VK_RETURN | VK_SPACE if self.lead.is_some() => Some(Open),
            VK_F => Some(Love),
            VK_I => Some(Facts),
            VK_OEM_PLUS | VK_ADD => Some(Zoom(true)),
            VK_OEM_MINUS | VK_SUBTRACT => Some(Zoom(false)),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if self.walled() && n > 0 => {
                let s = match k {
                    VK_LEFT => Step::Left,
                    VK_RIGHT => Step::Right,
                    VK_UP => Step::Up,
                    _ => Step::Down,
                };
                let was = self.lead;
                self.walk(f, s);
                if shift {
                    if let (Some(a), Some(b)) = (was, self.lead) {
                        self.picks.extend(self.shown[a.min(b)..=a.max(b)].iter());
                    }
                }
                return Ok(true);
            }
            _ => return Ok(false),
        };
        if let Some(a) = act {
            self.act(e, f, a)?;
        }
        Ok(true)
    }
    fn step(&mut self, f: &mut Face, s: Step) -> Option<Item> {
        self.walk(f, s);
        self.lead.filter(|l| *l < self.shown.len()).map(|l| item(&self.shot(l).s))
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        f.timer(id, None);
        if id == SCAN {
            self.scan(e, f);
        } else {
            self.save_all();
        }
        Ok(())
    }
    fn paint(&mut self, _: &mut Env, f: &mut Face) -> Result<()> {
        self.want(f);
        Ok(())
    }
    fn shut(&mut self, _: &mut Env, _: &mut Face) -> bool {
        self.shared.stop.store(true, SeqCst);
        self.shared.q.lock().unwrap().over = true;
        self.shared.news.notify_all();
        let s: String = self.all.iter().filter(|o| !o.gone).map(|o| o.s.line() + "\n").collect();
        // Shut before the first look was over: what is in the file is still better than nothing.
        if !(s.is_empty() && self.looking) {
            let _ = store::write_atomic(&dir().join("library.txt"), s.as_bytes());
        }
        true
    }
}
impl Gallery {
    fn walk(&mut self, f: &mut Face, s: Step) {
        let n = self.shown.len();
        if n == 0 {
            return;
        }
        let w = self.wall.borrow().clone();
        let old = self.lead;
        let i = old.unwrap_or(0).min(n - 1);
        let to = match s {
            _ if old.is_none() => 0,
            Step::Left => w.step(i, -1, 0),
            Step::Right => w.step(i, 1, 0),
            Step::Up => w.step(i, 0, -1),
            Step::Down => w.step(i, 0, 1),
            Step::First => 0,
            Step::Last => n - 1,
            Step::Page(p) => (0..3).fold(i, |i, _| w.step(i, 0, p.signum())),
        }
        .min(n - 1);
        self.lead = Some(to);
        old.into_iter().chain([to]).for_each(|i| self.spoil(f, i));
        if self.walled() {
            let r = w.of(to);
            let _ = f.scroll.show(r.y - 44.0, r.bottom() + 12.0, None);
        }
    }
    fn menu(&self) -> Vec<Entry<Act>> {
        let v = self.paths();
        let one = v.len() == 1;
        let loved = v.iter().all(|p| self.k.loved.contains(p));
        let film = self.chosen().iter().any(|i| self.all[*i as usize].s.film);
        let mut m = vec![];
        if one {
            m.push(entry(g::OPEN, tr("Open"), "Enter", Open));
        }
        m.push(entry(if loved { '\u{EB52}' } else { '\u{EB51}' }, if loved { tr("No favourite any more") } else { tr("Favourite") }, "F", Love));
        if one {
            m.push(entry(g::INFO, tr("Information"), "I", Facts));
        }
        m.push(Entry::Line);
        if !film {
            m.push(entry('\u{E7AD}', tr("Turn right"), "", Turn(true)));
            m.push(entry('\u{E777}', tr("Turn left"), "", Turn(false)));
        }
        m.extend(kit::crafts(&v, &Act::Craft));
        if one && !film {
            m.push(entry('\u{E7F4}', tr("Use as wallpaper"), "", Paper));
        }
        m.push(Entry::Line);
        m.push(entry(g::COPY, tr("Copy"), "Ctrl+C", Copy));
        if one {
            m.push(entry(g::FOLDER, tr("Show in Files"), "", Show));
        }
        m.push(entry(g::DELETE, tr("Move to the bin"), "Del", Bin));
        m
    }
    /// When much of the file with small pictures is no longer used, it is written anew.
    fn tidy(&mut self) {
        let v: Vec<usize> = (0..self.all.len()).filter(|i| self.all[*i].s.kept.1 > 0).collect();
        let used: Vec<(u64, u32)> = v.iter().map(|i| self.all[*i].s.kept).collect();
        let sum: u64 = used.iter().map(|k| k.1 as u64).sum();
        let size = self.shared.pack.size();
        if size > sum + sum / 3 + 8_000_000 {
            if let Some(new) = self.shared.pack.tidy(&used) {
                v.into_iter().zip(new).for_each(|(i, k)| self.all[i].s.kept = k);
                self.save_all();
            }
        }
    }
    fn watch(&mut self, e: &Env, f: &Face) {
        let h = f.h();
        self.watch = self
            .roots()
            .iter()
            .filter_map(|d| {
                let link = e.link.clone();
                folder::watch_deep(d, move || hint::<Gallery>(&link, h, |_, _, f| f.timer(SCAN, Some(1500))))
            })
            .collect();
    }
}
