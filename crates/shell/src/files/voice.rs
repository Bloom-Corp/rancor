//! Voice memos: what the microphone hears, or what the computer plays.
use super::kit::{self, entry, tick, Entry};
use super::room::{hint, tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::{Env, Which, Wish};
use crate::craft::Craft;
use crate::ui::g;
use rancor_compose::Painter;
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::tr;
use rancor_core::listing::{when, Item, Kind};
use rancor_core::photos::Span;
use rancor_core::{date, rect, store, Rect};
use rancor_platform::folder::{self, Job, Known, Watch};
use rancor_platform::play::{self, Card, Engine};
use rancor_platform::util;
use rancor_platform::voice::{self, Heard, Recorder};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum From {
    #[default]
    Voice,
    Computer,
    Both,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Choose(String),
    Record,
    Pause,
    Stop,
    FromMenu,
    From(From),
    Toggle,
    Leap(f64),
    Speed,
    Edit,
    Show,
    Copy,
    Bin,
    More,
    Allow,
}
use Act::*;
const NAME: u16 = 1;
const TIME: u16 = 2;
const SCAN: usize = 1;
const TICK: usize = 2;
/// So many bars are drawn of a recording.
const PARTS: usize = 400;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    from: From,
}
struct Take {
    rec: Recorder,
    paused: bool,
    /// How loud it was, a value each 40 ms.
    levels: Vec<f32>,
    secs: f64,
}
pub struct Voice {
    k: Kept,
    all: Vec<Item>,
    chosen: Option<String>,
    /// The shape and the length of those that were looked at.
    shapes: HashMap<String, (Vec<f32>, f64)>,
    take: Option<Take>,
    /// It is being made small.
    busy: bool,
    deaf: Option<bool>,
    engine: Option<Engine>,
    turn: u64,
    on: bool,
    at: f64,
    fast: usize,
    _watch: Option<Watch>,
}
const SPEEDS: [f64; 4] = [1.0, 1.5, 2.0, 0.75];

