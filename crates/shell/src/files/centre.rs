//! The App centre: programs to have, those that are here, and what is new for them. Windows' own
//! installer does the work; we ask it and show how far it is.
use super::kit::{entry, Entry};
use super::room::{tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::{Env, Which};
use crate::ui::g;
use rancor_compose::Bitmap;
use rancor_core::answer;
use rancor_core::color::{Color, Palette};
use rancor_core::date::Date;
use rancor_core::i18n::{plural, polish, tr};
use rancor_core::listing::{Item, Kind};
use rancor_core::shop::{self, Group, Pick, PICKS};
use rancor_core::{rect, store, Rect};
use rancor_platform::store::{self as os, App, Cmd, Do, More, Say, Step, Why};
use rancor_platform::{apps, image, util, web};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Home,
    Group(Group),
    Updates,
    Mine,
    Found,
    /// What the other computer had.
    Moved,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    On,
    Tab(Tab),
    Open(String),
    Back,
    Do(Do, String),
    /// Remove it, but ask first.
    Ask(String),
    Sure,
    Shut,
    Stop(String),
    Start(String),
    All,
    /// Everything from the other computer that is not here.
    Fetch,
    Site(String),
    Again,
}
use Act::*;

const FIND: u16 = 1;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// It may go online.
    on: bool,
}
pub struct Centre {
    k: Kept,
    tab: Tab,
    shop: Option<Sender<Cmd>>,
    /// What is known about each, by its id.
    apps: HashMap<String, App>,
    mine: Option<Vec<String>>,
    found: Option<Vec<String>>,
    asked: u32,
    more: HashMap<String, More>,
    open: Option<String>,
    going: HashMap<String, Step>,
    broken: Option<String>,
    sure: Option<String>,
    /// What the other computer had, by id and name.
    moved: Vec<answer::Had>,
    icons: HashMap<String, Option<Rc<Bitmap>>>,
    wanted: Sender<(String, String)>,
    #[allow(clippy::type_complexity)]
    from: Option<Arc<Mutex<Receiver<(String, String)>>>>,
    looked: bool,
}

