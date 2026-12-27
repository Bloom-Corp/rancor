//! The assistant: a window to ask in. It can answer, and use the computer as far as the user lets it.
use super::kit::{self, entry, tick, Entry};
use super::look::{draw_block, lay, Laid};
use super::room::{tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::{Env, Which, Wish};
use crate::talker::{self, Job, News, Talker};
use crate::ui::g;
use rancor_compose::{Align, Painter, TextStyle};
use rancor_core::chat::{self, Brain, Mind, Plan, Shown, Talk, CLAUDE, NEAR, OLLAMA};
use rancor_core::color::{Color, Palette};
use rancor_core::i18n::{self, tr};
use rancor_core::photos::Span;
use rancor_core::{date, markdown, rect, store, Rect};
use rancor_platform::{clipboard, util, web};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    New,
    Open(i64),
    Delete(i64),
    More,
    Send,
    Stop,
    Yes,
    No,
    Again,
    Example(&'static str),
    Copy(usize),
    CopyAll,
    Setup,
    Leave,
    Pick(Brain),
    Models,
    Model(String),
    Near(String, String),
    Search,
    Use,
    Off,
    Hands,
    Allow,
    Ollama,
    Keys,
}
use Act::*;
const ASK: u16 = 1;
const KEY: u16 = 2;
const URL: u16 = 3;
const MODEL: u16 = 4;
const DOTS: usize = 1;
const SIZE: f32 = 14.0;
const WIDE: f32 = 720.0;
/// So many talks are kept.
const MOST: usize = 300;

/// The key, sealed by Windows for this user, and where it belongs. It never goes anywhere else.
#[derive(Default, Serialize, Deserialize)]
struct Key {
    of: String,
    key: String,
}
fn mind_file() -> PathBuf {
    talker::home().join("mind.json")
}
fn key_file() -> PathBuf {
    talker::home().join("key.bin")
}
fn talk_file(id: i64) -> PathBuf {
    talker::home().join(format!("{id}.json"))
}
/// Has the user set it up? Looked at by the search as well.
pub fn ready() -> Option<Mind> {
    let f = util::data_dir().join("assistant").join("mind.json");
    f.exists().then(|| store::load::<Mind>(&f)).filter(|m| m.on())
}
fn key_of(m: &Mind) -> String {
    let read = || serde_json::from_slice::<Key>(&util::opened(&std::fs::read(key_file()).ok()?)?).ok();
    if m.brain == Brain::Code {
        return String::new();
    }
    read().filter(|k| k.of == m.place()).map(|k| k.key).unwrap_or_default()
}
fn hands_on() -> bool {
    rancor_core::config::Config::load(&util::data_dir().join("config.toml")).hands.on
}

struct Live {
    text: String,
    note: String,
    doing: Option<(String, String)>,
    /// How much had been said before this question.
    from: usize,
}
#[derive(Default)]
struct Setup {
    /// What runs on this computer: its address and its models.
    near: Vec<(String, Vec<String>)>,
    looking: bool,
    code: bool,
    pick: Brain,
    model: String,
    url: String,
    busy: bool,
    wrong: String,
}
struct Done {
    laid: Vec<Laid>,
    high: f32,
}
pub struct Chat {
    mind: Mind,
    list: Vec<(i64, String)>,
    now: Talk,
    live: Option<Live>,
    talker: Option<Talker>,
    /// The number of the question that is being answered.
    turn: u64,
    draft: String,
    setup: Option<Setup>,
    hands: bool,
    /// Answers that were laid out, by their place, for this width.
    laid: RefCell<(f32, Answers)>,
    /// The end of the page, where it stays as long as nobody scrolls away.
    end: Cell<f32>,
    stick: bool,
    dots: usize,
}
/// Laid out answers by their place, with the length of the text they were made from.
type Answers = HashMap<usize, (usize, Rc<Done>)>;
/// Laid out for a page of this width, with nothing around it.
fn set(sh: &rancor_compose::painter::Shared, text: &str, w: f32) -> Done {
    let laid = lay(sh, &markdown::parse(text), w + 72.0);
    let high = laid.last().map_or(0.0, |l| l.r.bottom()) - laid.first().map_or(0.0, |l| l.r.y);
    Done { laid, high }
}
fn draw(p: &mut Painter, c: &Palette, d: &Done, x: f32, y: f32) {
    let Some(first) = d.laid.first() else { return };
    // They begin 36 from the left there.
    p.inner(rect(x - 36.0, y - first.r.y, 1e4, 1e6), |p| {
        for l in d.laid.iter().filter(|l| p.sees(l.r.inset(-30.0, -4.0))) {
            draw_block(p, c, l);
        }
    });
}
fn tool(name: &str, on: &str) -> (char, String) {
    let (glyph, s) = match name {
        "windows" => (g::WINDOW, tr("Looked which windows are open")),
        "look" => (g::WINDOW, tr("Looked at {}")),
        "read" => (g::TEXT, tr("Read {}")),
        "picture" => (g::PICTURE, tr("Took a picture of {}")),
        "act" => (g::MOUSE, tr("Worked in {}")),
        "open" => (g::OPEN, tr("Opened {}")),
        "place" => (g::WINDOW, tr("Moved the window of {}")),
        "bin" => (g::DELETE, "{}"),
        "files" => (g::FOLDER, tr("Changed files: {}")),
        "computer" => (g::SETTINGS, tr("Changed: {}")),
        "undo" => (g::UNDO, tr("Took the last change back")),
        "room" => (g::PROMPT, tr("Ran in the room: {}")),
        _ => (g::BOLT, "{}"),
    };
    (glyph, s.replace("{}", if on.is_empty() { tr("a window") } else { on }))
}
fn sign(tool: &str) -> char {
    self::tool(tool, "").0
}

impl Chat {
    fn list_file() -> PathBuf {
        talker::home().join("talks.json")
    }
    fn keep(&mut self) {
        if self.now.shown.is_empty() {
            return;
        }
        let _ = store::save(&talk_file(self.now.id), &self.now);
        let (id, title) = (self.now.id, self.now.title());
        self.list.retain(|t| t.0 != id);
        self.list.insert(0, (id, title));
        self.list.sort_by_key(|t| std::cmp::Reverse(t.0));
        for old in self.list.drain(MOST.min(self.list.len())..) {
            let _ = std::fs::remove_file(talk_file(old.0));
        }
        let _ = store::save(&Self::list_file(), &self.list);
    }
    /// A new sheet. What the model is told stays the same for the whole talk.
    fn fresh(&mut self, f: &mut Face<Act>) {
        self.quiet();
        self.hands = hands_on();
        self.now = Talk { mind: self.mind.clone(), ..Default::default() };
        self.laid.borrow_mut().1.clear();
        self.stick = true;
        f.rewind();
        f.go_to(ASK);
    }
    /// End what goes on.
    fn quiet(&mut self) {
        if self.live.is_some() {
            if let Some(t) = &self.talker {
                t.stop();
            }
            self.settle();
            self.keep();
        }
    }
    /// What was still on its way stays as it is.
    fn settle(&mut self) {
        self.commit();
        self.live = None;
        self.turn = u64::MAX;
        for s in &mut self.now.shown {
            if let Shown::Plan(_, a @ None) = s {
                *a = Some(false);
            }
        }
        self.now.mend();
    }
    fn commit(&mut self) {
        let Some(l) = &mut self.live else { return };
        l.doing = None;
        for (s, note) in [(std::mem::take(&mut l.note), true), (std::mem::take(&mut l.text), false)] {
            let s = s.trim();
            if !s.is_empty() {
                self.now.shown.push(if note { Shown::Note(s.into()) } else { Shown::Answer(s.into()) });
            }
        }
    }
    fn ask(&mut self, e: &Env, f: &mut Face<Act>, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() || self.live.is_some() {
            return;
        }
        if self.now.shown.is_empty() {
            let now = util::local_now();
            let day = date::Date::of(now);
            let t = &mut self.now;
            t.id = now;
            while self.list.iter().any(|x| x.0 == t.id) {
                t.id += 1;
            }
            t.mind = self.mind.clone();
            t.tools = self.hands && !t.mind.talk_only;
            t.told = chat::told(t.tools, crate::mcp::with_room(), if i18n::polish() { "Polish" } else { "English" }, &format!("{}-{:02}-{:02}", day.y, day.m, day.d));
        }
        if self.talker.is_none() {
            let (link, h) = (e.link.clone(), f.h());
            self.talker = Some(Talker::new(move |n, w| tell::<Chat>(&link, h, move |b, _, f| b.news(f, n, w))));
        }
        self.now.shown.push(Shown::You(text.clone()));
        self.live = Some(Live { text: String::new(), note: String::new(), doing: None, from: self.now.said.len() });
        let t = &self.now;
        let j = Job { mind: t.mind.clone(), key: key_of(&t.mind), talk: t.id, told: t.told.clone(), tools: t.tools, said: t.said.clone(), text };
        self.turn = self.talker.as_ref().unwrap().ask(j);
        self.stick = true;
        f.timer(DOTS, Some(420));
        self.keep();
    }
    fn news(&mut self, f: &mut Face<Act>, turn: u64, n: News) {
        if turn != self.turn {
            return;
        }
        match n {
            News::Text(t) => self.live.iter_mut().for_each(|l| l.text += &t),
            News::Note(first, t) => {
                if first {
                    self.commit();
                }
                self.live.iter_mut().for_each(|l| l.note += &t);
            }
            News::Doing(a, b) => {
                self.commit();
                self.live.iter_mut().for_each(|l| l.doing = Some((a.clone(), b.clone())));
            }
            News::Shown(s) => {
                self.commit();
                if matches!(s, Shown::Plan(..)) {
                    f.s.flash();
                }
                self.now.shown.push(s);
            }
            News::Said(v) => self.now.said.extend(v),
            News::Used(a, b) => self.now.used = (a, self.now.used.1 + b),
            News::Void => {
                if let Some(l) = &mut self.live {
                    (l.text, l.note) = Default::default();
                }
            }
            News::Forget => {
                let from = self.live.as_ref().map_or(0, |l| l.from);
                self.now.said.truncate(from);
            }
            News::End => {
                self.settle();
                f.timer(DOTS, None);
                if !f.active {
                    f.s.flash();
                }
                self.keep();
            }
        }
    }
    fn waits(&self) -> bool {
        matches!(self.now.shown.last(), Some(Shown::Plan(_, None))) && self.live.is_some()
    }

    // Setting it up.

    fn begin_setup(&mut self, e: &Env, f: &mut Face<Act>) {
        self.quiet();
        let m = &self.mind;
        let code = crate::install::claude().is_some();
        let pick = if m.brain != Brain::None { m.brain } else { Brain::Here };
        self.setup = Some(Setup { code, pick, model: m.model.clone(), url: m.url.clone(), ..Default::default() });
        if m.brain == Brain::Server {
            f.set(URL, &m.url);
            f.set(MODEL, &m.model);
        }
        f.secret(KEY);
        f.no_focus();
        f.rewind();
        self.search(e, f);
    }
    /// Which programs with models listen on this computer? Nothing else is asked.
    fn search(&mut self, e: &Env, f: &mut Face<Act>) {
        let Some(s) = &mut self.setup else { return };
        s.looking = true;
        let (link, h) = (e.link.clone(), f.h());
        util::thread("near", move || {
            let test = std::env::var("RANCOR_MODELS").ok();
            let all: Vec<String> = match test {
                Some(t) => vec![t],
                None => [OLLAMA].into_iter().chain(NEAR).map(|s| s.to_string()).collect(),
            };
            let near: Vec<(String, Vec<String>)> = all.into_iter().filter_map(|u| Some((u.clone(), models(&Mind { brain: Brain::Here, url: u, ..Default::default() }, "").ok()?))).collect();
            tell::<Chat>(&link, h, move |b, _, _| {
                if let Some(s) = &mut b.setup {
                    s.looking = false;
                    if s.pick == Brain::Here && !near.iter().any(|n| n.0 == s.url && n.1.contains(&s.model)) {
                        if let Some((u, m)) = near.iter().find_map(|n| Some((n.0.clone(), n.1.first()?.clone()))) {
                            (s.url, s.model) = (u, m);
                        }
                    }
                    s.near = near;
                }
            });
        });
    }
    /// Ask once whether it answers, and keep it if so.
    fn try_it(&mut self, e: &Env, f: &mut Face<Act>) {
        let Some(s) = &mut self.setup else { return };
        let mut m = Mind { brain: s.pick, model: s.model.clone(), url: s.url.clone(), talk_only: self.mind.talk_only };
        s.wrong.clear();
        match s.pick {
            Brain::Code => (m.model, m.url) = Default::default(),
            Brain::Claude => {
                m.url.clear();
                if !CLAUDE.iter().any(|c| c.0 == m.model) {
                    m.model = CLAUDE[0].0.into();
                }
            }
            Brain::Server => {
                (m.url, m.model) = (f.text(URL).trim().trim_end_matches('/').into(), f.text(MODEL).trim().into());
                if !chat::sound(&m.url) {
                    s.wrong = tr("That is not an address that begins with https://").into();
                    return;
                }
            }
            _ => {}
        }
        let typed = f.text(KEY).trim().to_string();
        let key = if typed.is_empty() { key_of(&m) } else { typed };
        if m.brain == Brain::Claude && key.is_empty() {
            s.wrong = tr("The key is missing").into();
            return;
        }
        if m.brain == Brain::Code {
            return self.settled(f, m, String::new());
        }
        s.busy = true;
        let (link, h) = (e.link.clone(), f.h());
        util::thread("try", move || {
            let r = models(&m, &key);
            tell::<Chat>(&link, h, move |b, _, f| {
                let Some(s) = &mut b.setup else { return };
                s.busy = false;
                match r {
                    Err(w) if m.brain != Brain::Server || m.model.is_empty() => s.wrong = w,
                    r => {
                        if let (true, Some(first)) = (m.model.is_empty(), r.unwrap_or_default().first()) {
                            m.model = first.clone();
                        }
                        b.settled(f, m, key);
                    }
                }
            });
        });
    }
    fn settled(&mut self, f: &mut Face<Act>, m: Mind, key: String) {
        if key.is_empty() {
            let _ = std::fs::remove_file(key_file());
        } else {
            let k = serde_json::to_vec(&Key { of: m.place(), key }).unwrap_or_default();
            let kept = util::sealed(&k).is_some_and(|b| std::fs::write(key_file(), b).is_ok());
            if !kept {
                self.setup.iter_mut().for_each(|s| s.wrong = tr("Windows could not seal the key").into());
                return;
            }
        }
        f.secret(KEY);
        let _ = store::save(&mind_file(), &m);
        crate::win::call(crate::win::Call::Keys);
        self.mind = m;
        self.setup = None;
        self.fresh(f);
    }

    // The page.

    fn answer(&self, t: &Sheet<Act>, i: usize, s: &str, w: f32) -> Rc<Done> {
        let mut l = self.laid.borrow_mut();
        if l.0 != w {
            *l = (w, HashMap::new());
        }
        match l.1.get(&i).filter(|d| d.0 == s.len()) {
            Some(d) => d.1.clone(),
            None => {
                let d = Rc::new(set(t.sh, s, w));
                l.1.insert(i, (s.len(), d.clone()));
                d
            }
        }
    }
    fn put_answer(&self, t: &mut Sheet<Act>, i: usize, s: &str, a: Rect, y: f32) -> f32 {
        let (d, c) = (self.answer(t, i, s, a.w), t.c);
        let h = d.high;
        t.draw(rect(a.x, y, a.w, h), move |p| draw(p, &c, &d, a.x, y));
        y + h
    }
    fn put_plan(&self, t: &mut Sheet<Act>, p: &Plan, said: Option<bool>, a: Rect, y: f32) -> f32 {
        let c = t.c;
        let w = a.w;
        let lines: Vec<(f32, f32)> = p.0.iter().map(|s| (t.sh.measure(&s.say, 13.5, 500, Some(w - 70.0)).1, t.sh.measure(&s.on, 12.0, 400, Some(w - 70.0)).1.min(32.0))).collect();
        let body: f32 = lines.iter().map(|l| l.0 + l.1 + 14.0).sum();
        let r = rect(a.x, y, w, 46.0 + body + 52.0);
        t.card(r);
        t.text(if said.is_none() { tr("May I do this?") } else { tr("The plan") }, rect(r.x + 18.0, r.y + 12.0, w - 36.0, 22.0), 14.0, 650, c.text);
        let mut y = r.y + 46.0;
        for (s, h) in p.0.iter().zip(lines) {
            t.icon(sign(&s.tool), rect(r.x + 16.0, y, 24.0, 20.0), 14.0, c.accent);
            t.para(&s.say, (r.x + 50.0, y), w - 70.0, 13.5, 500, c.text);
            let on = rect(r.x + 50.0, y + h.0 + 1.0, w - 70.0, h.1 + 1.0);
            t.put(&s.on, on, TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            y += h.0 + h.1 + 14.0;
        }
        match said {
            None => {
                t.button(rect(r.right() - 18.0 - 130.0, y + 2.0, 130.0, 34.0), None, tr("Go ahead"), Look::Strong, Yes);
                t.button(rect(r.right() - 18.0 - 130.0 - 98.0, y + 2.0, 90.0, 34.0), None, tr("No"), Look::Plain, No);
            }
            Some(yes) => {
                t.icon(if yes { g::CHECK } else { g::CLOSE }, rect(r.x + 16.0, y + 8.0, 24.0, 20.0), 12.0, if yes { c.good } else { c.dim });
                t.text(if yes { tr("You said yes") } else { tr("You did not say yes") }, rect(r.x + 50.0, y + 8.0, w - 70.0, 20.0), 12.5, 500, c.dim);
            }
        }
        r.bottom()
    }
    fn welcome(&self, t: &mut Sheet<Act>) {
        let (a, c) = (t.area, t.c);
        let y = (a.h * 0.24).max(16.0);
        t.center(tr("What can I do for you?"), rect(a.x, y, a.w, 34.0), 26.0, 650, c.text);
        let can = self.hands && !self.mind.talk_only;
        let sub = if can { tr("Before anything is changed you see what it will be, and say yes or no.") } else { tr("It only talks at the moment. Under More you can let it use this computer.") };
        t.center(sub, rect(a.x + 20.0, y + 40.0, a.w - 40.0, 20.0), 13.0, 400, c.dim);
        let v: [(char, &'static str); 4] = if can {
            [
                (g::WINDOW, "Put my two last windows side by side"),
                (g::MOON, "Dark look, quiet for an hour, and dim the screen a little"),
                (g::TEXT, "Sum up the page that is open in my browser"),
                (g::FOLDER, "Sort the files in my downloads into folders by kind"),
            ]
        } else {
            [
                (g::EDIT, "Write a friendly reminder about an unpaid invoice"),
                (g::CODE, "Explain what a regular expression is, with three examples"),
                (g::TRANSLATE, "How do I say “Where is the station?” in Japanese?"),
                (g::TODO, "Make a packing list for four days in the mountains"),
            ]
        };
        let w = (a.w - 48.0).min(560.0);
        let two = w > 460.0;
        let cw = if two { (w - 12.0) / 2.0 } else { w };
        for (i, (glyph, s)) in v.into_iter().enumerate() {
            let (col, row) = if two { (i % 2, i / 2) } else { (0, i) };
            let r = rect(a.cx() - w / 2.0 + col as f32 * (cw + 12.0), y + 88.0 + row as f32 * 78.0, cw, 66.0);
            t.card(r);
            t.icon(glyph, rect(r.x + 12.0, r.y, 26.0, r.h), 15.0, c.accent);
            let h = t.sh.measure(tr(s), 13.0, 450, Some(cw - 60.0)).1;
            t.para(tr(s), (r.x + 46.0, r.cy() - h / 2.0), cw - 60.0, 13.0, 450, c.text);
            t.place(r, tr(s), 14.0, Example(s));
        }
    }
    fn put_setup(&self, t: &mut Sheet<Act>, s: &Setup) {
        let c = t.c;
        let a = t.column(600.0);
        let mut y = 12.0;
        t.text(tr("Who should think?"), rect(a.x, y, a.w, 34.0), 26.0, 650, c.text);
        y += 42.0;
        y += t.para(
            tr("The assistant answers questions and, if you let it, uses this computer for you. It is off until you choose here, and what you ask goes only where you choose."),
            (a.x, y),
            a.w,
            13.5,
            400,
            c.dim,
        ) + 20.0;
        let mut kinds = vec![(Brain::Here, g::LAPTOP, tr("A model on this computer"), tr("Free, and nothing leaves the computer. It needs a good graphics card or patience."))];
        if s.code {
            kinds.push((Brain::Code, g::PROMPT, "Claude Code", tr("It is installed here. Rancor uses it with your account there and sees no password and no key.")));
        }
        kinds.push((Brain::Claude, g::CHAT, "Claude", tr("With your own key from Anthropic. You pay them for what you use, and nobody else.")));
        kinds.push((Brain::Server, g::GLOBE, tr("Another server"), tr("Your own, or any service that speaks the way OpenAI does. With a key, if it asks for one.")));
        for (k, glyph, name, sub) in kinds {
            let on = s.pick == k;
            let top = y;
            let h = t.sh.measure(sub, 12.5, 400, Some(a.w - 110.0)).1;
            let head = rect(a.x, y, a.w, 40.0 + h + 8.0);
            let (x, w) = (a.x + 56.0, a.w - 76.0);
            let inside = t.list_len();
            t.icon(glyph, rect(a.x + 14.0, y, 30.0, head.h), 18.0, c.accent);
            t.text(name, rect(x, y + 13.0, w - 34.0, 20.0), 14.0, 600, c.text);
            t.para(sub, (x, y + 35.0), a.w - 110.0, 12.5, 400, c.dim);
            let o = rect(a.right() - 34.0, head.cy() - 9.0, 18.0, 18.0);
            t.draw(o, move |p| {
                if on {
                    p.fill(o, 9.0, c.accent);
                    p.icon(g::CHECK, o, 10.0, c.on_accent);
                } else {
                    p.stroke(o.inset(0.5, 0.5), 8.5, 1.5, c.faint);
                }
            });
            t.place(head, name, if on { -1.0 } else { 14.0 }, Pick(k));
            y = head.bottom();
            if on {
                y = self.put_choice(t, s, k, x, y + 8.0, w);
            }
            t.card_at(inside, rect(a.x, top, a.w, y - top));
            y += 12.0;
        }
        y += 8.0;
        let r = rect(a.x, y, a.w, 62.0);
        t.card(r);
        t.text(tr("It may use this computer"), rect(r.x + 18.0, r.y + 11.0, r.w - 170.0, 20.0), 14.0, 600, c.text);
        let sub = if self.hands { tr("It shows what it is going to do and waits for your yes.") } else { tr("First agents have to be allowed in the settings.") };
        t.text(sub, rect(r.x + 18.0, r.y + 32.0, r.w - 170.0, 18.0), 12.5, 400, c.dim);
        if self.hands {
            t.toggle(rect(r.right() - 62.0, r.y, 44.0, r.h), tr("It may use this computer"), !self.mind.talk_only, Hands);
        } else {
            t.small_right(r.right() - 16.0, r.y + 16.0, None, tr("Open the settings"), Look::Plain, Allow);
        }
        y = r.bottom() + 18.0;
        if self.mind.on() {
            t.small((a.x, y), Some(g::POWER), tr("Switch the assistant off"), Look::Bad, Off);
            y += 34.0;
            y += t.para(tr("The key is forgotten. What was said stays here until you delete it at the side."), (a.x, y + 6.0), a.w, 12.0, 400, c.faint) + 10.0;
        }
        t.reach(y + 10.0);
    }
    /// What there is to say about the one that is chosen. Answers where it ends.
    fn put_choice(&self, t: &mut Sheet<Act>, s: &Setup, k: Brain, x: f32, mut y: f32, w: f32) -> f32 {
        let c = t.c;
        let label = |t: &mut Sheet<Act>, y: f32, s: &str| t.text(s, rect(x, y, w, 18.0), 12.0, 600, c.dim);
        let mut can = true;
        match k {
            Brain::Here => {
                if s.near.iter().all(|n| n.1.is_empty()) {
                    can = false;
                    let say = if s.looking {
                        tr("Looking…")
                    } else if s.near.is_empty() {
                        tr("No program with models is running. Ollama is free: install it, fetch a model with “ollama pull qwen3”, then look again. LM Studio works too, with its server switched on.")
                    } else {
                        tr("Ollama is running but has no model yet. Fetch one with “ollama pull qwen3” in a terminal, then look again.")
                    };
                    y += t.para(say, (x, y), w, 12.5, 400, c.dim) + 12.0;
                    let r = t.small((x, y), Some(g::REFRESH), tr("Look again"), Look::Plain, Search);
                    if s.near.is_empty() {
                        t.small((r.right() + 8.0, y), Some(g::DOWNLOAD), tr("Get Ollama"), Look::Plain, Ollama);
                    }
                    y += 30.0;
                } else {
                    label(t, y, tr("Model"));
                    t.drop(rect(x, y + 22.0, w.min(320.0), 32.0), &s.model, Models);
                    y += 60.0;
                }
            }
            Brain::Code => {
                y += t.para(tr("What you ask, and what it looks at for you, goes to Anthropic through your account and counts there as usual."), (x, y), w, 12.5, 400, c.dim) + 4.0;
            }
            Brain::Claude => {
                label(t, y, tr("Model"));
                let name = CLAUDE.iter().find(|m| m.0 == s.model).unwrap_or(&CLAUDE[0]).1;
                t.drop(rect(x, y + 22.0, w.min(320.0), 32.0), name, Models);
                y += 66.0;
                label(t, y, tr("Key"));
                let had = self.mind.brain == Brain::Claude;
                t.field(rect(x, y + 22.0, w - 128.0, 34.0), KEY, if had { tr("Kept. Type another one to change it") } else { "sk-ant-…" }, Some(g::KEY), 13.0);
                t.button(rect(x + w - 118.0, y + 22.0, 118.0, 34.0), None, tr("Get a key"), Look::Plain, Keys);
                y += 66.0;
                y += t.para(
                    tr("The key is sealed by Windows and goes only to Anthropic. So does what you ask, and what the assistant looks at for you; they keep it for up to 30 days."),
                    (x, y),
                    w,
                    12.0,
                    400,
                    c.faint,
                ) + 4.0;
            }
            _ => {
                for (id, name, hint) in [
                    (URL, tr("Address"), "https://…/v1"),
                    (KEY, tr("Key"), if self.mind.brain == Brain::Server { tr("Kept. Type another one to change it") } else { tr("Leave it empty if it needs none") }),
                    (MODEL, tr("Model"), tr("Empty: the first it offers")),
                ] {
                    label(t, y, name);
                    t.field(rect(x, y + 22.0, w, 34.0), id, hint, None, 13.0);
                    y += 66.0;
                }
                y += t.para(tr("What you ask, and what the assistant looks at for you, goes to that server."), (x, y), w, 12.0, 400, c.faint) + 4.0;
            }
        }
        if !s.wrong.is_empty() {
            y += t.para(&s.wrong, (x, y + 4.0), w, 12.5, 500, c.bad) + 8.0;
        }
        if can {
            y += 10.0;
            let name = if s.busy { tr("One moment…") } else { tr("Use this") };
            let bw = t.wide(name, 13.0, 600) + 48.0;
            t.button(rect(x + w - bw, y, bw, 34.0), None, name, Look::Strong, Use);
            y += 34.0;
        }
        y + 18.0
    }
    fn menu(&self) -> Vec<Entry<Act>> {
        let mut v = vec![entry(g::SETTINGS, tr("Who thinks…"), "", Setup)];
        if self.hands {
            v.push(tick(!self.mind.talk_only, tr("It may use this computer"), Hands));
        }
        v.push(entry(g::HAND, tr("What agents may do…"), "", Allow));
        if self.now.shown.iter().any(|s| matches!(s, Shown::Answer(_))) {
            v.push(Entry::Line);
            v.push(entry(g::COPY, tr("Copy all of it"), "", CopyAll));
            v.push(entry(g::DELETE, tr("Delete this talk"), "", Delete(self.now.id)));
        }
        v
    }
}
/// The names of the models there.
fn models(m: &Mind, key: &str) -> std::result::Result<Vec<String>, String> {
    let heads = m.headers(key);
    let heads: Vec<(&str, &str)> = heads.iter().map(|h| (h.0, h.1.as_str())).collect();
    let mut all = String::new();
    let (code, text) = web::stream(&m.list(), &heads, "", |l| {
        all += l;
        all.len() < 4_000_000
    })
    .map_err(|_| tr("Nobody answers there").to_string())?;
    if code != 200 {
        return Err(talker::refused(code, &text));
    }
    let v: Value = serde_json::from_str(&all).map_err(|_| tr("Nobody answers there").to_string())?;
    let list = v["models"].as_array().or(v["data"].as_array()).cloned().unwrap_or_default();
    // Those that only turn words into numbers cannot talk.
    Ok(list.iter().filter_map(|x| x["name"].as_str().or(x["id"].as_str())).filter(|n| !n.contains("embed")).map(|s| s.to_string()).collect())
}

impl Body for Chat {
    type Act = Act;
    const WHICH: Which = Which::Chat;
    const SIZE: (f32, f32) = (980.0, 700.0);
    const LEAST: (f32, f32) = (560.0, 460.0);
    fn new(e: &mut Env, f: &mut Face<Act>, what: &str) -> Result<Self> {
        let mut me = Chat {
            mind: ready().unwrap_or_default(),
            list: store::load(&Self::list_file()),
            now: Talk::default(),
            live: None,
            talker: None,
            turn: u64::MAX,
            draft: String::new(),
            setup: None,
            hands: hands_on(),
            laid: Default::default(),
            end: Cell::new(0.0),
            stick: true,
            dots: 0,
        };
        if me.mind.on() {
            me.fresh(f);
        } else {
            me.begin_setup(e, f);
        }
        me.open(e, f, what);
        Ok(me)
    }
    /// `ask ` and a question: it is asked at once.
    fn open(&mut self, e: &mut Env, f: &mut Face<Act>, what: &str) {
        if let Some(q) = what.strip_prefix("ask ").filter(|_| self.mind.on()) {
            self.setup = None;
            self.fresh(f);
            self.ask(e, f, q);
        } else if let Some(t) = what.strip_prefix("about ").filter(|_| self.mind.on()) {
            // Something from another window: what is wanted of it is written before it.
            self.setup = None;
            self.fresh(f);
            let b = f.texts.entry(ASK).or_default();
            b.write(&format!("\n\n“{}”", t.trim()));
            b.place(0, false);
            self.draft = b.text.clone();
        } else if self.setup.is_none() {
            f.go_to(ASK);
        }
    }
    fn title(&self) -> String {
        match &self.setup {
            Some(_) => tr("Assistant").into(),
            None => self.now.title(),
        }
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let now = util::local_now();
        let mut v = vec![Row::go(g::ADD, tr("New talk"), self.setup.is_none() && self.now.shown.is_empty(), New)];
        let mut last = String::new();
        for (id, title) in &self.list {
            let by = if now.div_euclid(86400) - id.div_euclid(86400) < 7 { Span::Day } else { Span::Month };
            let head = by.title(*id, now);
            if head != last {
                v.push(Row::Gap);
                v.push(Row::Head(head.clone()));
                last = head;
            }
            v.push(Row::go(g::CHAT, title, self.setup.is_none() && *id == self.now.id, Open(*id)));
        }
        v
    }
    fn bar(&self, _: &Env, t: &mut Sheet<Act>) {
        let x = t.area.right() - 4.0;
        if self.setup.is_some() {
            if self.mind.on() {
                t.small_right(x, 13.0, None, tr("Back"), Look::Plain, Leave);
            }
            return;
        }
        t.tools(x, 28.0, vec![(g::EDIT, tr("New talk"), true, false, New), (g::MORE, tr("More"), true, false, More)]);
    }
    fn page(&self, _: &Env, t: &mut Sheet<Act>) {
        if let Some(s) = &self.setup {
            return self.put_setup(t, s);
        }
        if self.now.shown.is_empty() {
            return self.welcome(t);
        }
        let c = t.c;
        let a = t.column(WIDE);
        let mut y = 14.0;
        let mut step = false;
        for (i, s) in self.now.shown.iter().enumerate() {
            let quiet = matches!(s, Shown::Step(..) | Shown::Note(_));
            y += if i == 0 {
                0.0
            } else if quiet && step {
                5.0
            } else {
                18.0
            };
            step = quiet;
            match s {
                Shown::You(s) => {
                    let most = a.w * 0.78 - 32.0;
                    let (w, h) = t.sh.measure(s, SIZE, 400, Some(most));
                    let r = rect(a.right() - w.min(most) - 32.0, y, w.min(most) + 32.0, h + 20.0);
                    t.fill(r, 18.0, c.accent.alpha(if c.dark { 0.30 } else { 0.16 }));
                    t.para(s, (r.x + 16.0, r.y + 9.0), most.min(r.w - 30.0), SIZE, 400, c.text);
                    y = r.bottom();
                }
                Shown::Answer(s) => {
                    y = self.put_answer(t, i, s, a, y);
                    let last = self.live.is_none() && self.now.shown[i + 1..].iter().all(|s| !matches!(s, Shown::Answer(_)));
                    if last {
                        let b = rect(a.x - 6.0, y + 6.0, 28.0, 28.0);
                        t.icon(g::COPY, b, 13.0, c.faint);
                        t.place(b, tr("Copy"), 14.0, Copy(i));
                        y = b.bottom();
                    }
                }
                Shown::Note(s) => y += t.para(s, (a.x, y), a.w, 13.0, 400, c.dim),
                Shown::Step(name, on, ok) => {
                    let (glyph, s) = tool(name, on);
                    t.icon(if *ok { glyph } else { g::CLOSE }, rect(a.x - 2.0, y, 20.0, 20.0), 12.5, if *ok { c.dim } else { c.bad });
                    t.text(&if *ok { s } else { format!("{s} – {}", tr("that did not work")) }, rect(a.x + 26.0, y, a.w - 26.0, 20.0), 12.5, 450, c.dim);
                    y += 20.0;
                }
                Shown::Plan(p, said) => y = self.put_plan(t, p, *said, a, y),
                Shown::Wrong(s) => {
                    t.icon(g::INFO, rect(a.x - 2.0, y, 20.0, 20.0), 14.0, c.bad);
                    y += t.para(s, (a.x + 26.0, y + 1.0), a.w - 26.0, 13.0, 500, if c.dark { c.bad } else { c.bad.mix(Color::BLACK, 0.2) }).max(18.0);
                    if self.live.is_none() && i + 1 == self.now.shown.len() {
                        t.small((a.x + 24.0, y + 8.0), Some(g::REFRESH), tr("Try again"), Look::Plain, Again);
                        y += 40.0;
                    }
                }
            }
        }
        if let Some(l) = &self.live {
            if !l.note.is_empty() {
                y += 18.0;
                y += t.para(l.note.trim(), (a.x, y), a.w, 13.0, 400, c.dim);
            }
            if !l.text.is_empty() {
                y = self.put_answer(t, usize::MAX, &l.text, a, y + 18.0);
            }
            if l.text.is_empty() && !self.waits() {
                y += if step { 7.0 } else { 18.0 };
                let r = rect(a.x, y, 40.0, 20.0);
                let on = self.dots;
                t.draw(r, move |p| (0..3).for_each(|i| p.circle(r.x + 5.0 + i as f32 * 11.0, r.cy(), 3.2, c.dim.alpha(if on % 3 == i { c.dim.a } else { c.dim.a * 0.35 }))));
                if let Some((n, on)) = &l.doing {
                    t.text(&tool(n, on).1, rect(a.x + 44.0, y, a.w - 44.0, 20.0), 12.5, 450, c.dim);
                }
                y += 20.0;
            }
        }
        t.reach(y + 22.0);
    }
    fn placed(&mut self, f: &mut Face<Act>) {
        if self.setup.is_some() {
            return;
        }
        // Whoever has scrolled up is reading there.
        if self.live.is_some() || self.stick {
            if f.scroll.goal() < self.end.get() - 24.0 && !self.stick {
                return;
            }
            let _ = f.scroll.to(1e9, None);
            self.end.set(f.scroll.goal());
            self.stick = false;
        }
    }
    fn foot(&self, e: &Env, w: f32) -> f32 {
        if self.setup.is_some() {
            return 0.0;
        }
        let w = (w - 48.0).min(WIDE) - 72.0;
        let t = rancor_core::edit::TextBox::new(&self.draft);
        let h = kit::flow(&e.gfx.shared, &t, w, SIZE).map_or(20.0, |l| l.height());
        h.clamp(SIZE * kit::LEAD, 150.0) + 24.0 + 40.0
    }
    fn in_foot(&self, _: &Env, t: &mut Sheet<Act>) {
        let c = t.c;
        let a = t.area;
        let w = (a.w - 48.0).min(WIDE);
        let r = rect(a.x + (a.w - w) / 2.0, a.y + 12.0, w, a.h - 40.0);
        let on = t.focus == Some(ASK);
        t.draw(r, move |p| {
            p.fill(r, 20.0, if c.dark { Color::WHITE.alpha(0.07) } else { Color::WHITE.alpha(0.9) });
            if on {
                p.stroke(r.inset(-0.5, -0.5), 20.5, 1.5, c.accent.alpha(0.55));
            } else {
                p.stroke(r.inset(0.5, 0.5), 19.5, 1.0, c.line);
            }
        });
        t.lines(rect(r.x + 18.0, r.y + 12.0, w - 72.0, r.h - 24.0), ASK, tr("Ask, or say what is to be done"), SIZE);
        let b = rect(r.right() - 38.0, r.bottom() - 38.0, 30.0, 30.0);
        let (live, some) = (self.live.is_some(), !self.draft.trim().is_empty());
        let (bg, fg) = if live || some { (c.accent, c.on_accent) } else { (c.track, c.dim) };
        t.draw(b, move |p| {
            p.fill(b, 15.0, bg);
            if live {
                p.fill(b.center(10.0, 10.0), 2.5, fg);
            } else {
                let (x, y) = (b.cx(), b.cy());
                p.pen(&[(x, y + 6.5), (x, y - 6.0)], 2.0, fg);
                p.pen(&[(x - 5.0, y - 1.0), (x, y - 6.0), (x + 5.0, y - 1.0)], 2.0, fg);
            }
        });
        if live || some {
            t.place(b, if live { tr("Stop") } else { tr("Send") }, 15.0, if live { Stop } else { Send });
        }
        let m = if self.now.shown.is_empty() { &self.mind } else { &self.now.mind };
        let to = match m.brain {
            Brain::Here => tr("on this computer").to_string(),
            Brain::Server => m.url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").to_string(),
            _ => "Anthropic".into(),
        };
        t.center(&format!("{}  ·  {to}  ·  {}", m.name(), tr("It can be wrong. Check what matters.")), rect(a.x + 10.0, r.bottom() + 5.0, a.w - 20.0, 18.0), 11.5, 400, c.faint);
    }
    fn act(&mut self, e: &mut Env, f: &mut Face<Act>, a: Act) -> Result<()> {
        f.fresh = true;
        match a {
            New => {
                self.setup = None;
                if self.mind.on() {
                    self.fresh(f);
                } else {
                    self.begin_setup(e, f);
                }
            }
            Open(id) => {
                if self.now.id == id && self.setup.is_none() {
                    return Ok(());
                }
                self.quiet();
                let t: Talk = store::load(&talk_file(id));
                if t.shown.is_empty() {
                    self.list.retain(|l| l.0 != id);
                    return Ok(());
                }
                (self.now, self.setup, self.stick) = (t, None, true);
                self.now.mend();
                self.laid.borrow_mut().1.clear();
                f.go_to(ASK);
            }
            Delete(id) => {
                let _ = std::fs::remove_file(talk_file(id));
                self.list.retain(|l| l.0 != id);
                let _ = store::save(&Self::list_file(), &self.list);
                if self.now.id == id {
                    if self.live.is_some() {
                        self.talker.iter().for_each(|t| t.stop());
                        (self.live, self.turn) = (None, u64::MAX);
                    }
                    self.fresh(f);
                }
            }
            More => {
                let v = self.menu();
                f.pop_under(e, &More, v)?;
            }
            Send => {
                let s = std::mem::take(&mut self.draft);
                f.set(ASK, "");
                self.ask(e, f, &s);
            }
            Stop => {
                self.quiet();
                f.timer(DOTS, None);
            }
            Yes | No => {
                if let (Some(Shown::Plan(_, s @ None)), Some(t)) = (self.now.shown.last_mut(), &self.talker) {
                    *s = Some(a == Yes);
                    t.answer(a == Yes);
                }
            }
            Again => {
                if let Some(i) = self.now.shown.iter().rposition(|s| matches!(s, Shown::You(_))) {
                    let Shown::You(s) = self.now.shown[i].clone() else { return Ok(()) };
                    let first = i == 0;
                    self.now.shown.truncate(i);
                    // The question is asked anew, so its old copy goes, if nothing came after it.
                    if self.now.said.last().is_some_and(|m| m["role"] == "user" && m["content"].is_string()) {
                        self.now.said.pop();
                    }
                    if first {
                        self.now.said.clear();
                        self.now.id = 0;
                    }
                    self.ask(e, f, &s);
                }
            }
            Example(s) => self.ask(e, f, tr(s)),
            Copy(i) => {
                if let Some(Shown::Answer(s)) = self.now.shown.get(i) {
                    clipboard::write(f.h(), &clipboard::Clip::Text(s.clone()));
                    f.say(tr("Copied"));
                }
            }
            CopyAll => {
                let v: Vec<String> = self
                    .now
                    .shown
                    .iter()
                    .filter_map(|s| {
                        if let Shown::You(t) = s {
                            Some(format!("> {}", t.replace('\n', "\n> ")))
                        } else if let Shown::Answer(t) = s {
                            Some(t.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                clipboard::write(f.h(), &clipboard::Clip::Text(v.join("\n\n")));
                f.say(tr("Copied"));
            }
            Setup => self.begin_setup(e, f),
            Leave => {
                self.setup = None;
                self.stick = true;
                f.go_to(ASK);
            }
            Pick(k) => {
                if let Some(s) = self.setup.as_mut().filter(|s| s.pick != k) {
                    s.pick = k;
                    s.wrong.clear();
                    (s.url, s.model) = Default::default();
                    if self.mind.brain == k {
                        (s.url, s.model) = (self.mind.url.clone(), self.mind.model.clone());
                    } else if let Some((u, m)) = s.near.iter().find_map(|n| Some((n.0.clone(), n.1.first()?.clone()))).filter(|_| k == Brain::Here) {
                        (s.url, s.model) = (u, m);
                    }
                    f.secret(KEY);
                    f.no_focus();
                }
            }
            Models => {
                let Some(s) = &self.setup else { return Ok(()) };
                let v = if s.pick == Brain::Claude {
                    CLAUDE.iter().map(|m| tick(m.0 == s.model || s.model.is_empty() && m.0 == CLAUDE[0].0, m.1, Model(m.0.into()))).collect()
                } else {
                    s.near.iter().flat_map(|n| n.1.iter().map(move |m| (n.0.clone(), m))).take(24).map(|(u, m)| tick(u == s.url && *m == s.model, m, Near(u, m.clone()))).collect()
                };
                f.pop_under(e, &Models, v)?;
            }
            Model(m) => self.setup.iter_mut().for_each(|s| s.model = m.clone()),
            Near(u, m) => self.setup.iter_mut().for_each(|s| (s.url, s.model) = (u.clone(), m.clone())),
            Search => self.search(e, f),
            Use => {
                if self.setup.as_ref().is_some_and(|s| !s.busy) {
                    self.try_it(e, f);
                }
            }
            Off => {
                let _ = std::fs::remove_file(key_file());
                let _ = std::fs::remove_file(mind_file());
                crate::win::call(crate::win::Call::Keys);
                self.mind = Mind::default();
                self.talker = None;
                self.now = Talk::default();
                self.begin_setup(e, f);
            }
            Hands => {
                self.mind.talk_only ^= true;
                if self.mind.on() {
                    let _ = store::save(&mind_file(), &self.mind);
                    if self.setup.is_none() && !self.now.shown.is_empty() {
                        f.say(tr("This counts from the next talk on"));
                    }
                }
            }
            Allow => {
                crate::win::call(crate::win::Call::Agents);
            }
            Ollama => e.wishes.push(Wish::Another(Which::Store, "Ollama".into())),
            Keys => _ = util::open("https://platform.claude.com/settings/keys"),
        }
        Ok(())
    }
    fn context(&mut self, _: &mut Env, _: &mut Face<Act>, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Open(id)) => vec![entry(g::DELETE, tr("Delete this talk"), "", Delete(id))],
            _ => vec![],
        }
    }
    fn typed(&mut self, _: &mut Env, f: &mut Face<Act>, id: u16) {
        if id == ASK {
            self.draft = f.text(ASK).into();
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face<Act>, id: u16) {
        let a = match id {
            ASK if self.live.is_some() => return,
            ASK => Send,
            _ => Use,
        };
        let _ = self.act(e, f, a);
    }
    fn event(&mut self, _: &mut Env, f: &mut Face<Act>, ev: &super::win::Ev) -> Result<bool> {
        // It may have been allowed in the settings in the meantime.
        if matches!(ev, super::win::Ev::Active(true)) {
            self.hands = hands_on();
            f.fresh = true;
        }
        Ok(false)
    }
    fn key(&mut self, e: &mut Env, f: &mut Face<Act>, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        let a = match k {
            VK_ESCAPE if self.live.is_some() => Stop,
            VK_ESCAPE if self.setup.is_some() && self.mind.on() => Leave,
            VK_N if ctrl => New,
            VK_OEM_COMMA if ctrl => Setup,
            _ => return Ok(false),
        };
        self.act(e, f, a)?;
        Ok(true)
    }
    fn tick(&mut self, _: &mut Env, f: &mut Face<Act>, id: usize) -> Result<()> {
        if id == DOTS {
            self.dots += 1;
            f.fresh |= self.live.as_ref().is_some_and(|l| l.text.is_empty()) && !self.waits();
        }
        Ok(())
    }
    fn dropped(&mut self, _: &mut Env, f: &mut Face<Act>, files: Vec<String>) {
        /// What is longer would leave no room for the answer.
        const LONG: u64 = 120_000;
        for p in files {
            let fits = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() <= LONG);
            let text = Some(()).filter(|_| fits).and_then(|_| std::fs::read(&p).ok()).and_then(|b| String::from_utf8(b).ok()).filter(|t| !t.contains('\0'));
            let name = p.rsplit('\\').next().unwrap_or(&p).to_string();
            match text {
                Some(t) => {
                    let s = format!("{}{name}:\n```\n{}\n```\n", if self.draft.is_empty() { "" } else { "\n" }, t.trim_end());
                    f.go_to(ASK);
                    let b = f.texts.entry(ASK).or_default();
                    b.place(b.len(), false);
                    b.write(&s);
                    self.draft = b.text.clone();
                }
                None => f.say(tr("Only text files that are not too long")),
            }
        }
    }
    fn shut(&mut self, _: &mut Env, f: &mut Face<Act>) -> bool {
        let _ = f;
        self.quiet();
        self.talker = None;
        true
    }
}