/// The same folder the recorder of Windows uses.
fn dir() -> String {
    let d = match folder::known(Known::Documents).filter(|_| std::env::var_os("RANCOR_TEST").is_none()) {
        Some(d) => format!("{d}\\Sound recordings"),
        None => util::data_dir().join("recordings").to_string_lossy().into_owned(),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}
fn red() -> Color {
    rgb(0xff453a)
}
fn draw_shape(p: &Painter, r: Rect, v: &[f32], at: f32, c: &Palette) {
    let n = ((r.w / 5.0) as usize).max(1);
    let v = voice::fold(v, n);
    if v.is_empty() {
        return;
    }
    let step = r.w / v.len().max(n.min(v.len())) as f32;
    let most = v.iter().copied().fold(0.08, f32::max);
    for (i, x) in v.iter().enumerate() {
        let h = (r.h * (x / most).powf(0.8)).max(3.0);
        let w = (step * 0.56).clamp(1.5, 4.0);
        let b = rect(r.x + i as f32 * step + (step - w) / 2.0, r.cy() - h / 2.0, w, h);
        p.fill(b, w / 2.0, if (b.cx() - r.x) / r.w <= at { c.accent } else { c.faint.alpha(c.faint.a * 0.75) });
    }
}
impl Voice {
    fn look(&mut self, e: &Env, f: &mut Face<Act>) {
        let mut v: Vec<Item> = folder::list(&dir()).unwrap_or_default().into_iter().filter(|i| i.kind == Kind::Audio && !i.hidden).collect();
        v.sort_by_key(|i| std::cmp::Reverse(i.modified));
        self.all = v;
        if !self.chosen.as_ref().is_some_and(|c| self.all.iter().any(|i| i.path == *c)) {
            let first = self.all.first().map(|i| i.path.clone());
            self.choose(e, f, first);
        }
        // Their lengths stand at the side, so all of them are looked at once, one after the other.
        let todo: Vec<String> = self.all.iter().filter(|i| !self.shapes.contains_key(&i.path)).map(|i| i.path.clone()).collect();
        if !todo.is_empty() {
            let (link, h) = (e.link.clone(), f.h());
            util::thread("shapes", move || {
                util::gently();
                for p in todo {
                    let s = voice::peaks(&p, PARTS).unwrap_or_default();
                    tell::<Voice>(&link, h, move |b, _, _| _ = b.shapes.insert(p, s));
                }
            });
        }
        f.fresh = true;
    }
    fn choose(&mut self, _: &Env, f: &mut Face<Act>, path: Option<String>) {
        if self.chosen != path {
            self.hush(f);
            self.chosen = path;
        }
        let name = self.chosen.as_deref().map(util::file_stem).unwrap_or_default();
        f.set(NAME, &name);
        f.no_focus();
        f.rewind();
    }
    fn hush(&mut self, f: &mut Face<Act>) {
        self.turn += 1;
        self.engine = None;
        (self.on, self.at) = (false, 0.0);
        f.timer(TICK, None);
    }
    fn length(&self) -> f64 {
        self.chosen.as_ref().and_then(|c| self.shapes.get(c)).map_or(0.0, |s| s.1)
    }
    fn toggle(&mut self, e: &Env, f: &mut Face<Act>) -> Result<()> {
        if let Some(x) = self.engine.as_ref().filter(|x| x.has()) {
            self.on = !self.on;
            if self.on && self.at >= self.length() - 0.05 {
                x.seek(0.0)?;
            }
            x.play(self.on);
            f.timer(TICK, Some(50).filter(|_| self.on));
            return Ok(());
        }
        let Some(path) = self.chosen.clone() else { return Ok(()) };
        let (link, h) = (e.link.clone(), f.h());
        let x = Engine::new(move |w| {
            hint::<Voice>(&link, h, move |b, _, f| {
                if w == play::Heard::Ended {
                    b.hush(f);
                    f.fresh = true;
                }
            })
        })?;
        x.speed(SPEEDS[self.fast])?;
        self.engine = Some(x);
        self.on = true;
        let (link, turn, at) = (e.link.clone(), self.turn, self.at);
        util::thread("open", move || {
            let c = Card { title: util::file_stem(&path), artist: tr("Voice memos").into(), ..Card::default() };
            let r = play::ready(&path, &c);
            tell::<Voice>(&link, h, move |b, _, f| {
                if b.turn != turn {
                    return;
                }
                let speed = SPEEDS[b.fast];
                let ok = r.and_then(|r| b.engine.as_mut().map_or(Ok(()), |x| x.start(r, at, true).and_then(|_| x.speed(speed))));
                if ok.is_err() {
                    b.hush(f);
                    return f.say(tr("That did not work"));
                }
                f.timer(TICK, Some(50));
            });
        });
        Ok(())
    }
    fn record(&mut self, e: &Env, f: &mut Face<Act>) {
        self.hush(f);
        self.deaf = None;
        let names: Vec<String> = self.all.iter().map(|i| util::file_stem(&i.name).to_lowercase()).collect();
        let name = (1..).map(|n| format!("{} {n}", tr("Recording"))).find(|n| !names.contains(&n.to_lowercase())).unwrap_or_default();
        let path = format!("{}\\{name}", dir());
        let (link, h) = (e.link.clone(), f.h());
        let (mic, sound) = (self.k.from != From::Computer, self.k.from != From::Voice);
        let rec = Recorder::start(&path, mic, sound, move |w| tell::<Voice>(&link, h, move |b, e, f| b.heard(e, f, w)));
        self.take = Some(Take { rec, paused: false, levels: vec![], secs: 0.0 });
    }
    fn heard(&mut self, e: &Env, f: &mut Face<Act>, w: Heard) {
        match w {
            Heard::Level(v, secs) => {
                if let Some(t) = &mut self.take {
                    t.levels.push(v);
                    t.secs = secs;
                }
            }
            Heard::Deaf(denied) => (self.take, self.deaf) = (None, Some(denied)),
            Heard::Done(p) => {
                self.busy = false;
                self.look(e, f);
                self.choose(e, f, Some(p));
            }
            Heard::Failed => {
                (self.take, self.busy) = (None, false);
                f.say(tr("The recording is kept, but could not be made small"));
            }
        }
    }
    fn work(&mut self, e: &Env, f: &mut Face<Act>, j: Job) {
        let (h, link) = (f.h(), e.link.clone());
        self.hush(f);
        folder::work(h, j, move |d| {
            tell::<Voice>(&link, h, move |b, e, f| {
                if d.failed {
                    f.say(tr("That did not work"));
                }
                b.look(e, f);
            });
        });
    }
    fn name_it(&mut self, e: &Env, f: &mut Face<Act>) {
        let Some(old) = self.chosen.clone() else { return };
        let name: String = f.text(NAME).trim().chars().filter(|c| !"\\/:*?\"<>|".contains(*c) && *c >= ' ').collect();
        if name.is_empty() || name == util::file_stem(&old) {
            return f.set(NAME, &util::file_stem(&old));
        }
        self.hush(f);
        let ext = old.rsplit_once('.').map_or("m4a", |p| p.1);
        let new = format!("{}\\{name}.{ext}", dir());
        if std::path::Path::new(&new).exists() || std::fs::rename(&old, &new).is_err() {
            f.say(tr("There is one with this name already"));
            return f.set(NAME, &util::file_stem(&old));
        }
        if let Some(s) = self.shapes.remove(&old) {
            self.shapes.insert(new.clone(), s);
        }
        self.chosen = Some(new);
        self.look(e, f);
    }
}
impl Body for Voice {
    type Act = Act;
    const WHICH: Which = Which::Voice;
    const SIZE: (f32, f32) = (940.0, 600.0);
    const LEAST: (f32, f32) = (680.0, 460.0);
    fn new(e: &mut Env, f: &mut Face<Act>, what: &str) -> Result<Self> {
        let (link, h) = (e.link.clone(), f.h());
        let watch = folder::watch_deep(&dir(), {
            let link = link.clone();
            move || hint::<Voice>(&link, h, |_, _, f| f.timer(SCAN, Some(600)))
        });
        let mut me = Voice {
            k: store::load(&util::data_dir().join("voice.json")),
            all: vec![],
            chosen: None,
            shapes: HashMap::new(),
            take: None,
            busy: false,
            deaf: None,
            engine: None,
            turn: 0,
            on: false,
            at: 0.0,
            fast: 0,
            _watch: watch,
        };
        me.look(e, f);
        util::thread("rescue", move || {
            let n = voice::rescue(std::path::Path::new(&dir()));
            if n > 0 {
                tell::<Voice>(&link, h, move |b, e, f| {
                    b.look(e, f);
                    f.say(tr("A recording that was cut off is saved"));
                });
            }
        });
        me.open(e, f, what);
        Ok(me)
    }
    fn open(&mut self, e: &mut Env, f: &mut Face<Act>, what: &str) {
        if what == "record" && self.take.is_none() && !self.busy {
            self.record(e, f);
        } else if let Some(i) = self.all.iter().find(|i| i.path.eq_ignore_ascii_case(what)) {
            let p = i.path.clone();
            self.choose(e, f, Some(p));
        }
    }
    fn title(&self) -> String {
        if self.take.is_some() {
            return tr("Recording").into();
        }
        String::new()
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let now = util::local_now();
        let mut v = vec![];
        let mut last = String::new();
        for i in &self.all {
            let days = i.modified.div_euclid(86400);
            let by = if now.div_euclid(86400) - days < 7 { Span::Day } else { Span::Month };
            let head = by.title(i.modified, now);
            if head != last {
                if !v.is_empty() {
                    v.push(Row::Gap);
                }
                v.push(Row::Head(head.clone()));
                last = head;
            }
            let on = self.take.is_none() && self.chosen.as_ref() == Some(&i.path);
            let long = self.shapes.get(&i.path).map_or(String::new(), |s| date::countdown(s.1.round() as i64));
            v.push(Row::go(g::MIC, &util::file_stem(&i.name), on, Choose(i.path.clone())).note(long));
        }
        if v.is_empty() {
            v.push(Row::Head(tr("No recordings yet").into()));
        }
        v
    }
    fn bar(&self, _: &Env, t: &mut Sheet<Act>) {
        if self.take.is_some() || self.chosen.is_none() {
            return;
        }
        t.tools(
            t.area.right() - 4.0,
            28.0,
            vec![
                ('\u{E8C6}', tr("Cut and change"), true, false, Edit),
                (g::FOLDER, tr("Show in Files"), true, false, Show),
                (g::DELETE, tr("Move to the bin"), true, false, Bin),
                (g::MORE, tr("More"), true, false, More),
            ],
        );
    }
    fn page(&self, _: &Env, t: &mut Sheet<Act>) {
        let a = t.area;
        let c = t.c;
        if let Some(k) = &self.take {
            let y = (a.h * 0.16).max(6.0);
            let paused = k.paused;
            t.center(
                &if paused { tr("Paused") } else { [tr("Listening to the microphone"), tr("Listening to the computer"), tr("Listening to the microphone and the computer")][self.k.from as usize] }
                    .to_string(),
                rect(a.x, y, a.w, 22.0),
                13.5,
                500,
                if paused { c.dim } else { red() },
            );
            let r = rect(24.0, y + 40.0, a.w - 48.0, (a.h - y - 170.0).clamp(80.0, 240.0));
            // It moves to the left; what is heard now is in the middle.
            let n = (r.w / 2.0 / 5.0) as usize;
            let v: Vec<f32> = k.levels[k.levels.len().saturating_sub(n)..].to_vec();
            t.draw(r, move |p| {
                p.fill(rect(r.x, r.cy() - 0.5, r.w, 1.0), 0.0, c.line);
                for (i, x) in v.iter().rev().enumerate() {
                    let h = (r.h * x.powf(0.75)).max(3.0);
                    p.fill(rect(r.cx() - 4.0 - i as f32 * 5.0, r.cy() - h / 2.0, 3.0, h), 1.5, if paused { c.dim } else { red() });
                }
                p.fill(rect(r.cx() + 1.0, r.y, 1.5, r.h), 0.75, c.text);
            });
            t.center(&clock(k.secs), rect(a.x, r.bottom() + 18.0, a.w, 50.0), 40.0, 300, c.text);
            return;
        }
        if let Some(denied) = self.deaf {
            t.empty(
                g::NO_MIC,
                if denied { tr("Windows does not let us listen") } else { tr("There is no microphone") },
                if denied { tr("Allow it for desktop apps in the settings of Windows, then try again.") } else { tr("Plug one in, or record what the computer plays.") },
            );
            if denied {
                t.button(rect(a.cx() - 90.0, t.y + 12.0, 180.0, 34.0), None, tr("Open the settings"), Look::Strong, Allow);
            }
            return;
        }
        let Some(i) = self.chosen.as_ref().and_then(|c| self.all.iter().find(|i| i.path == *c)) else {
            if self.busy {
                return t.empty(g::MIC, tr("One moment…"), "");
            }
            return t.empty(g::MIC, tr("Press the red button and speak"), tr("Recordings are kept in Documents, in the folder Sound recordings. If the power goes, nothing is lost."));
        };
        let (shape, secs) = self.shapes.get(&i.path).cloned().unwrap_or_default();
        t.bare(rect(28.0, 6.0, a.w - 56.0, 34.0), NAME, tr("Name"), 24.0);
        let sub = [when(i.modified, util::local_now(), t.h24), if secs > 0.0 { date::countdown(secs.round() as i64) } else { String::new() }, kit::size(i.size)];
        t.text(&sub.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  "), rect(28.0, 42.0, a.w - 56.0, 20.0), 13.0, 450, c.dim);
        let r = rect(28.0, 84.0, a.w - 56.0, (a.h - 230.0).clamp(80.0, 260.0));
        let at = if secs > 0.0 { (self.at / secs) as f32 } else { 0.0 };
        t.draw(r, move |p| {
            draw_shape(p, r, &shape, at, &c);
            if at > 0.0 {
                let x = r.x + r.w * at;
                p.fill(rect(x - 0.75, r.y - 6.0, 1.5, r.h + 12.0), 0.75, c.text);
                p.circle(x, r.y - 7.0, 4.0, c.text);
            }
        });
        t.along(r, tr("Time"), at, TIME);
        let y = r.bottom() + 12.0;
        t.text(&clock(self.at), rect(r.x, y, 90.0, 18.0), 12.5, 500, c.dim);
        t.right(&format!("−{}", clock((secs - self.at).max(0.0))), rect(r.right() - 90.0, y, 90.0, 18.0), 12.5, 500, c.dim);
        let (m, y) = (a.w / 2.0, y + 40.0);
        let knob = |t: &mut Sheet<Act>, x: f32, size, glyph, name: &str, act| {
            let b = rect(x - 19.0, y - 19.0, 38.0, 38.0);
            t.icon(glyph, b, size, c.text);
            t.place(b, name, 19.0, act);
        };
        knob(t, m, 24.0, if self.on { g::PAUSE } else { g::PLAY }, if self.on { tr("Pause") } else { tr("Play") }, Toggle);
        knob(t, m - 56.0, 18.0, '\u{ED3C}', tr("Back 10 seconds"), Leap(-10.0));
        knob(t, m + 56.0, 18.0, '\u{ED3D}', tr("Forward 30 seconds"), Leap(30.0));
        let b = rect(r.right() - 52.0, y - 15.0, 52.0, 30.0);
        t.button(b, None, &format!("{}×", SPEEDS[self.fast]), if self.fast > 0 { Look::Strong } else { Look::Plain }, Speed);
        t.reach(y + 30.0);
    }
    fn foot(&self, _: &Env, _: f32) -> f32 {
        84.0
    }
    fn in_foot(&self, _: &Env, t: &mut Sheet<Act>) {
        let a = t.area;
        let c = t.c;
        let (m, y) = (a.cx(), a.cy());
        let b = rect(m - 27.0, y - 27.0, 54.0, 54.0);
        let on = self.take.is_some();
        t.draw(b, move |p| {
            p.stroke(b.inset(1.5, 1.5), 25.5, 3.0, if c.dark { Color::WHITE.alpha(0.85) } else { Color::BLACK.alpha(0.55) });
            if on {
                p.fill(b.center(22.0, 22.0), 5.0, red());
            } else {
                p.fill(b.inset(6.5, 6.5), 21.0, red());
            }
        });
        t.place(b, if on { tr("Stop") } else { tr("Record") }, 27.0, if on { Stop } else { Record });
        if let Some(k) = &self.take {
            t.button(rect(m + 52.0, y - 17.0, 116.0, 34.0), Some(if k.paused { g::MIC } else { g::PAUSE }), if k.paused { tr("Go on") } else { tr("Pause") }, Look::Plain, Pause);
        } else {
            let name = from_name(self.k.from);
            let w = (t.wide(name, 13.0, 600) + 44.0).min(a.w / 2.0 - 60.0);
            t.drop(rect(a.x + 20.0, y - 16.0, w, 32.0), name, FromMenu);
        }
    }
    fn act(&mut self, e: &mut Env, f: &mut Face<Act>, a: Act) -> Result<()> {
        f.fresh = true;
        match a {
            Choose(p) => {
                if self.take.is_none() {
                    self.deaf = None;
                    self.choose(e, f, Some(p));
                }
            }
            Record if self.busy => {}
            Record => self.record(e, f),
            Pause => {
                if let Some(k) = &mut self.take {
                    k.paused = !k.paused;
                    k.rec.pause(k.paused);
                }
            }
            Stop => {
                self.take = None;
                self.busy = true;
            }
            FromMenu => {
                let v = [From::Voice, From::Computer, From::Both].map(|w| tick(self.k.from == w, from_name(w), Act::From(w))).into();
                f.pop_under(e, &FromMenu, v)?;
            }
            Act::From(w) => {
                self.k.from = w;
                self.deaf = None;
                let _ = store::save(&util::data_dir().join("voice.json"), &self.k);
            }
            Toggle => self.toggle(e, f)?,
            Leap(by) => self.seek(self.at + by),
            Speed => {
                self.fast = (self.fast + 1) % SPEEDS.len();
                if let Some(x) = &self.engine {
                    x.speed(SPEEDS[self.fast])?;
                }
            }
            Edit => {
                self.hush(f);
                if let Some(p) = self.chosen.clone() {
                    kit::craft(e, Craft::Edit, vec![p]);
                }
            }
            Show => e.wishes.extend(self.chosen.clone().map(Wish::Window)),
            Copy => {
                if let Some(p) = &self.chosen {
                    rancor_platform::clipboard::write(f.h(), &rancor_platform::clipboard::Clip::Files(vec![p.clone()]));
                    f.say(tr("Copied"));
                }
            }
            Bin => {
                if let Some(p) = self.chosen.clone() {
                    self.work(e, f, Job::Bin(vec![p]));
                }
            }
            More => {
                let v = self.menu();
                f.pop_under(e, &More, v)?;
            }
            Allow => _ = util::open("ms-settings:privacy-microphone"),
        }
        Ok(())
    }
    fn context(&mut self, e: &mut Env, f: &mut Face<Act>, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Choose(p)) if self.take.is_none() => {
                self.choose(e, f, Some(p));
                self.menu()
            }
            _ => vec![],
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face<Act>, _: u16) {
        self.name_it(e, f);
        f.no_focus();
    }
    fn slid(&mut self, _: &mut Env, f: &mut Face<Act>, _: u16, v: f32, done: bool) {
        f.fresh = true;
        self.at = v as f64 * self.length();
        if done || !self.on {
            self.seek(self.at);
        }
    }
    fn key(&mut self, e: &mut Env, f: &mut Face<Act>, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        if k == VK_ESCAPE {
            // A name that was begun is left as it was.
            let name = self.chosen.as_deref().map(util::file_stem).unwrap_or_default();
            f.set(NAME, &name);
            return Ok(true);
        }
        if f.focus.is_some() || f.busy() {
            return Ok(false);
        }
        let a = match k {
            VK_R => {
                if self.take.is_some() {
                    Stop
                } else {
                    Record
                }
            }
            VK_SPACE if self.take.is_some() => Pause,
            VK_SPACE => Toggle,
            VK_LEFT => Leap(-5.0),
            VK_RIGHT => Leap(5.0),
            VK_C if ctrl => Copy,
            VK_F2 => {
                f.go_to(NAME);
                return Ok(true);
            }
            VK_DELETE if self.take.is_none() => Bin,
            VK_UP | VK_DOWN if self.take.is_none() && !self.all.is_empty() => {
                let i = self.all.iter().position(|i| Some(&i.path) == self.chosen.as_ref()).unwrap_or(0);
                Choose(self.all[if k == VK_UP { i.saturating_sub(1) } else { (i + 1).min(self.all.len() - 1) }].path.clone())
            }
            _ => return Ok(false),
        };
        self.act(e, f, a)?;
        Ok(true)
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face<Act>, id: usize) -> Result<()> {
        if id == SCAN {
            f.timer(id, None);
            if self.take.is_none() && !self.busy && f.focus.is_none() {
                self.look(e, f);
            }
        } else if let Some(x) = self.engine.as_ref().filter(|_| self.on) {
            self.at = x.at().0;
            f.fresh = true;
        }
        Ok(())
    }
    fn shut(&mut self, _: &mut Env, f: &mut Face<Act>) -> bool {
        if self.take.is_some() || self.busy {
            f.say(tr("Stop the recording first"));
            return false;
        }
        self.hush(f);
        true
    }
}
impl Voice {
    fn seek(&mut self, to: f64) {
        self.at = to.clamp(0.0, self.length());
        if let Some(x) = &self.engine {
            let _ = x.seek(self.at);
        }
    }
    fn menu(&self) -> Vec<Entry<Act>> {
        vec![
            entry('\u{E8C6}', tr("Cut and change"), "", Edit),
            entry(g::COPY, tr("Copy"), "Ctrl+C", Copy),
            entry(g::FOLDER, tr("Show in Files"), "", Show),
            Entry::Line,
            entry(g::DELETE, tr("Move to the bin"), "Del", Bin),
        ]
    }
}
fn from_name(f: From) -> &'static str {
    match f {
        From::Voice => tr("Microphone"),
        From::Computer => tr("What the computer plays"),
        From::Both => tr("Both"),
    }
}
/// Minutes, seconds and tenths.
fn clock(s: f64) -> String {
    format!("{}.{}", date::countdown(s as i64), (s * 10.0) as i64 % 10)
}