fn file() -> PathBuf {
    util::data_dir().join("shop.json")
}
fn group_name(k: Group) -> &'static str {
    match k {
        Group::Web => tr("Browsers"),
        Group::Talk => tr("Mail and chat"),
        Group::Work => tr("Office"),
        Group::Create => tr("Pictures, film, sound"),
        Group::Media => tr("Music and films"),
        Group::Code => tr("For developers"),
        Group::Play => tr("Games"),
        Group::Tools => tr("Tools"),
    }
}
fn group_glyph(k: Group) -> char {
    match k {
        Group::Web => g::GLOBE,
        Group::Talk => g::CHAT,
        Group::Work => g::FILE,
        Group::Create => g::BRUSH,
        Group::Media => g::MUSIC,
        Group::Code => g::CODE,
        Group::Play => '\u{E7FC}',
        Group::Tools => '\u{E90F}',
    }
}
fn about(p: &Pick) -> &'static str {
    if polish() {
        p.about.1
    } else {
        p.about.0
    }
}
/// A colour of its own for every name.
fn hue(id: &str) -> Color {
    const V: [u32; 8] = [0x3478f6, 0x30b0c7, 0x34a853, 0xe8710a, 0xd9445b, 0x9a55d6, 0x5e5ce6, 0x8a7a5c];
    let n = id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    rancor_core::color::rgb(V[(n >> 3) as usize % V.len()])
}
/// The picture of an app from the site of its maker; it is kept, so that nobody is asked twice.
fn fetch_icon(id: &str, site: &str) -> Option<image::Pixels> {
    let dir = util::data_dir().join("shop");
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
    let at = dir.join(format!("{safe}.png"));
    if let Ok(b) = std::fs::read(&at) {
        // An empty one: there was none the last time.
        let old = std::fs::metadata(&at).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 30 * 86400);
        if !b.is_empty() || !old {
            return image::decode(&b, 128).ok();
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    let good = |b: &[u8]| image::decode(&image::largest(b), 128).ok().filter(|p| p.w >= 48 && p.w.abs_diff(p.h) <= p.w / 8);
    let host = site.split('/').next().unwrap_or(site);
    let page = web::fetch(&format!("https://{site}/"), 1 << 20, |_| {});
    let from = page.as_ref().map(|b| shop::pictures(&String::from_utf8_lossy(b), host)).unwrap_or_default();
    let usual = ["apple-touch-icon.png", "favicon.ico"].map(|n| format!("https://{host}/{n}"));
    let p = from.into_iter().take(4).chain(usual).find_map(|u| web::fetch(&u, 2 << 20, |_| {}).ok().and_then(|b| good(&b)));
    match &p {
        Some(p) => drop(image::save_png(&at, p)),
        // No network is no answer.
        None if page.is_ok() => drop(std::fs::write(&at, [])),
        None => {}
    }
    p
}
fn reason(w: &Why) -> String {
    match w {
        Why::Stopped => tr("Stopped").into(),
        Why::NoNetwork => tr("It could not be downloaded").into(),
        Why::NotForUs => tr("There is no version for this computer").into(),
        Why::Forbidden => tr("Whoever manages this computer does not allow it").into(),
        Why::Other(s, n) => format!("{} (0x{n:X})", s.trim().trim_end_matches('.')),
    }
}

impl Centre {
    fn ask(&self, c: Cmd) {
        if let Some(s) = &self.shop {
            let _ = s.send(c);
        }
    }
    fn start(&mut self, e: &Env, h: isize) {
        if self.shop.is_some() || !self.k.on {
            return;
        }
        let link = Mutex::new(e.link.clone());
        self.shop = Some(os::open(move |s| tell::<Centre>(&link.lock().unwrap(), h, move |b, e, f| b.heard(e, f, s))));
        self.ask(Cmd::Look(PICKS.iter().map(|p| p.id.into()).collect()));
        if !self.moved.is_empty() {
            self.ask(Cmd::Look(self.moved.iter().map(|m| m.id.clone()).collect()));
        }
        self.ask(Cmd::Mine);
        if let Some(rx) = self.from.take() {
            for _ in 0..3 {
                let (rx, link) = (rx.clone(), e.link.clone());
                util::thread("icons", move || loop {
                    let next = rx.lock().unwrap().recv();
                    let Ok((id, site)) = next else { return };
                    let p = fetch_icon(&id, &site);
                    tell::<Centre>(&link, h, move |b, _, _| {
                        b.icons.insert(id, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                    });
                });
            }
        }
    }
    fn icon_of(&mut self, id: &str, site: &str) {
        if !self.icons.contains_key(id) && self.k.on {
            self.icons.insert(id.into(), None);
            let _ = self.wanted.send((id.into(), site.into()));
        }
    }
    fn heard(&mut self, _: &mut Env, f: &mut Face<Act>, s: Say) {
        self.broken = None;
        match s {
            Say::Found(n, v) => {
                if n == self.asked {
                    self.found = Some(v.iter().map(|a| a.id.clone()).collect());
                    for a in v.iter().take(16).filter(|a| a.here.is_none() && shop::pick(&a.id).is_none()) {
                        // Its site says what it looks like.
                        self.ask(Cmd::More(a.id.clone()));
                    }
                }
                self.learn(v);
            }
            Say::Looked(v) => {
                self.looked = true;
                let missing: Vec<&Pick> = PICKS.iter().filter(|p| v.iter().any(|a| a.id.eq_ignore_ascii_case(p.id))).collect();
                for p in missing {
                    self.icon_of(p.id, p.site);
                }
                self.learn(v);
            }
            Say::Mine(v) => {
                self.mine = Some(v.iter().map(|a| a.id.clone()).collect());
                self.learn(v);
            }
            Say::More(id, m) => {
                if let Some(h) = shop::host(&m.site).filter(|h| shop::own_site(h)).map(String::from) {
                    self.icon_of(&id, &h);
                }
                self.more.insert(id, m);
            }
            Say::Step(id, s) => {
                // One that has just been stopped may still say something.
                if self.going.contains_key(&id) {
                    self.going.insert(id, s);
                }
            }
            Say::Done(what, id, why) => {
                self.going.remove(&id);
                let name = self.apps.get(&id).map_or(id.clone(), |a| a.name.clone());
                match why {
                    None => {
                        let s = match what {
                            Do::Install => tr("{} is installed"),
                            Do::Update => tr("{} is up to date"),
                            Do::Remove => tr("{} is removed"),
                        };
                        f.say(s.replace("{}", &name));
                        if what == Do::Remove {
                            if let Some(m) = &mut self.mine {
                                m.retain(|m| *m != id);
                            }
                            if let Some(a) = self.apps.get_mut(&id) {
                                (a.here, a.update) = (None, false);
                            }
                        }
                        self.ask(Cmd::Look(vec![id]));
                        self.ask(Cmd::Mine);
                    }
                    Some(Why::Stopped) => {}
                    Some(w) => f.say(format!("{name}: {}", reason(&w))),
                }
            }
            Say::Broken(s) => {
                self.broken = Some(s);
                if !self.looked && self.shop.is_some() {
                    self.shop = None;
                }
            }
        }
    }
    fn learn(&mut self, v: Vec<App>) {
        for a in v {
            // What was found by its name does not know its picture here.
            let icon = self.apps.get(&a.id).map(|o| o.icon.clone()).filter(|_| a.icon.is_empty() && a.here.is_some());
            let id = a.id.clone();
            self.apps.insert(id.clone(), a);
            if let Some(i) = icon {
                self.apps.get_mut(&id).unwrap().icon = i;
            }
        }
    }
    fn updates(&self) -> Vec<&App> {
        self.mine.iter().flatten().filter_map(|i| self.apps.get(i)).filter(|a| a.update).collect()
    }
    /// Those from the other computer that can be had and are not here.
    fn missing(&self) -> Vec<String> {
        let can = |m: &&answer::Had| self.apps.get(&m.id).is_some_and(|a| a.here.is_none()) && !self.going.contains_key(&m.id);
        self.moved.iter().filter(can).map(|m| m.id.clone()).collect()
    }
    fn go(&mut self, what: Do, id: String) {
        if !self.going.contains_key(&id) {
            self.going.insert(id.clone(), Step::Waiting);
            self.ask(Cmd::Do(what, id));
        }
    }
    fn search(&mut self, f: &Face<Act>) {
        let s = f.text(FIND).trim().to_string();
        if self.tab == Tab::Mine {
            return;
        }
        if s.is_empty() {
            if self.tab == self::Tab::Found {
                self.tab = self::Tab::Home;
            }
            return;
        }
        self.open = None;
        self.tab = self::Tab::Found;
        self.found = None;
        self.asked += 1;
        self.ask(Cmd::Find(s, self.asked));
    }

    fn picture(&self, t: &mut Sheet<Act>, id: &str, name: &str, r: Rect) {
        let q = r.w * 0.225;
        if let Some(a) = self.apps.get(id).filter(|a| a.here.is_some() && !a.icon.is_empty()) {
            let i = Item { name: a.name.clone(), path: a.icon.clone(), kind: Kind::App, size: 0, modified: 0, added: 0, hidden: false, from: None };
            return t.file(&i, r, 0.0, 128, false);
        }
        if let Some(Some(b)) = self.icons.get(id) {
            // One that fills its square gets round corners; the others stand as they are.
            let full = b.bgra[3] > 200 && b.bgra[b.bgra.len() - 1] > 200;
            let b = b.clone();
            return t.draw(r, move |p| if full { p.image(&b, r, q, 1.0) } else { p.image_fit(&b, r, 1.0) });
        }
        let c = hue(id);
        let s: String = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
        t.draw(r, move |p| {
            p.fill(r, q, c);
            p.fill_gradient(r, q, &[(0.0, Color::WHITE.alpha(0.22)), (1.0, Color::WHITE.alpha(0.0))], false);
            p.text(&s, r, super::kit::style(r.w * 0.5, 650, Color::WHITE, rancor_compose::Align::Center));
        });
    }
    /// The button that says what can be done, ending at `x`, or how far it is.
    fn button(&self, t: &mut Sheet<Act>, x: f32, cy: f32, id: &str, big: bool) {
        let c = t.c;
        let (w, h) = if big { (124.0, 34.0) } else { (82.0, 28.0) };
        let r = rect(x - w, cy - h / 2.0, w, h);
        if let Some(s) = self.going.get(id) {
            let (part, word) = match s {
                Step::Loading(k, _) => (*k, format!("{:.0} %", k * 100.0)),
                Step::Waiting => (0.0, tr("Waits").into()),
                Step::Installing => (1.0, tr("Installs").into()),
                Step::Removing => (1.0, tr("Removes").into()),
            };
            let done = !matches!(s, Step::Installing | Step::Removing);
            t.draw(r, move |p| {
                p.fill(r, h / 2.0, c.track);
                if part > 0.0 {
                    p.clip(rect(r.x, r.y, r.w * part, r.h));
                    p.fill(r, h / 2.0, c.accent.alpha(if done { 1.0 } else { 0.35 }));
                    p.unclip();
                }
            });
            t.center(&word, r, 12.0, 600, if part > 0.55 && done { c.on_accent } else { c.text });
            if done {
                t.place(r, tr("Stop"), h / 2.0, Stop(id.into()));
            }
            return;
        }
        let Some(a) = self.apps.get(id) else {
            if self.looked {
                t.center(tr("Not to be had"), r, 12.0, 400, c.faint);
            } else {
                t.fill(r, h / 2.0, c.track);
            }
            return;
        };
        match &a.here {
            None => t.button(r, None, tr("Get"), if big { Look::Strong } else { Look::Plain }, Do(self::Do::Install, id.into())),
            Some(_) if a.update => t.button(r, None, tr("Update"), Look::Strong, Do(self::Do::Update, id.into())),
            Some(_) if !a.icon.is_empty() && !a.icon.contains(":\\") => t.button(r, None, tr("Open"), Look::Plain, Start(a.icon.clone())),
            Some(_) if big => t.text(tr("Installed"), r, 14.0, 600, c.dim),
            Some(_) => t.right(tr("Installed"), rect(r.x - 40.0, r.y, r.w + 36.0, r.h), 12.5, 400, c.faint),
        }
    }
    /// A plate with an app; the whole of it opens its page.
    fn tile(&self, t: &mut Sheet<Act>, r: Rect, id: &str, name: &str, sub: &str) {
        let c = t.c;
        t.card(r);
        t.place(r, name, 14.0, Open(id.into()));
        self.picture(t, id, name, rect(r.x + 14.0, r.cy() - 24.0, 48.0, 48.0));
        let w = r.w - 62.0 - 14.0 - 14.0 - 96.0;
        t.text(name, rect(r.x + 74.0, r.cy() - 21.0, w, 20.0), 14.0, 600, c.text);
        let two = t.sh.measure(sub, 12.0, 400, None).0 > w;
        if two && r.h > 80.0 {
            t.put(sub, rect(r.x + 74.0, r.cy(), w, 32.0), rancor_compose::TextStyle { size: 12.0, weight: 400, align: rancor_compose::Align::Left, color: c.dim, wrap: true });
        } else {
            t.text(sub, rect(r.x + 74.0, r.cy() + 1.0, w, 18.0), 12.0, 400, c.dim);
        }
        self.button(t, r.right() - 14.0, r.cy(), id, false);
    }
    fn grid(&self, t: &mut Sheet<Act>, x: f32, y: f32, w: f32, v: &[(String, String, String)]) -> f32 {
        let n = ((w + 12.0) / 330.0).floor().clamp(1.0, 4.0);
        let cw = (w - (n - 1.0) * 12.0) / n;
        for (i, (id, name, sub)) in v.iter().enumerate() {
            let r = rect(x + (i as f32 % n) * (cw + 12.0), y + (i as f32 / n).floor() * 98.0, cw, 86.0);
            self.tile(t, r, id, name, sub);
        }
        y + (v.len() as f32 / n).ceil() * 98.0
    }
    fn line_sub(&self, a: &App) -> String {
        let v = match (&a.here, a.update) {
            (Some(h), true) if h == "Unknown" => a.newest.clone(),
            (Some(h), true) => format!("{h} → {}", a.newest),
            (Some(h), _) if h == "Unknown" => String::new(),
            (Some(h), _) => h.clone(),
            _ => a.newest.clone(),
        };
        [a.maker.as_str(), v.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
    fn row(&self, t: &mut Sheet<Act>, r: Rect, a: &App, last: bool, remove: bool) {
        let c = t.c;
        t.place(r, &a.name, 10.0, if a.listed { Open(a.id.clone()) } else { Ask(a.id.clone()) });
        self.picture(t, &a.id, &a.name, rect(r.x + 12.0, r.cy() - 16.0, 32.0, 32.0));
        let w = r.w - 56.0 - if remove { 210.0 } else { 110.0 };
        t.text(&a.name, rect(r.x + 56.0, r.cy() - 19.0, w, 19.0), 13.5, 600, c.text);
        t.text(&self.line_sub(a), rect(r.x + 56.0, r.cy() + 1.0, w, 17.0), 12.0, 400, c.dim);
        if remove && !self.going.contains_key(&a.id) {
            t.button(rect(r.right() - 48.0, r.cy() - 15.0, 34.0, 30.0), Some(g::DELETE), "", Look::Quiet, Ask(a.id.clone()));
        }
        self.button(t, r.right() - if remove && !self.going.contains_key(&a.id) { 56.0 } else { 14.0 }, r.cy(), &a.id, false);
        if !last {
            t.line(r.x + 56.0, r.bottom() - 1.0, r.w - 56.0);
        }
    }
    fn list(&self, t: &mut Sheet<Act>, x: f32, y: f32, w: f32, v: &[&App], remove: bool) -> f32 {
        let all = rect(x, y, w, v.len() as f32 * 56.0);
        if !v.is_empty() {
            t.card(all);
        }
        for (i, a) in v.iter().enumerate() {
            self.row(t, rect(x, y + i as f32 * 56.0, w, 56.0), a, i + 1 == v.len(), remove);
        }
        all.bottom()
    }
    fn one(&self, t: &mut Sheet<Act>, id: &str) {
        let c = t.c;
        let col = t.column(720.0);
        let p = shop::pick(id);
        let a = self.apps.get(id);
        let name = a.map(|a| a.name.clone()).or(p.map(|p| p.name.into())).unwrap_or(id.into());
        let mut y = 16.0;
        self.picture(t, id, &name, rect(col.x, y, 92.0, 92.0));
        t.text(&name, rect(col.x + 112.0, y + 4.0, col.w - 112.0, 32.0), 25.0, 700, c.text);
        let more = self.more.get(id);
        let maker = more.map(|m| m.maker.clone()).filter(|m| !m.is_empty()).or(a.map(|a| a.maker.clone())).unwrap_or_default();
        t.text(&maker, rect(col.x + 112.0, y + 36.0, col.w - 112.0, 20.0), 13.0, 400, c.dim);
        self.button(t, col.x + 112.0 + 124.0, y + 79.0, id, true);
        if a.is_some_and(|a| a.here.is_some()) && !self.going.contains_key(id) {
            t.button(rect(col.x + 246.0, y + 62.0, 100.0, 34.0), None, tr("Remove"), Look::Bad, Ask(id.into()));
        }
        y += 116.0;
        // The facts in a row.
        let facts: Vec<(&str, String)> = [
            (tr("Version"), a.map(|a| a.newest.clone()).unwrap_or_default()),
            (tr("Here"), a.and_then(|a| a.here.clone()).filter(|h| h != "Unknown").unwrap_or_default()),
            (tr("Licence"), more.map(|m| m.licence.clone()).unwrap_or_default()),
        ]
        .into_iter()
        .filter(|f| !f.1.is_empty())
        .collect();
        if !facts.is_empty() {
            let r = rect(col.x, y, col.w, 58.0);
            t.card(r);
            let w = r.w / facts.len() as f32;
            for (i, (k, v)) in facts.iter().enumerate() {
                let q = rect(r.x + i as f32 * w, r.y, w, r.h).inset(10.0, 0.0);
                t.center(k, rect(q.x, q.y + 9.0, q.w, 16.0), 11.5, 500, c.dim);
                t.center(v, rect(q.x, q.y + 27.0, q.w, 20.0), 14.0, 600, c.text);
            }
            y += 74.0;
        }
        if let Some(p) = p {
            y += t.para(about(p), (col.x + 2.0, y), col.w - 4.0, 15.0, 600, c.text) + 10.0;
        }
        match more {
            None => t.text(tr("Asking…"), rect(col.x + 2.0, y, col.w, 20.0), 13.0, 400, c.faint),
            Some(m) => {
                let long = m.about.replace('\r', "");
                y += t.para(long.trim(), (col.x + 2.0, y), col.w - 4.0, 13.5, 400, c.text) + 18.0;
                if !m.news.trim().is_empty() {
                    t.text(tr("What is new"), rect(col.x + 2.0, y, col.w, 22.0), 15.0, 650, c.text);
                    y += 28.0;
                    let news: String = m.news.replace('\r', "").trim().chars().take(1800).collect();
                    y += t.para(&news, (col.x + 2.0, y), col.w - 4.0, 13.0, 400, c.dim) + 18.0;
                }
                let mut x = col.x;
                for (label, url) in [(tr("Website"), &m.site), (tr("What is new"), &m.news_at), (tr("Privacy"), &m.privacy)] {
                    if url.starts_with("http") {
                        x = t.small((x, y), Some(g::LINK), label, Look::Plain, Site(url.clone())).right() + 8.0;
                    }
                }
                y += 44.0;
            }
        }
        t.reach(y);
    }
}

impl Body for Centre {
    type Act = Act;
    const WHICH: Which = Which::Store;
    const SIZE: (f32, f32) = (1080.0, 740.0);
    const LEAST: (f32, f32) = (700.0, 480.0);
    fn new(e: &mut Env, f: &mut Face<Act>, what: &str) -> Result<Self> {
        let (wanted, from) = channel();
        let k = store::load(&file());
        let mut c = Centre {
            k,
            tab: Tab::Home,
            shop: None,
            apps: HashMap::new(),
            mine: None,
            found: None,
            asked: 0,
            more: HashMap::new(),
            open: None,
            going: HashMap::new(),
            broken: None,
            sure: None,
            moved: vec![],
            icons: HashMap::new(),
            wanted,
            from: Some(Arc::new(Mutex::new(from))),
            looked: false,
        };
        c.start(e, f.h());
        c.open(e, f, what);
        Ok(c)
    }
    fn open(&mut self, _: &mut Env, f: &mut Face<Act>, what: &str) {
        match what {
            "" => {}
            "updates" => self.tab = self::Tab::Updates,
            "installed" => self.tab = self::Tab::Mine,
            s if s.starts_with("move:") => {
                let list = store::read(std::path::Path::new(&s[5..])).and_then(|t| answer::Move::read(&t));
                let Some(m) = list.filter(|m| !m.apps.is_empty()) else { return };
                self.moved = m.apps;
                (self.tab, self.open) = (self::Tab::Moved, None);
                self.ask(Cmd::Look(self.moved.iter().map(|m| m.id.clone()).collect()));
            }
            s => {
                f.set(FIND, s);
                self.search(f);
            }
        }
    }
    fn title(&self) -> String {
        match self.tab {
            _ if self.open.is_some() => String::new(),
            Tab::Home => tr("App centre").into(),
            Tab::Group(k) => group_name(k).into(),
            Tab::Updates => tr("Updates").into(),
            Tab::Mine => tr("On this computer").into(),
            Tab::Found => tr("Found").into(),
            Tab::Moved => tr("From the other computer").into(),
        }
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let on = |t: Tab| self.tab == t;
        let mut v = vec![Row::go(g::HOME, tr("Discover"), on(self::Tab::Home), Tab(self::Tab::Home))];
        v.extend(Group::ALL.map(|k| Row::go(group_glyph(k), group_name(k), on(self::Tab::Group(k)), Tab(self::Tab::Group(k)))));
        v.push(Row::Gap);
        let n = self.updates().len();
        v.push(Row::go(g::DOWNLOAD, tr("Updates"), on(self::Tab::Updates), Tab(self::Tab::Updates)).note(if n > 0 { n.to_string() } else { String::new() }));
        v.push(Row::go(g::LAPTOP, tr("On this computer"), on(self::Tab::Mine), Tab(self::Tab::Mine)));
        if !self.moved.is_empty() {
            v.push(Row::go(g::OPEN, tr("From the other computer"), on(self::Tab::Moved), Tab(self::Tab::Moved)));
        }
        v
    }
    fn bar(&self, _: &Env, t: &mut Sheet<Act>) {
        if !self.k.on {
            return;
        }
        if self.open.is_some() {
            t.tools(t.area.x + 36.0, 28.0, vec![(g::BACK, tr("Back"), true, false, Back)]);
        }
        let w = (t.area.w * 0.42).clamp(150.0, 260.0);
        t.field(rect(t.area.right() - w - 4.0, 12.0, w, 32.0), FIND, if self.tab == Tab::Mine { tr("Filter") } else { tr("Find an app") }, Some(g::SEARCH), 13.0);
    }
    fn page(&self, _: &Env, t: &mut Sheet<Act>) {
        let c: Palette = t.c;
        if !self.k.on {
            t.empty(g::DOWNLOAD, tr("Every program in one place"), tr("The App centre asks Microsoft's free list of programs (winget), and the makers' own sites for their pictures. Nothing about you is sent. Programs come straight from their makers, and Windows checks them"));
            let r = rect(t.area.cx() - 70.0, t.y + 12.0, 140.0, 34.0);
            return t.button(r, None, tr("Turn on"), Look::Strong, On);
        }
        if let Some(id) = &self.open {
            return self.one(t, id);
        }
        let col = t.column(1240.0);
        let (x, w) = (col.x, col.w);
        let of = |p: &&Pick| (p.id.to_string(), p.name.to_string(), about(p).to_string());
        if let Some(s) = self.broken.as_ref().filter(|_| !self.looked) {
            t.empty(g::OFFLINE, tr("Windows' installer does not answer"), &format!("{} {s}", tr("It is called App Installer and comes with Windows. Perhaps there is no network.")));
            let r = rect(t.area.cx() - 70.0, t.y + 12.0, 140.0, 34.0);
            return t.button(r, None, tr("Try again"), Look::Strong, Again);
        }
        match self.tab {
            Tab::Home => {
                let today = Date::of(util::local_now()).days();
                let three = shop::of_the_day(today);
                let n = if w > 640.0 { 3 } else { 2 };
                let cw = (w - (n - 1) as f32 * 14.0) / n as f32;
                for (i, p) in three.iter().take(n).enumerate() {
                    let r = rect(x + i as f32 * (cw + 14.0), 10.0, cw, 176.0);
                    let k = hue(p.id);
                    t.draw(r, move |q| {
                        let m = |a| k.mix(if c.dark { Color::BLACK } else { Color::WHITE }, a);
                        q.fill_gradient(r, 18.0, &[(0.0, m(if c.dark { 0.35 } else { 0.58 })), (1.0, m(if c.dark { 0.68 } else { 0.86 }))], false);
                        q.stroke(r.inset(0.5, 0.5), 17.5, 1.0, Color::WHITE.alpha(if c.dark { 0.08 } else { 0.5 }));
                    });
                    t.place(r, p.name, 18.0, Open(p.id.into()));
                    self.picture(t, p.id, p.name, rect(r.x + 18.0, r.y + 18.0, 60.0, 60.0));
                    t.text(p.name, rect(r.x + 18.0, r.y + 88.0, r.w - 36.0, 26.0), 18.0, 700, c.text);
                    t.put(
                        about(p),
                        rect(r.x + 18.0, r.y + 116.0, r.w - 36.0, 44.0),
                        rancor_compose::TextStyle { size: 12.5, weight: 400, align: rancor_compose::Align::Left, color: c.text.alpha(0.75), wrap: true },
                    );
                    self.button(t, r.right() - 18.0, r.y + 34.0, p.id, false);
                }
                let mut y = 204.0;
                let news = self.updates();
                if !news.is_empty() {
                    let r = rect(x, y, w, 52.0);
                    t.card(r);
                    t.place(r, tr("Updates"), 14.0, Tab(self::Tab::Updates));
                    t.icon(g::DOWNLOAD, rect(r.x + 14.0, r.y, 24.0, r.h), 16.0, c.accent);
                    let names = news.iter().take(3).map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
                    t.text(&plural(news.len() as u64, "update", "updates", ["aktualizacja", "aktualizacje", "aktualizacji"]), rect(r.x + 48.0, r.y, 160.0, r.h), 13.5, 600, c.text);
                    t.text(&names, rect(r.x + 190.0, r.y, r.w - 350.0, r.h), 12.5, 400, c.dim);
                    let bw = t.wide(tr("Update all"), 13.0, 600) + 30.0;
                    t.button(rect(r.right() - 14.0 - bw, r.cy() - 15.0, bw, 30.0), None, tr("Update all"), Look::Strong, All);
                    y += 66.0;
                }
                let shown: HashSet<&str> = three.iter().map(|p| p.id).collect();
                for k in Group::ALL {
                    t.text(group_name(k), rect(x + 2.0, y, w - 120.0, 28.0), 17.0, 700, c.text);
                    let all = t.wide(tr("Show all"), 13.0, 600) + 30.0;
                    t.button(rect(x + w - all, y, all, 28.0), None, tr("Show all"), Look::Quiet, Tab(self::Tab::Group(k)));
                    // A different few every day.
                    let mut v: Vec<&Pick> = PICKS.iter().filter(|p| p.group == k && !shown.contains(p.id)).collect();
                    let n = v.len();
                    v.rotate_left(today as usize % n);
                    let few = if w > 980.0 { 3 } else { 4 };
                    y = self.grid(t, x, y + 36.0, w, &v.iter().take(few).map(of).collect::<Vec<_>>()) + 10.0;
                }
                t.reach(y);
            }
            Tab::Group(k) => {
                let v: Vec<_> = PICKS.iter().filter(|p| p.group == k).collect();
                let y = self.grid(t, x, 10.0, w, &v.iter().map(of).collect::<Vec<_>>());
                t.reach(y);
            }
            Tab::Found => match &self.found {
                None => t.center(tr("Searching…"), rect(t.area.x, 60.0, t.area.w, 24.0), 14.0, 400, c.dim),
                Some(v) if v.is_empty() => t.empty(g::SEARCH, super::room::nothing(), tr("Try the name of the maker, or fewer letters")),
                Some(v) => {
                    let v: Vec<_> = v
                        .iter()
                        .filter_map(|i| self.apps.get(i))
                        .map(|a| {
                            (a.id.clone(), a.name.clone(), self.more.get(&a.id).map(|m| m.about.lines().next().unwrap_or("").to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| self.line_sub(a)))
                        })
                        .collect();
                    let y = self.grid(t, x, 10.0, w, &v);
                    t.reach(y);
                }
            },
            Tab::Moved => {
                let col = t.column(760.0);
                let n = self.missing().len();
                let what = plural(self.moved.len() as u64, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]);
                t.text(&what, rect(col.x + 2.0, 8.0, 300.0, 32.0), 14.0, 500, c.dim);
                if n > 0 {
                    let s = format!("{} ({n})", tr("Get all"));
                    let bw = t.wide(&s, 13.0, 600) + 32.0;
                    t.button(rect(col.right() - bw, 8.0, bw, 32.0), None, &s, Look::Strong, Fetch);
                }
                // One that is not known yet, or not any more, still has its name.
                let v: Vec<App> = self.moved.iter().map(|m| self.apps.get(&m.id).cloned().unwrap_or(App { id: m.id.clone(), name: m.name.clone(), ..Default::default() })).collect();
                let y = self.list(t, col.x, 52.0, col.w, &v.iter().collect::<Vec<_>>(), false);
                t.reach(y + 10.0);
            }
            Tab::Updates => {
                let v = self.updates();
                if v.is_empty() {
                    return if self.mine.is_none() {
                        t.center(tr("Looking…"), rect(t.area.x, 60.0, t.area.w, 24.0), 14.0, 400, c.dim)
                    } else {
                        t.empty(g::CHECK, tr("Everything is up to date"), tr("Apps from the Microsoft Store are kept up to date by Windows itself"))
                    };
                }
                let col = t.column(760.0);
                t.text(&plural(v.len() as u64, "update", "updates", ["aktualizacja", "aktualizacje", "aktualizacji"]), rect(col.x + 2.0, 8.0, 300.0, 32.0), 14.0, 500, c.dim);
                let bw = t.wide(tr("Update all"), 13.0, 600) + 32.0;
                t.button(rect(col.right() - bw, 8.0, bw, 32.0), None, tr("Update all"), Look::Strong, All);
                let y = self.list(t, col.x, 52.0, col.w, &v, false);
                t.reach(y + 10.0);
            }
            Tab::Mine => {
                let Some(m) = &self.mine else { return t.center(tr("Looking…"), rect(t.area.x, 60.0, t.area.w, 24.0), 14.0, 400, c.dim) };
                let q = t.typed(FIND).trim().to_lowercase();
                let v: Vec<&App> = m.iter().filter_map(|i| self.apps.get(i)).filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q) || a.maker.to_lowercase().contains(&q)).collect();
                if v.is_empty() {
                    return t.empty(g::SEARCH, super::room::nothing(), "");
                }
                let col = t.column(760.0);
                t.text(&plural(v.len() as u64, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]), rect(col.x + 2.0, 4.0, 300.0, 26.0), 13.0, 500, c.dim);
                let y = self.list(t, col.x, 36.0, col.w, &v, true);
                t.reach(y + 10.0);
            }
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.sure.as_ref().map(|_| 360.0)
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet<Act>) {
        let (c, a) = (t.c, t.area);
        let id = self.sure.clone().unwrap_or_default();
        let name = self.apps.get(&id).map_or(id.clone(), |a| a.name.clone());
        self.picture(t, &id, &name, rect(a.cx() - 28.0, a.y + 22.0, 56.0, 56.0));
        let mut y = a.y + 90.0;
        t.center(&tr("Remove {}?").replace("{}", &name), rect(a.x + 16.0, y, a.w - 32.0, 24.0), 16.0, 650, c.text);
        y += 28.0;
        let s = tr("The program goes; what you made with it stays. It may ask something itself");
        let h = t.sh.measure(s, 12.5, 400, Some(a.w - 48.0)).1;
        t.put(s, rect(a.x + 24.0, y, a.w - 48.0, h + 2.0), rancor_compose::TextStyle { size: 12.5, weight: 400, align: rancor_compose::Align::Center, color: c.dim, wrap: true });
        y += h + 20.0;
        let w = (a.w - 54.0) / 2.0;
        t.button(rect(a.x + 22.0, y, w, 34.0), None, tr("Cancel"), Look::Plain, Shut);
        t.button(rect(a.x + 32.0 + w, y, w, 34.0), None, tr("Remove"), Look::Bad, Sure);
        t.reach(y + 34.0 + 22.0);
    }
    fn shut_panel(&mut self, _: &mut Env, _: &mut Face<Act>) {
        self.sure = None;
    }
    fn act(&mut self, e: &mut Env, f: &mut Face<Act>, a: Act) -> Result<()> {
        match a {
            On => {
                self.k.on = true;
                let _ = store::save(&file(), &self.k);
                self.start(e, f.h());
            }
            Again => {
                self.broken = None;
                self.shop = None;
                self.start(e, f.h());
            }
            Tab(t) => {
                (self.tab, self.open) = (t, None);
                f.set(FIND, "");
                f.no_focus();
                f.rewind();
                if matches!(t, self::Tab::Updates | self::Tab::Mine) && self.k.on {
                    self.ask(Cmd::Mine);
                }
            }
            Open(id) => {
                if !self.more.contains_key(&id) {
                    self.ask(Cmd::More(id.clone()));
                }
                self.open = Some(id);
                f.rewind();
            }
            Back => {
                self.open = None;
                f.rewind();
            }
            Do(what, id) => self.go(what, id),
            Ask(id) => self.sure = Some(id),
            Sure => {
                if let Some(id) = self.sure.take() {
                    self.go(self::Do::Remove, id);
                }
            }
            Shut => self.sure = None,
            Stop(id) => {
                self.ask(Cmd::Stop(id.clone()));
                self.going.remove(&id);
            }
            Start(id) => {
                if !apps::launch(&id, false) {
                    f.say(tr("It does not start"));
                }
            }
            All => {
                let v: Vec<String> = self.updates().iter().map(|a| a.id.clone()).collect();
                v.into_iter().for_each(|id| self.go(self::Do::Update, id));
            }
            Fetch => self.missing().into_iter().for_each(|id| self.go(self::Do::Install, id)),
            Site(u) => {
                util::run(&u, "", false);
            }
        }
        Ok(())
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face<Act>, _: u16) {
        // When nobody has typed for a moment.
        f.timer(1, Some(260));
    }
    fn entered(&mut self, _: &mut Env, f: &mut Face<Act>, _: u16) {
        f.timer(1, None);
        self.search(f);
    }
    fn tick(&mut self, _: &mut Env, f: &mut Face<Act>, id: usize) -> Result<()> {
        f.timer(id, None);
        f.fresh = true;
        f.rewind();
        self.search(f);
        Ok(())
    }
    fn key(&mut self, e: &mut Env, f: &mut Face<Act>, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        match k {
            VK_F if ctrl => f.go_to(FIND),
            VK_ESCAPE | VK_BROWSER_BACK if self.open.is_some() => self.act(e, f, Back)?,
            VK_BACK if self.open.is_some() && f.focus.is_none() => self.act(e, f, Back)?,
            VK_R if ctrl => self.ask(Cmd::Mine),
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn context(&mut self, _: &mut Env, _: &mut Face<Act>, on: Option<Act>) -> Vec<Entry<Act>> {
        let Some(Open(id)) = on else { return vec![] };
        let Some(a) = self.apps.get(&id) else { return vec![] };
        let mut v = vec![entry(g::INFO, tr("More about it"), "", Open(id.clone()))];
        match a.here {
            None => v.push(entry(g::DOWNLOAD, tr("Get"), "", Do(self::Do::Install, id))),
            Some(_) => {
                if a.update {
                    v.push(entry(g::DOWNLOAD, tr("Update"), "", Do(self::Do::Update, id.clone())));
                }
                v.push(entry(g::DELETE, tr("Remove"), "", Ask(id)));
            }
        }
        v
    }
    fn shut(&mut self, _: &mut Env, f: &mut Face<Act>) -> bool {
        // Windows goes on with what has begun, but nobody would hear how it ended.
        let busy = !self.going.is_empty();
        if busy {
            f.say(tr("It closes when this is done; stop it first, or wait a moment"));
        }
        !busy
    }
}
